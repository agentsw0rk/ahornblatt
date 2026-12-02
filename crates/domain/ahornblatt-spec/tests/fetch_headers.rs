//! `builtin_tools.fetch.headers`: headers the host adds per allowed host.

use ahornblatt_spec::{AgentSpec, AgentSpecExt, ValidationErrorKind};
use serde_json::{Value, json};

const ID: &str = "spiffe://agentswork.de/ns/git/sa/git";

fn errors(fetch: Value) -> Vec<(String, ValidationErrorKind)> {
    let spec = AgentSpec::from_json(
        &json!({
            "spec_version": 1, "name": "agent",
            "model": { "provider": "ollama", "id": "m" },
            "builtin_tools": { "tools": ["fetch"], "fetch": fetch },
            "strategy": { "kind": "single_run" }
        })
        .to_string(),
    )
    .unwrap();
    spec.validate()
        .err()
        .unwrap_or_default()
        .into_iter()
        .map(|e| (e.path, e.kind))
        .collect()
}

#[test]
fn headers_for_an_allowed_host_or_pattern_are_accepted() {
    assert_eq!(
        errors(json!({
            "allowed_hosts": ["api.miro.com", "*.example.com"],
            "headers": {
                "api.miro.com": { "Authorization": "Bearer ${MIRO_TOKEN}" },
                "*.example.com": { "X-Api-Key": "${KEY}" }
            }
        })),
        []
    );
}

#[test]
fn headers_for_a_pattern_that_is_not_in_allowed_hosts_are_an_error() {
    assert_eq!(
        errors(json!({
            "allowed_hosts": ["api.miro.com"],
            "headers": { "other.com": { "X-A": "b" } }
        })),
        [(
            "/builtin_tools/fetch/headers/other.com".to_owned(),
            ValidationErrorKind::HeadersHostNotAllowed {
                host: "other.com".into()
            }
        )]
    );
}

#[test]
fn a_header_name_that_is_not_valid_is_an_error() {
    assert_eq!(
        errors(json!({
            "allowed_hosts": ["api.miro.com"],
            "headers": { "api.miro.com": { "Bad Name": "b" } }
        })),
        [(
            "/builtin_tools/fetch/headers/api.miro.com/Bad Name".to_owned(),
            ValidationErrorKind::InvalidHeaderName {
                name: "Bad Name".into()
            }
        )]
    );
}

#[test]
fn an_authorization_header_and_auth_for_the_same_host_exclude_each_other() {
    assert_eq!(
        errors(json!({
            "allowed_hosts": ["git.svc", "*.svc"],
            "auth": { "git.svc": { "spiffe": { "id": ID } } },
            "headers": { "*.svc": { "authorization": "Bearer x" } }
        })),
        [(
            "/builtin_tools/fetch/headers/*.svc/authorization".to_owned(),
            ValidationErrorKind::AuthorizationHeaderWithAuth {
                host: "*.svc".into()
            }
        )]
    );
    // Another header next to auth is fine.
    assert_eq!(
        errors(json!({
            "allowed_hosts": ["git.svc"],
            "auth": { "git.svc": { "spiffe": { "id": ID } } },
            "headers": { "git.svc": { "X-Tenant": "a" } }
        })),
        []
    );
}
