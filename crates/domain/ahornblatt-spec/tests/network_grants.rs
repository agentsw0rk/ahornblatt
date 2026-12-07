//! Network grants of tools and self-made tools (ADR-0135): `tools[].network`,
//! `self_tools.network`.

use ahornblatt_spec::{AgentSpec, AgentSpecExt, ValidationErrorKind};
use serde_json::{Value, json};

fn errors_of(extra: Value) -> Vec<(String, ValidationErrorKind)> {
    let mut doc = json!({
        "spec_version": 1, "name": "agent",
        "model": { "provider": "ollama", "id": "m" },
        "strategy": { "kind": "single_run" }
    });
    doc.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    let spec = AgentSpec::from_json(&doc.to_string()).unwrap();
    spec.validate()
        .err()
        .unwrap_or_default()
        .into_iter()
        .map(|e| (e.path, e.kind))
        .collect()
}

fn tool_errors(network: Value) -> Vec<(String, ValidationErrorKind)> {
    errors_of(json!({ "tools": [{
        "name": "board", "description": "d", "args": { "type": "object" },
        "code": "Ok(String::new())", "network": network
    }] }))
}

fn self_errors(network: Value) -> Vec<(String, ValidationErrorKind)> {
    errors_of(json!({ "self_tools": { "network": network } }))
}

#[test]
fn a_grant_with_a_host_and_a_method_is_accepted() {
    assert_eq!(
        tool_errors(
            json!({ "allowed_hosts": ["api.miro.com", "*.example.com"], "methods": ["GET", "POST"] })
        ),
        []
    );
    assert_eq!(
        self_errors(json!({ "allowed_hosts": ["api.miro.com"] })),
        []
    );
}

#[test]
fn a_grant_without_hosts_is_an_error() {
    assert_eq!(
        tool_errors(json!({ "allowed_hosts": [] })),
        [(
            "/tools/0/network/allowed_hosts".to_owned(),
            ValidationErrorKind::GrantWithoutHosts
        )]
    );
    assert_eq!(
        self_errors(json!({ "allowed_hosts": [] })),
        [(
            "/self_tools/network/allowed_hosts".to_owned(),
            ValidationErrorKind::GrantWithoutHosts
        )]
    );
}

#[test]
fn an_allowed_host_with_a_scheme_or_path_is_an_error() {
    assert_eq!(
        tool_errors(json!({ "allowed_hosts": ["ok.example", "https://bad.example/x"] })),
        [(
            "/tools/0/network/allowed_hosts/1".to_owned(),
            ValidationErrorKind::InvalidAllowedHost {
                host: "https://bad.example/x".into()
            }
        )]
    );
}

#[test]
fn a_method_outside_the_six_is_an_error() {
    assert_eq!(
        tool_errors(json!({ "allowed_hosts": ["a.example"], "methods": ["GET", "TRACE"] })),
        [(
            "/tools/0/network/methods/1".to_owned(),
            ValidationErrorKind::InvalidHttpMethod {
                method: "TRACE".into()
            }
        )]
    );
}

fn pointer_errors(errors: Vec<(String, ValidationErrorKind)>) -> Vec<String> {
    errors.into_iter().map(|(pointer, _)| pointer).collect()
}

#[test]
fn headers_for_an_allowed_host_with_placeholders_are_accepted() {
    assert_eq!(
        tool_errors(json!({
            "allowed_hosts": ["api.miro.com"],
            "headers": { "api.miro.com": {
                "Authorization": "Bearer ${MIRO_TOKEN}",
                "X-Basic": "${basic:USER_NAME:USER_PASS}"
            } }
        })),
        []
    );
}

#[test]
fn headers_for_a_host_that_is_not_allowed_are_an_error() {
    assert_eq!(
        tool_errors(json!({
            "allowed_hosts": ["api.miro.com"],
            "headers": { "other.com": { "X-A": "b" } }
        })),
        [(
            "/tools/0/network/headers/other.com".to_owned(),
            ValidationErrorKind::HeadersHostNotAllowed {
                host: "other.com".into()
            }
        )]
    );
}

#[test]
fn an_invalid_header_name_is_an_error() {
    assert_eq!(
        tool_errors(json!({
            "allowed_hosts": ["a.example"],
            "headers": { "a.example": { "bad name": "b" } }
        })),
        [(
            "/tools/0/network/headers/a.example/bad name".to_owned(),
            ValidationErrorKind::InvalidHeaderName {
                name: "bad name".into()
            }
        )]
    );
}

#[test]
fn headers_the_http_client_sets_cannot_be_configured() {
    for name in [
        "Host",
        "content-length",
        "Transfer-Encoding",
        "Connection",
        "Upgrade",
        "Proxy-Authorization",
        "TE",
        "Trailer",
        "Keep-Alive",
    ] {
        let errors = self_errors(json!({
            "allowed_hosts": ["a.example"],
            "headers": { "a.example": { name: "b" } }
        }));
        assert_eq!(
            errors,
            [(
                format!("/self_tools/network/headers/a.example/{name}"),
                ValidationErrorKind::ForbiddenGrantHeader { name: name.into() }
            )],
            "{name}"
        );
    }
}

