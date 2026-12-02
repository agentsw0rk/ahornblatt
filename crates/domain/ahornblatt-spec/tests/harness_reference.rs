//! `"url": "harness:<name>"` in `agent_tools` (ADR-0128 H13, stage 1): what the spec alone can check.

use ahornblatt_spec::{AgentSpec, AgentSpecExt, ValidationErrorKind};
use serde_json::{Value, json};

fn errors_of(agent_tool: Value) -> Vec<(String, ValidationErrorKind)> {
    AgentSpec::from_json(
        &json!({
            "spec_version": 1, "name": "agent",
            "model": { "provider": "ollama", "id": "m" },
            "agent_tools": { "billing": agent_tool },
            "graph": {
                "nodes": [ { "id": "call_llm", "kind": "llm_request" } ],
                "edges": [ { "from": "start", "to": "call_llm" },
                           { "from": "call_llm", "to": "finish", "when": { "kind": "on_assistant_message" } } ]
            }
        })
        .to_string(),
    )
    .unwrap()
    .validate()
    .err()
    .unwrap_or_default()
    .into_iter()
    .map(|e| (e.path, e.kind))
    .collect()
}

#[test]
fn a_harness_reference_without_headers_is_valid() {
    assert_eq!(errors_of(json!({ "url": "harness:billing" })), []);
}

#[test]
fn a_harness_reference_needs_a_harness_name() {
    let errors = errors_of(json!({ "url": "harness:Billing Dept" }));

    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].0, "/agent_tools/billing/url");
    assert!(matches!(
        errors[0].1,
        ValidationErrorKind::InvalidHarnessReference { .. }
    ));
}

#[test]
fn headers_are_refused_with_a_harness_reference() {
    assert_eq!(
        errors_of(json!({ "url": "harness:billing", "headers": { "X-A": "b" } })),
        [(
            "/agent_tools/billing/headers".to_owned(),
            ValidationErrorKind::HarnessReferenceWithHeaders
        )]
    );
}

#[test]
fn auth_with_a_harness_reference_may_only_give_the_id() {
    let id = "spiffe://agentswork.de/ns/billing/sa/billing";
    assert_eq!(
        errors_of(json!({ "url": "harness:billing", "auth": { "spiffe": { "id": id } } })),
        []
    );
    for spiffe in [
        json!({ "mode": "jwt", "audience": "x" }),
        json!({ "trust_domain": "agentswork.de" }),
    ] {
        assert_eq!(
            errors_of(json!({ "url": "harness:billing", "auth": { "spiffe": spiffe } })),
            [(
                "/agent_tools/billing/auth/spiffe".to_owned(),
                ValidationErrorKind::HarnessReferenceAuth
            )]
        );
    }
}

#[test]
fn id_path_names_the_server_in_the_trust_domain_of_the_own_identity() {
    let ok =
        json!({ "url": "https://b.svc:8443", "auth": { "spiffe": { "id_path": "/ns/b/sa/b" } } });
    assert_eq!(errors_of(ok), []);

    let both = json!({ "url": "https://b.svc:8443", "auth": { "spiffe": {
        "id": "spiffe://x.y/ns/b/sa/b", "id_path": "/ns/b/sa/b" } } });
    assert_eq!(
        errors_of(both),
        [(
            "/agent_tools/billing/auth/spiffe".to_owned(),
            ValidationErrorKind::SpiffeMatch
        )]
    );

    let bad = json!({ "url": "https://b.svc:8443", "auth": { "spiffe": { "id_path": "ns/b" } } });
    let errors = errors_of(bad);
    assert_eq!(errors[0].0, "/agent_tools/billing/auth/spiffe/id_path");
    assert!(matches!(
        errors[0].1,
        ValidationErrorKind::InvalidSpiffe { .. }
    ));
}
