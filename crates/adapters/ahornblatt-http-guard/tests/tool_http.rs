//! `GuardedToolHttp`: the port `ToolHttp` of tool ABI v2 on top of the guard (ADR-0135).

use std::time::Duration;

use ahornblatt_http_guard::GuardedToolHttp;
use ahornblatt_tools::{GuestHttpRequest, HostHeaders, NetworkGrant, ToolHttp};
use wiremock::matchers::{header, method};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn grant() -> NetworkGrant {
    NetworkGrant {
        allowed_hosts: vec!["127.0.0.1".into()],
        insecure_http: vec!["127.0.0.1".into()],
        ..NetworkGrant::default()
    }
}

fn request(url: String) -> GuestHttpRequest {
    GuestHttpRequest {
        method: "GET".into(),
        url,
        headers: Vec::new(),
        body: None,
    }
}

async fn send(
    grant: &NetworkGrant,
    request: GuestHttpRequest,
) -> Result<ahornblatt_tools::GuestHttpResponse, String> {
    GuardedToolHttp::new()
        .send(grant, request, Duration::from_secs(10))
        .await
}

#[tokio::test]
async fn a_granted_request_returns_status_headers_and_body() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_string("hi")
                .insert_header("x-a", "b"),
        )
        .mount(&server)
        .await;
    let response = send(&grant(), request(server.uri())).await.unwrap();
    assert_eq!(response.status, 200);
    assert_eq!(response.body, b"hi");
    assert!(response.headers.contains(&("x-a".into(), "b".into())));
}

#[tokio::test]
async fn the_header_of_the_grant_is_added_and_replaces_the_tools() {
    let server = MockServer::start().await;
    Mock::given(header("authorization", "Bearer from-grant"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&server)
        .await;
    let mut grant = grant();
    grant.headers = vec![HostHeaders {
        pattern: "127.0.0.1".into(),
        headers: vec![("Authorization".into(), "Bearer from-grant".into())],
    }];
    let mut call = request(server.uri());
    call.headers = vec![("authorization".into(), "Bearer from-the-tool".into())];
    assert_eq!(send(&grant, call).await.unwrap().status, 200);
}

#[tokio::test]
async fn plain_http_needs_an_insecure_http_entry() {
    let server = MockServer::start().await;
    let mut grant = grant();
    grant.insecure_http.clear();
    let error = send(&grant, request(server.uri())).await.unwrap_err();
    assert!(error.contains("https://"), "{error}");
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn methods_not_in_the_grant_are_refused() {
    let server = MockServer::start().await;
    let mut grant = grant();
    grant.methods = vec!["GET".into()];
    let mut call = request(server.uri());
    call.method = "DELETE".into();
    let error = send(&grant, call).await.unwrap_err();
    assert!(error.contains("method DELETE is not allowed"), "{error}");
}

#[tokio::test]
async fn the_response_limit_of_the_grant_cuts_the_body() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_string("x".repeat(4000)))
        .mount(&server)
        .await;
    let mut grant = grant();
    grant.max_response_bytes = 100;
    let response = send(&grant, request(server.uri())).await.unwrap();
    assert_eq!(response.body.len(), 100);
    assert!(response.truncated);
}

#[tokio::test]
async fn the_timeout_is_the_smaller_of_the_grant_and_what_is_left() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_delay(Duration::from_secs(5)))
        .mount(&server)
        .await;
    let mut grant = grant();
    grant.request_timeout = Duration::from_secs(60);
    let error = GuardedToolHttp::new()
        .send(&grant, request(server.uri()), Duration::from_millis(200))
        .await
        .unwrap_err();
    assert_eq!(error, "the request timed out");
}

#[tokio::test]
async fn a_host_that_is_not_granted_is_refused() {
    let mut grant = grant();
    grant.allowed_hosts = vec!["api.miro.com".into()];
    let error = send(&grant, request("http://127.0.0.1:1/".into()))
        .await
        .unwrap_err();
    assert!(
        error.contains("'127.0.0.1' is not in allowed_hosts (api.miro.com)"),
        "{error}"
    );
}

mod identity {
    use std::sync::{Arc, Mutex};

    use ahornblatt_spiffe::testing::{FakeIdentity, TestCa};
    use ahornblatt_spiffe::{AuthMode, ClientAuth, SpiffeId, SpiffeMatch, TlsIdentity};
    use ahornblatt_tools::GrantAuth;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    const SERVER: &str = "spiffe://agentswork.de/ns/git/sa/git";
    const CLIENT: &str = "spiffe://agentswork.de/ns/reviewer/sa/reviewer";

