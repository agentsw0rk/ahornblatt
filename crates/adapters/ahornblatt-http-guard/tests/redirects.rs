//! Redirects are followed by hand and every hop is checked again (ADR-0135).

use std::net::IpAddr;
use std::sync::{Arc, Mutex};

use ahornblatt_http_guard::{
    Guard, GuardConfig, GuardError, GuardRequest, GuardResponse, HopHook, HopOutcome, PlainHttp,
    Resolver,
};
use ahornblatt_spiffe::testing::{FakeIdentity, TestCa};
use ahornblatt_spiffe::{AuthMode, ClientAuth, SpiffeId, SpiffeMatch, TlsIdentity};
use ahornblatt_tools::HostHeaders;
use futures_util::future::BoxFuture;
use reqwest::header::{HeaderName, HeaderValue};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn config() -> GuardConfig {
    GuardConfig {
        allowed_hosts: vec!["127.0.0.1".into()],
        http: PlainHttp::Hosts(vec!["127.0.0.1".into()]),
        ..GuardConfig::default()
    }
}

fn request(method: &str, url: String) -> GuardRequest {
    GuardRequest {
        method: method.into(),
        url,
        headers: Vec::new(),
        body: None,
    }
}

async fn send(config: GuardConfig, request: GuardRequest) -> Result<GuardResponse, GuardError> {
    Guard::new(config).send(request).await
}

fn refusal(result: Result<GuardResponse, GuardError>) -> String {
    match result.unwrap_err() {
        GuardError::Refused(text) => text,
        other => panic!("not a refusal: {other:?}"),
    }
}

fn redirect(status: u16, to: &str) -> ResponseTemplate {
    ResponseTemplate::new(status).insert_header("location", to)
}

#[tokio::test]
async fn a_redirect_to_the_same_host_is_followed_and_a_post_becomes_a_get() {
    let server = MockServer::start().await;
    Mock::given(path("/a"))
        .respond_with(redirect(302, "/b"))
        .mount(&server)
        .await;
    Mock::given(path("/b"))
        .respond_with(ResponseTemplate::new(200).set_body_string("there"))
        .mount(&server)
        .await;
    let mut post = request("POST", format!("{}/a", server.uri()));
    post.body = Some("payload".into());

    let response = send(config(), post).await.unwrap();

    assert_eq!(response.body, b"there");
    let seen = server.received_requests().await.unwrap();
    assert_eq!(seen[1].method.to_string(), "GET");
    assert!(seen[1].body.is_empty());
}

#[tokio::test]
async fn a_307_keeps_method_and_body() {
    let server = MockServer::start().await;
    Mock::given(path("/a"))
        .respond_with(redirect(307, "/b"))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/b"))
        .respond_with(ResponseTemplate::new(201))
        .mount(&server)
        .await;
    let mut post = request("POST", format!("{}/a", server.uri()));
    post.body = Some("payload".into());
    assert_eq!(send(config(), post).await.unwrap().status, 201);
    assert_eq!(
        server.received_requests().await.unwrap()[1].body,
        b"payload"
    );
}

#[tokio::test]
async fn a_redirect_into_the_own_network_is_refused() {
    for target in [
        "http://10.0.0.5/",
        "http://169.254.169.254/latest/meta-data",
        "http://192.168.1.1/",
        "http://localhost/",
        "http://[::1]/",
    ] {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(redirect(302, target))
            .mount(&server)
            .await;
        let mut config = config();
        config.http = PlainHttp::Any;
        let text = refusal(send(config, request("GET", server.uri())).await);
        assert!(text.contains("is not in allowed_hosts"), "{target}: {text}");
    }
}

struct Fixed(Vec<IpAddr>);

impl Resolver for Fixed {
    fn resolve<'a>(&'a self, _host: &'a str) -> BoxFuture<'a, Result<Vec<IpAddr>, String>> {
        let addresses = self.0.clone();
        Box::pin(async move { Ok(addresses) })
    }
}

#[tokio::test]
async fn a_redirect_to_a_name_that_resolves_to_a_private_address_is_refused() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(redirect(302, "http://rebind.example/"))
        .mount(&server)
        .await;
    let mut config = config();
    config.allowed_hosts = vec!["127.0.0.1".into(), "*.example".into()];
    config.http = PlainHttp::Any;
    let guard =
        Guard::new(config).with_resolver(Arc::new(Fixed(vec!["10.0.0.5".parse().unwrap()])));
    let text = refusal(guard.send(request("GET", server.uri())).await);
    assert!(
        text.contains("resolves to a private, loopback or link-local address"),
        "{text}"
    );
}