#[test]
fn a_broken_placeholder_in_a_header_value_is_an_error() {
    for value in [
        "Bearer ${TOKEN",
        "${basic:ONLY_ONE}",
        "${x-y}",
        "${basic:A:b-c}",
    ] {
        let errors = tool_errors(json!({
            "allowed_hosts": ["a.example"],
            "headers": { "a.example": { "X-A": value } }
        }));
        assert_eq!(
            pointer_errors(errors.clone()),
            ["/tools/0/network/headers/a.example/X-A"],
            "{value}"
        );
        assert!(matches!(
            errors[0].1,
            ValidationErrorKind::InvalidPlaceholder { .. }
        ));
    }
}

#[test]
fn insecure_http_names_an_allowed_host_with_or_without_a_port() {
    assert_eq!(
        tool_errors(json!({
            "allowed_hosts": ["wiki.intra.example", "*.example.com"],
            "insecure_http": ["wiki.intra.example", "wiki.intra.example:8080"]
        })),
        []
    );
}

#[test]
fn insecure_http_for_a_host_that_is_not_allowed_is_an_error() {
    assert_eq!(
        tool_errors(json!({
            "allowed_hosts": ["a.example"],
            "insecure_http": ["b.example:80"]
        })),
        [(
            "/tools/0/network/insecure_http/0".to_owned(),
            ValidationErrorKind::InsecureHttpHostNotAllowed {
                host: "b.example".into()
            }
        )]
    );
}

#[test]
fn an_insecure_http_entry_that_is_no_host_or_host_port_is_an_error() {
    for entry in [
        "*.example.com",
        "a.example:",
        "a.example:99999",
        "http://a.example",
        "a.example/x",
        "",
    ] {
        assert_eq!(
            tool_errors(json!({
                "allowed_hosts": ["a.example", "*.example.com"],
                "insecure_http": [entry]
            })),
            [(
                "/tools/0/network/insecure_http/0".to_owned(),
                ValidationErrorKind::InvalidInsecureHttpEntry {
                    entry: entry.into()
                }
            )],
            "{entry}"
        );
    }
}

#[test]
fn the_limits_have_bounds() {
    assert_eq!(
        tool_errors(json!({
            "allowed_hosts": ["a.example"],
            "max_response_bytes": 67_108_864u64, "request_timeout_ms": 300_000
        })),
        []
    );
    for (field, value) in [
        ("max_response_bytes", 0u64),
        ("max_response_bytes", 67_108_865),
        ("request_timeout_ms", 0),
        ("request_timeout_ms", 300_001),
    ] {
        let errors = tool_errors(json!({ "allowed_hosts": ["a.example"], field: value }));
        assert_eq!(
            pointer_errors(errors.clone()),
            [format!("/tools/0/network/{field}")],
            "{field} {value}"
        );
        assert!(matches!(
            &errors[0].1,
            ValidationErrorKind::NetworkLimitOutOfRange { field: f, .. } if f == field
        ));
    }
}

mod auth {
    use super::*;

    fn kinds(errors: Vec<(String, ValidationErrorKind)>) -> Vec<(String, String)> {
        errors
            .into_iter()
            .map(|(p, k)| (p, k.to_string()))
            .collect()
    }

    const SPIFFE: &str = "spiffe://agentswork.de/ns/a/sa/a";

    #[test]
    fn a_workload_identity_for_an_allowed_host_is_accepted() {
        assert_eq!(
            tool_errors(json!({ "allowed_hosts": ["api.internal"],
                "auth": { "api.internal": { "spiffe": { "id": SPIFFE } } } })),
            []
        );
    }

    #[test]
    fn auth_for_a_host_that_is_not_allowed_is_an_error() {
        let errors = kinds(tool_errors(json!({ "allowed_hosts": ["a.example"],
            "auth": { "b.example": { "spiffe": { "id": SPIFFE } } } })));
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].0, "/tools/0/network/auth/b.example");
    }

    #[test]
    fn auth_excludes_an_authorization_header_and_plain_http_for_its_host() {
        let errors = kinds(tool_errors(json!({ "allowed_hosts": ["a.example"],
            "headers": { "a.example": { "Authorization": "Bearer ${T}" } },
            "insecure_http": ["a.example:8080"],
            "auth": { "a.example": { "spiffe": { "id": SPIFFE } } } })));
        let paths: Vec<&str> = errors.iter().map(|(p, _)| p.as_str()).collect();
        assert!(
            paths.contains(&"/tools/0/network/headers/a.example/Authorization"),
            "{errors:?}"
        );
        assert!(
            paths.contains(&"/tools/0/network/auth/a.example"),
            "{errors:?}"
        );
    }

    #[test]
    fn the_spiffe_rules_of_fetch_apply() {
        let errors = kinds(tool_errors(json!({ "allowed_hosts": ["a.example"],
            "auth": { "a.example": { "spiffe": { "mode": "jwt" } } } })));
        assert_eq!(
            errors[0].0, "/tools/0/network/auth/a.example/spiffe",
            "{errors:?}"
        );
    }

    #[test]
    fn self_tools_take_no_auth() {
        let errors = kinds(self_errors(json!({ "allowed_hosts": ["a.example"],
            "auth": { "a.example": { "spiffe": { "id": SPIFFE } } } })));
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].0, "/self_tools/network/auth");
    }
}
