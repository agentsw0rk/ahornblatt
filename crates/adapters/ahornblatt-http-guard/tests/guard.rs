//! The guarded request against local HTTP servers (ADR-0135).

use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use ahornblatt_http_guard::{
    Guard, GuardConfig, GuardError, GuardRequest, GuardResponse, PlainHttp, Resolver,
};
use ahornblatt_tools::HostHeaders;
use futures_util::future::BoxFuture;
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// Plain http to 127.0.0.1 is what the test servers speak; the grant names it exactly.
fn config() -> GuardConfig {
    GuardConfig {
        allowed_hosts: vec!["127.0.0.1".into()],
        http: PlainHttp::Hosts(vec!["127.0.0.1".into()]),
        ..GuardConfig::default()
    }
}

fn get(url: String) -> GuardRequest {
    GuardRequest {
        method: "GET".into(),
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

#[tokio::test]
async fn a_request_to_a_granted_host_returns_status_headers_and_body() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/hello"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_string("hi")
                .insert_header("x-a", "b"),
        )
        .mount(&server)
        .await;

    let response = send(config(), get(format!("{}/hello", server.uri())))
        .await
        .unwrap();

    assert_eq!(response.status, 200);
    assert_eq!(response.body, b"hi");
    assert!(
        response
            .headers
            .contains(&("x-a".to_owned(), "b".to_owned()))
    );
    assert!(!response.truncated);
}

#[tokio::test]
async fn set_cookie_headers_are_not_handed_on() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).insert_header("set-cookie", "a=b"))
        .mount(&server)
        .await;
    let response = send(config(), get(server.uri())).await.unwrap();
    assert!(
        response
            .headers
            .iter()
            .all(|(name, _)| name != "set-cookie")
    );
}

#[tokio::test]
async fn plain_http_is_refused_unless_the_host_is_named_for_it() {
    let server = MockServer::start().await;
    let mut only_https = config();
    only_https.http = PlainHttp::Never;
    assert!(refusal(send(only_https, get(server.uri())).await).contains("https://"));

    // Another host in insecure_http does not help.
    let mut other = config();
    other.http = PlainHttp::Hosts(vec!["other.example".into()]);
    assert!(refusal(send(other, get(server.uri())).await).contains("https://"));

    // The right host with the wrong port does not either.
    let mut wrong_port = config();
    wrong_port.http = PlainHttp::Hosts(vec!["127.0.0.1:1".into()]);
    assert!(refusal(send(wrong_port, get(server.uri())).await).contains("https://"));

    // host:port with the right port does.
    let port = server.address().port();
    let mut right = config();
    right.http = PlainHttp::Hosts(vec![format!("127.0.0.1:{port}")]);
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(204))
        .mount(&server)
        .await;
    assert_eq!(send(right, get(server.uri())).await.unwrap().status, 204);

    let mut any = config();
    any.http = PlainHttp::Any;
    assert_eq!(send(any, get(server.uri())).await.unwrap().status, 204);
}

