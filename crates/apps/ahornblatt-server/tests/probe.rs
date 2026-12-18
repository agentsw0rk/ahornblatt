//! The delegation probe (ADR-0144): /whoami behind the mTLS listener, the page and the
//! counter-checks, against a fake identity service.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use ahornblatt_identity::{IdentityClient, MemorySigner, TxnClaims, issue};
use ahornblatt_server::SpiffeInbound;
use ahornblatt_server::probe::{Probe, page_router, whoami_router};
use ahornblatt_spiffe::testing::{FakeIdentity, TestCa};
use ahornblatt_spiffe::{SpiffeId, SpiffeMatch, TlsIdentity};
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const PROBE: &str = "spiffe://agentswork.de/ns/delegation-probe/sa/delegation-probe";
const AGENT: &str = "spiffe://agentswork.de/ns/notes/sa/notes";
const ISSUER: &str = "https://identity.agentswork.de";

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

struct Fixture {
    probe: Arc<Probe>,
    mtls: String,
    client: reqwest::Client,
    signer: MemorySigner,
    page: String,
    lines: Arc<std::sync::Mutex<Vec<String>>>,
    _identity: MockServer,
}

async fn start() -> Fixture {
    let signer = MemorySigner::generate("k1");
    let identity = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/identity/jwks.json"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "keys": [signer.jwk()] })))
        .mount(&identity)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/identity/config"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "issuer": ISSUER, "trust_domain": "agentswork.de",
            "person_issuer": "https://entra.example/v2.0"
        })))
        .mount(&identity)
        .await;
    let client = IdentityClient::new(&identity.uri(), "agentswork.de", None).unwrap();
    let lines = Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink: ahornblatt_identity::log::Sink = {
        let lines = Arc::clone(&lines);
        Arc::new(move |line| lines.lock().unwrap().push(line.to_owned()))
    };
    let probe = Probe::with_log_sink(Arc::new(client), SpiffeId::parse(PROBE).unwrap(), sink);

    let ca = TestCa::new("agentswork.de");
    let server = FakeIdentity::with_ca(&ca, PROBE);
    let inbound = SpiffeInbound::with_identity(
        0,
        Arc::new(server),
        ahornblatt_server::CallerMap::empty(),
        None,
        &["agentswork.de".to_owned()],
        false,
    )
    .unwrap();
    let secure = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mtls = format!("https://localhost:{}", secure.local_addr().unwrap().port());
    let router = whoami_router(Arc::clone(&probe));
    tokio::spawn(async move {
        inbound
            .serve(secure, router, std::future::pending())
            .await
            .unwrap()
    });

    let agent = FakeIdentity::with_ca(&ca, AGENT);
    let tls = agent
        .client_tls(&SpiffeMatch::Id(SpiffeId::parse(PROBE).unwrap()))
        .unwrap();
    let client = reqwest::Client::builder()
        .use_preconfigured_tls(tls)
        .build()
        .unwrap();

    let plain = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let page = format!("http://127.0.0.1:{}", plain.local_addr().unwrap().port());
    let router = page_router(Arc::clone(&probe));
    tokio::spawn(async move { axum::serve(plain, router).await.unwrap() });
    Fixture {
        probe,
        mtls,
        client,
        signer,
        page,
        lines,
        _identity: identity,
    }
}

fn claims(exp: u64) -> TxnClaims {
    TxnClaims {
        iss: ISSUER.into(),
        aud: "agentswork.de".into(),
        sub: "oid-anna".into(),
        name: Some("Anna Example".into()),
        upn: Some("anna@example.com".into()),
        txn: "chain-1".into(),
        purp: None,
        azd: None,
        req_wl: AGENT.into(),
        iat: now(),
        exp,
        chain_exp: now() + 3600,
    }
}

async fn whoami(fixture: &Fixture, token: Option<&str>) -> (u16, Value) {
    let mut request = fixture.client.get(format!("{}/whoami", fixture.mtls));
    if let Some(token) = token {
        request = request.header("Txn-Token", token);
    }
    let response = request.send().await.unwrap();
    (response.status().as_u16(), response.json().await.unwrap())
}

fn checks(body: &Value) -> Vec<(String, bool)> {
    body["checks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            (
                c["check"].as_str().unwrap().to_owned(),
                c["ok"].as_bool().unwrap(),
            )
        })
        .collect()
}

#[tokio::test]
async fn a_call_with_a_valid_token_names_the_person_and_passes_every_check() {
    let fixture = start().await;
    let token = issue(&fixture.signer, &claims(now() + 900)).await.unwrap();
    let (status, body) = whoami(&fixture, Some(&token)).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["verified"], true);
    assert_eq!(body["person"]["name"], "Anna Example");
    assert_eq!(body["person"]["upn"], "anna@example.com");
    assert_eq!(body["txn"], "chain-1");
    assert_eq!(body["requested_by"], AGENT);
    assert_eq!(body["calling_agent"], AGENT);
    assert!(!body.to_string().contains(&token));
    assert_eq!(
        checks(&body),
        [
            ("caller".to_owned(), true),
            ("txn_token_present".to_owned(), true),
            ("txn_token_valid".to_owned(), true)
        ]
    );
}