    /// An mTLS server that answers `hello` and records the request text.
    async fn https_server(ca: &TestCa) -> (u16, Arc<Mutex<Vec<String>>>) {
        let identity = FakeIdentity::with_ca(ca, SERVER);
        let config = identity.server_tls(&["agentswork.de".to_owned()]).unwrap();
        let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let record = Arc::clone(&seen);
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let (acceptor, record) = (acceptor.clone(), Arc::clone(&record));
                tokio::spawn(async move {
                    let Ok(mut tls) = acceptor.accept(stream).await else {
                        return;
                    };
                    let mut buffer = vec![0; 8192];
                    let Ok(read) = tls.read(&mut buffer).await else {
                        return;
                    };
                    record
                        .lock()
                        .unwrap()
                        .push(String::from_utf8_lossy(&buffer[..read]).into_owned());
                    let _ = tls
                        .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 5\r\nconnection: close\r\n\r\nhello")
                        .await;
                    let _ = tls.shutdown().await;
                });
            }
        });
        (port, seen)
    }

    fn grant_with(ca: &TestCa, mode: AuthMode) -> NetworkGrant {
        let identity = FakeIdentity::with_ca(ca, CLIENT);
        let expected = SpiffeMatch::Id(SpiffeId::parse(SERVER).unwrap());
        let audience = (mode == AuthMode::Jwt).then(|| "git".to_owned());
        let auth = ClientAuth::new(Arc::new(identity), mode, Some(expected), audience).unwrap();
        NetworkGrant {
            auth: vec![("127.0.0.1".into(), GrantAuth::new(Arc::new(auth)))],
            ..grant()
        }
    }

    #[tokio::test]
    async fn a_host_with_an_identity_is_called_with_it_and_the_modules_authorization_is_replaced() {
        let ca = TestCa::new("agentswork.de");
        let (port, seen) = https_server(&ca).await;
        let mut call = request(format!("https://127.0.0.1:{port}/x"));
        call.headers
            .push(("Authorization".into(), "Bearer from-the-module".into()));

        let response = send(&grant_with(&ca, AuthMode::Jwt), call).await.unwrap();

        assert_eq!(response.status, 200);
        let text = seen.lock().unwrap()[0].to_lowercase();
        assert!(text.contains("authorization: bearer "), "{text}");
        assert!(!text.contains("from-the-module"), "{text}");
    }

    struct Person;

    impl ahornblatt_tools::Delegation for Person {
        fn txn_token(&self) -> futures_util::future::BoxFuture<'_, Result<String, String>> {
            Box::pin(async { Ok("txn-of-anna".to_owned()) })
        }
    }

    async fn delegated(
        grant: &NetworkGrant,
        url: String,
    ) -> Result<ahornblatt_tools::GuestHttpResponse, String> {
        let person: Arc<dyn ahornblatt_tools::Delegation> = Arc::new(Person);
        ahornblatt_tools::with_delegation(Some(person), send(grant, request(url))).await
    }

    #[tokio::test]
    async fn inside_a_delegated_run_the_txn_token_goes_to_the_host_with_an_identity() {
        let ca = TestCa::new("agentswork.de");
        let (port, seen) = https_server(&ca).await;

        let grant = grant_with(&ca, AuthMode::Mtls);
        assert_eq!(
            delegated(&grant, format!("https://127.0.0.1:{port}/x"))
                .await
                .unwrap()
                .status,
            200
        );
        assert!(
            seen.lock().unwrap()[0]
                .to_lowercase()
                .contains("txn-token: txn-of-anna")
        );

        // Without a delegated run there is no header, with the same grant.
        send(&grant, request(format!("https://127.0.0.1:{port}/x")))
            .await
            .unwrap();
        assert!(!seen.lock().unwrap()[1].to_lowercase().contains("txn-token"));
    }

    #[tokio::test]
    async fn the_txn_token_never_goes_to_a_host_without_an_identity() {
        let ca = TestCa::new("agentswork.de");
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200))
            .mount(&server)
            .await;
        // The only identity entry is for another host.
        let mut grant = grant_with(&ca, AuthMode::Mtls);
        grant.auth[0].0 = "other.example".into();

        delegated(&grant, server.uri()).await.unwrap();

        let received = server.received_requests().await.unwrap();
        assert_eq!(received.len(), 1);
        assert!(received[0].headers.get("txn-token").is_none());
    }

    #[tokio::test]
    async fn mtls_checks_the_server_id_and_plain_http_to_the_host_is_refused() {
        let ca = TestCa::new("agentswork.de");
        let (port, _) = https_server(&ca).await;
        let grant = grant_with(&ca, AuthMode::Mtls);

        let ok = send(&grant, request(format!("https://127.0.0.1:{port}/x"))).await;
        assert_eq!(ok.unwrap().body, b"hello");

        let error = send(&grant, request(format!("http://127.0.0.1:{port}/x")))
            .await
            .unwrap_err();
        assert!(error.contains("workload identity"), "{error}");
    }
}
