//! The pure types of tool network access (ADR-0135): grant, guest request and response, masking.

use std::time::Duration;

use ahornblatt_tools::{GuestHttpRequest, HostHeaders, Masker, NetworkGrant};

fn grant() -> NetworkGrant {
    NetworkGrant {
        allowed_hosts: vec!["api.miro.com".into()],
        headers: vec![HostHeaders {
            pattern: "api.miro.com".into(),
            headers: vec![("Authorization".into(), "Bearer s3cr3t-token".into())],
        }],
        ..NetworkGrant::default()
    }
}

#[test]
fn a_default_grant_has_the_documented_limits() {
    let grant = NetworkGrant::default();
    assert_eq!(grant.max_response_bytes, 1_048_576);
    assert_eq!(grant.request_timeout, Duration::from_secs(30));
    assert!(grant.methods.is_empty() && grant.insecure_http.is_empty());
}

#[test]
fn debug_of_a_grant_shows_header_names_but_never_values() {
    let text = format!("{:?}", grant());
    assert!(text.contains("Authorization"), "{text}");
    assert!(!text.contains("s3cr3t"), "{text}");
}

#[test]
fn the_masker_replaces_every_secret_of_the_grant() {
    let masker = grant().masker();
    assert_eq!(
        masker.mask("header was Bearer s3cr3t-token, token s3cr3t-token"),
        "header was ***, token ***"
    );
    assert_eq!(masker.mask("nothing here"), "nothing here");
}

#[test]
fn the_masker_knows_the_token_without_its_scheme() {
    assert_eq!(grant().masker().mask("echo: s3cr3t-token"), "echo: ***");
}

#[test]
fn short_secrets_are_not_masked() {
    let masker = Masker::new(["abc".to_owned(), "longer-secret".to_owned()]);
    assert_eq!(masker.mask("abc and longer-secret"), "abc and ***");
}

#[test]
fn extra_secrets_such_as_the_parts_of_a_basic_credential_are_masked() {
    let mut grant = grant();
    grant.extra_secrets = vec!["user-name".into(), "pass-word".into()];
    assert_eq!(grant.masker().mask("user-name:pass-word"), "***:***");
}

#[test]
fn a_guest_request_reads_from_json_with_defaults() {
    let request: GuestHttpRequest =
        GuestHttpRequest::from_json(r#"{"url":"https://a.example/x"}"#).unwrap();
    assert_eq!(request.method, "GET");
    assert!(request.headers.is_empty() && request.body.is_none());
    let full = GuestHttpRequest::from_json(
        r#"{"method":"post","url":"https://a.example","headers":[["A","b"],["A","c"]],"body":"x"}"#,
    )
    .unwrap();
    assert_eq!(full.method, "POST");
    assert_eq!(full.headers.len(), 2);
    assert_eq!(full.body.as_deref(), Some("x"));
}

#[test]
fn a_bad_guest_request_is_an_error_text() {
    assert!(
        GuestHttpRequest::from_json("not json")
            .unwrap_err()
            .contains("not valid JSON")
    );
    assert!(
        GuestHttpRequest::from_json("{}")
            .unwrap_err()
            .contains("url")
    );
    assert!(
        GuestHttpRequest::from_json(r#"{"url":"https://a","method":"TRACE"}"#)
            .unwrap_err()
            .contains("TRACE")
    );
    assert!(
        GuestHttpRequest::from_json(r#"{"url":"https://a","headers":[["Host","x"]]}"#)
            .unwrap_err()
            .contains("Host")
    );
}

#[test]
fn a_guest_response_writes_text_or_base64() {
    use ahornblatt_tools::GuestHttpResponse;
    let text = GuestHttpResponse {
        status: 200,
        headers: vec![("content-type".into(), "text/plain".into())],
        body: b"hello".to_vec(),
        truncated: false,
    };
    let json: serde_json::Value = serde_json::from_str(&text.to_json(&Masker::default())).unwrap();
    assert_eq!(json["ok"]["status"], 200);
    assert_eq!(json["ok"]["body"], "hello");
    assert_eq!(json["ok"]["base64"], false);
    let binary = GuestHttpResponse {
        body: vec![0xff, 0xfe],
        truncated: true,
        ..text
    };
    let json: serde_json::Value =
        serde_json::from_str(&binary.to_json(&Masker::default())).unwrap();
    assert_eq!(json["ok"]["base64"], true);
    assert_eq!(json["ok"]["body"], "//4=");
    assert_eq!(json["ok"]["truncated"], true);
}