#[tokio::test]
async fn a_call_writes_one_json_line_without_token_name_or_upn() {
    let fixture = start().await;
    let token = issue(&fixture.signer, &claims(now() + 900)).await.unwrap();
    whoami(&fixture, Some(&token)).await;
    let lines = fixture.lines.lock().unwrap();
    assert_eq!(lines.len(), 1, "{lines:?}");
    let line: Value = serde_json::from_str(&lines[0]).unwrap();
    assert_eq!(line["component"], "probe");
    assert_eq!(line["event"], "probe_call");
    assert_eq!(line["txn"], "chain-1");
    assert_eq!(line["status"], 200);
    for secret in [token.as_str(), "Anna", "anna@example.com"] {
        assert!(!lines[0].contains(secret), "{secret} in {}", lines[0]);
    }
}

#[tokio::test]
async fn a_call_without_a_token_or_with_a_bad_one_is_401_with_the_failed_check() {
    let fixture = start().await;
    let (status, body) = whoami(&fixture, None).await;
    assert_eq!(status, 401);
    assert_eq!(body["verified"], false);
    assert_eq!(
        checks(&body).last().unwrap(),
        &("txn_token_present".to_owned(), false)
    );

    let other_issuer = TxnClaims {
        iss: "https://other".into(),
        ..claims(now() + 900)
    };
    let other_audience = TxnClaims {
        aud: "other.local".into(),
        ..claims(now() + 900)
    };
    for (bad, reason) in [
        (
            issue(&fixture.signer, &claims(now() - 100)).await.unwrap(),
            "expired",
        ),
        (
            issue(&fixture.signer, &other_issuer).await.unwrap(),
            "another issuer",
        ),
        (
            issue(&fixture.signer, &other_audience).await.unwrap(),
            "another trust domain",
        ),
        ("not.a.jwt".to_owned(), "not a JWT"),
    ] {
        let (status, body) = whoami(&fixture, Some(&bad)).await;
        assert_eq!(status, 401, "{reason}: {body}");
        let last = body["checks"].as_array().unwrap().last().unwrap().clone();
        assert!(last["reason"].as_str().unwrap().contains(reason), "{last}");
        assert!(!body.to_string().contains(&bad));
    }
}

#[tokio::test]
async fn a_caller_of_another_trust_domain_is_403() {
    let fixture = start().await;
    let foreign = SpiffeId::parse("spiffe://elsewhere.example/ns/x/sa/x").unwrap();
    let outcome = fixture
        .probe
        .evaluate(Some(&foreign), Some("t"), now())
        .await;
    assert_eq!(outcome.status, 403);
    assert_eq!(checks(&outcome.body), [("caller".to_owned(), false)]);
}

#[tokio::test]
async fn the_page_lists_the_calls_without_any_token_and_the_buttons_give_401() {
    let fixture = start().await;
    let http = reqwest::Client::new();
    let post = |kind: &'static str| {
        let (http, url) = (http.clone(), format!("{}/selftest/{kind}", fixture.page));
        async move { http.post(url).send().await.unwrap() }
    };
    // Before one verified call the token tests have nothing to work with.
    assert_eq!(post("tampered").await.status(), 409);
    assert_eq!(post("expired").await.status(), 409);
    assert_eq!(post("none").await.status(), 200);

    let token = issue(&fixture.signer, &claims(now() + 900)).await.unwrap();
    whoami(&fixture, Some(&token)).await;
    whoami(&fixture, None).await;

    for (kind, reason) in [
        ("tampered", "invalid signature"),
        ("none", "no Txn-Token"),
        ("expired", "expired"),
    ] {
        let answer: Value = post(kind).await.json().await.unwrap();
        assert_eq!(answer["status"], 401, "{kind}: {answer}");
        assert!(
            answer["reason"].as_str().unwrap().contains(reason),
            "{answer}"
        );
    }

    let html = http
        .get(&fixture.page)
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(html.contains("Anna Example") && html.contains("anna@example.com"));
    assert!(html.contains("oid-anna") && html.contains("chain-1") && html.contains(AGENT));
    assert!(html.contains("FAIL"), "the call without a token is red");
    assert!(!html.contains(&token));
    assert!(!html.contains(token.split('.').nth(1).unwrap()));
}

#[tokio::test]
async fn the_page_answers_only_to_a_loopback_host_name() {
    let fixture = start().await;
    let port = fixture.page.rsplit(':').next().unwrap();
    let http = reqwest::Client::new();
    let rebound = http
        .get(&fixture.page)
        .header("Host", format!("probe.attacker.example:{port}"))
        .send()
        .await
        .unwrap();
    assert_eq!(rebound.status(), 403);
    let local = http
        .get(&fixture.page)
        .header("Host", format!("localhost:{port}"))
        .send()
        .await
        .unwrap();
    assert_eq!(local.status(), 200);
}
