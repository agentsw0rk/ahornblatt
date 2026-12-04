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