#[tokio::test]
async fn a_host_that_is_not_granted_is_refused_before_anything_is_sent() {
    let server = MockServer::start().await;
    let mut config = config();
    config.allowed_hosts = vec!["api.miro.com".into()];
    let text = refusal(send(config, get(server.uri())).await);
    assert!(
        text.contains("'127.0.0.1' is not in allowed_hosts (api.miro.com)"),
        "{text}"
    );
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn an_unsupported_scheme_is_refused() {
    let text = refusal(send(config(), get("ftp://127.0.0.1/x".into())).await);
    assert!(text.contains("scheme 'ftp'"), "{text}");
}

#[tokio::test]
async fn a_method_outside_the_granted_ones_is_refused() {
    let server = MockServer::start().await;
    let mut config = config();
    config.methods = Some(vec!["GET".into()]);
    let mut request = get(server.uri());
    request.method = "post".into();
    let text = refusal(send(config, request).await);
    assert!(
        text.contains("method POST is not allowed (methods: GET)"),
        "{text}"
    );
    assert!(server.received_requests().await.unwrap().is_empty());
}

struct Fixed(Vec<IpAddr>);

impl Resolver for Fixed {
    fn resolve<'a>(&'a self, _host: &'a str) -> BoxFuture<'a, Result<Vec<IpAddr>, String>> {
        let addresses = self.0.clone();
        Box::pin(async move { Ok(addresses) })
    }
}

#[tokio::test]
async fn a_name_that_resolves_to_a_private_address_is_refused_unless_listed_exactly() {
    let private: Vec<IpAddr> = vec!["10.0.0.5".parse().unwrap()];
    let mut wildcard = config();
    wildcard.allowed_hosts = vec!["*.example".into()];
    wildcard.http = PlainHttp::Any;
    let guard = Guard::new(wildcard).with_resolver(Arc::new(Fixed(private)));
    let text = refusal(guard.send(get("http://svc.example/".into())).await);
    assert!(
        text.contains("resolves to a private, loopback or link-local address"),
        "{text}"
    );
}

#[tokio::test]
async fn an_exactly_listed_host_may_resolve_to_a_private_address_and_the_connection_is_pinned() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_string("pinned"))
        .mount(&server)
        .await;
    let mut config = config();
    config.allowed_hosts = vec!["svc.example".into()];
    config.http = PlainHttp::Any;
    let guard =
        Guard::new(config).with_resolver(Arc::new(Fixed(vec!["127.0.0.1".parse().unwrap()])));
    let url = format!("http://svc.example:{}/", server.address().port());
    let response = guard.send(get(url)).await.unwrap();
    assert_eq!(response.body, b"pinned");
}

#[tokio::test]
async fn the_headers_of_the_config_are_added_and_replace_the_callers() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(header("authorization", "Bearer from-config"))
        .and(header("x-keep", "yes"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&server)
        .await;
    let mut config = config();
    config.headers = vec![HostHeaders {
        pattern: "127.0.0.1".into(),
        headers: vec![("Authorization".into(), "Bearer from-config".into())],
    }];
    let mut request = get(server.uri());
    request.headers = vec![
        ("Authorization".into(), "Bearer from-the-tool".into()),
        ("X-Keep".into(), "yes".into()),
    ];
    let response = send(config, request).await.unwrap();
    assert_eq!(response.status, 200);
    assert_eq!(
        response.notes,
        ["note: header authorization set by the spec"]
    );
}

#[tokio::test]
async fn the_request_body_is_sent() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(wiremock::matchers::body_string("payload"))
        .respond_with(ResponseTemplate::new(201))
        .mount(&server)
        .await;
    let mut request = get(server.uri());
    request.method = "POST".into();
    request.body = Some("payload".into());
    assert_eq!(send(config(), request).await.unwrap().status, 201);
}

#[tokio::test]
async fn an_oversize_body_is_cut_and_marked_truncated() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_string("x".repeat(5000)))
        .mount(&server)
        .await;
    let mut config = config();
    config.max_response_bytes = 1000;
    let response = send(config, get(server.uri())).await.unwrap();
    assert_eq!(response.body.len(), 1000);
    assert!(response.truncated);
}

#[tokio::test]
async fn a_slow_server_ends_in_a_timeout() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_delay(Duration::from_secs(5)))
        .mount(&server)
        .await;
    let mut config = config();
    config.timeout = Duration::from_millis(200);
    let error = send(config, get(server.uri())).await.unwrap_err();
    assert_eq!(error, GuardError::TimedOut);
}

#[tokio::test]
async fn error_texts_contain_neither_the_url_query_nor_a_header_value() {
    let mut config = config();
    config.headers = vec![HostHeaders {
        pattern: "127.0.0.1".into(),
        headers: vec![("Authorization".into(), "Bearer s3cr3t-token".into())],
    }];
    // Nothing listens on port 9: the connection fails.
    let error = send(config, get("http://127.0.0.1:9/path?key=topsecret".into()))
        .await
        .unwrap_err();
    let text = error.to_string();
    assert!(
        !text.contains("topsecret") && !text.contains("s3cr3t") && !text.contains("/path"),
        "{text}"
    );
}