#[tokio::test]
async fn the_headers_for_one_host_are_not_sent_to_the_host_a_redirect_leads_to() {
    let (first, second) = (MockServer::start().await, MockServer::start().await);
    let target = format!("http://b.example:{}/x", second.address().port());
    Mock::given(method("GET"))
        .respond_with(redirect(302, &target))
        .mount(&first)
        .await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&second)
        .await;
    let config = GuardConfig {
        allowed_hosts: vec!["a.example".into(), "b.example".into()],
        http: PlainHttp::Any,
        headers: vec![HostHeaders {
            pattern: "a.example".into(),
            headers: vec![("X-Grant".into(), "grant-secret".into())],
        }],
        ..GuardConfig::default()
    };
    let guard =
        Guard::new(config).with_resolver(Arc::new(Fixed(vec!["127.0.0.1".parse().unwrap()])));
    let mut call = request(
        "GET",
        format!("http://a.example:{}/", first.address().port()),
    );
    call.headers = vec![("Authorization".into(), "Bearer tool-credential".into())];

    guard.send(call).await.unwrap();

    let at_first = &first.received_requests().await.unwrap()[0];
    assert!(at_first.headers.contains_key("x-grant"));
    assert!(at_first.headers.contains_key("authorization"));
    let at_second = &second.received_requests().await.unwrap()[0];
    assert!(!at_second.headers.contains_key("x-grant"));
    assert!(!at_second.headers.contains_key("authorization"));
}

#[tokio::test]
async fn more_than_five_redirects_are_an_error() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(redirect(302, "/again"))
        .mount(&server)
        .await;
    let error = send(config(), request("GET", server.uri()))
        .await
        .unwrap_err();
    assert_eq!(error, GuardError::TooManyRedirects(5));
    assert_eq!(error.to_string(), "too many redirects (more than 5)");
    assert_eq!(server.received_requests().await.unwrap().len(), 6);
}

// --- https -> http through an mTLS server and a hook that brings the client identity ---

const SERVER: &str = "spiffe://agentswork.de/ns/git/sa/git";
const CLIENT: &str = "spiffe://agentswork.de/ns/reviewer/sa/reviewer";

async fn https_server(ca: &TestCa, answer: String) -> u16 {
    let identity = FakeIdentity::with_ca(ca, SERVER);
    let config = identity.server_tls(&["agentswork.de".to_owned()]).unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let (acceptor, answer) = (acceptor.clone(), answer.clone());
            tokio::spawn(async move {
                let Ok(mut tls) = acceptor.accept(stream).await else {
                    return;
                };
                let mut buffer = vec![0; 8192];
                let _ = tls.read(&mut buffer).await;
                let _ = tls.write_all(answer.as_bytes()).await;
                let _ = tls.shutdown().await;
            });
        }
    });
    port
}

/// Gives every https hop the client identity of a workload.
struct Identity(Arc<ClientAuth>, Mutex<Vec<String>>);

impl HopHook for Identity {
    fn on_hop<'a>(
        &'a self,
        host: &'a str,
        scheme: &'a str,
        builder: reqwest::ClientBuilder,
    ) -> BoxFuture<'a, HopOutcome> {
        Box::pin(async move {
            self.1.lock().unwrap().push(format!("{scheme}://{host}"));
            if scheme != "https" {
                return Ok((builder, Vec::new()));
            }
            let tls = self
                .0
                .tls_config()
                .map_err(|e| e.to_string())?
                .expect("mtls");
            Ok((
                builder.use_preconfigured_tls(tls),
                vec![(
                    HeaderName::from_static("x-hook"),
                    HeaderValue::from_static("on"),
                )],
            ))
        })
    }
}

fn identity(ca: &TestCa) -> Arc<Identity> {
    let id = FakeIdentity::with_ca(ca, CLIENT);
    let expected = SpiffeMatch::Id(SpiffeId::parse(SERVER).unwrap());
    let auth = ClientAuth::new(Arc::new(id), AuthMode::Mtls, Some(expected), None).unwrap();
    Arc::new(Identity(Arc::new(auth), Mutex::new(Vec::new())))
}

#[tokio::test]
async fn the_hook_runs_on_every_hop_and_https_works_with_it() {
    let ca = TestCa::new("agentswork.de");
    let port = https_server(
        &ca,
        "HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok".into(),
    )
    .await;
    let hook = identity(&ca);
    let guard = Guard::new(config()).with_hook(hook.clone());
    let response = guard
        .send(request("GET", format!("https://127.0.0.1:{port}/")))
        .await
        .unwrap();
    assert_eq!(response.body, b"ok");
    assert_eq!(hook.1.lock().unwrap().as_slice(), ["https://127.0.0.1"]);
}

#[tokio::test]
async fn a_redirect_from_https_to_http_is_refused() {
    let plain = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&plain)
        .await;
    let ca = TestCa::new("agentswork.de");
    let answer = format!(
        "HTTP/1.1 302 Found\r\nlocation: {}/secret\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
        plain.uri()
    );
    let port = https_server(&ca, answer).await;
    let guard = Guard::new(config()).with_hook(identity(&ca));
    let text = refusal(
        guard
            .send(request("GET", format!("https://127.0.0.1:{port}/")))
            .await,
    );
    assert_eq!(text, "refused: redirect from https to http");
    assert!(plain.received_requests().await.unwrap().is_empty());
}
