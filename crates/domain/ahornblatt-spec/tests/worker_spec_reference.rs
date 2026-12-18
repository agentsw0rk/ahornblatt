//! `worker_spec` and `envelope` on an `agent_tools` entry (ADR-0142 stage 5): what the spec alone
//! can check. Whether the file exists and fits the target's envelope is checked by the callers
//! that know the workspace (`ahornblatt-agent-tree`).

use ahornblatt_spec::{AgentSpec, AgentSpecExt, ValidationErrorKind};
use serde_json::{Value, json};

fn errors_of(agent_tool: Value) -> Vec<(String, ValidationErrorKind)> {
    AgentSpec::from_json(
        &json!({
            "spec_version": 1, "name": "agent",
            "model": { "provider": "ollama", "id": "m" },
            "agent_tools": { "digest": agent_tool },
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
fn a_harness_reference_with_a_worker_spec_and_a_description_is_valid() {
    assert_eq!(
        errors_of(json!({
            "url": "harness:summarizer", "worker_spec": "workers/digest.json",
            "description": "Summarises a text"
        })),
        []
    );
}

#[test]
fn a_pool_member_is_named_by_envelope() {
    assert_eq!(
        errors_of(json!({
            "url": "harness:pool", "worker_spec": "digest.json", "envelope": "research-worker",
            "description": "Summarises a text"
        })),
        []
    );
}

#[test]
fn a_worker_spec_needs_a_description_for_the_model() {
    assert_eq!(
        errors_of(json!({ "url": "harness:summarizer", "worker_spec": "digest.json" })),
        [(
            "/agent_tools/digest/description".to_owned(),
            ValidationErrorKind::MissingAgentDescription
        )]
    );
}

#[test]
fn a_worker_spec_goes_with_a_url_and_not_with_a_local_spec() {
    let errors =
        errors_of(json!({ "spec": "sub.json", "worker_spec": "d.json", "description": "x" }));
    assert!(
        errors.contains(&(
            "/agent_tools/digest/worker_spec".to_owned(),
            ValidationErrorKind::WorkerSpecNeedsWorkerUrl
        )),
        "{errors:?}"
    );
    // The address of a worker is allowed: the resolved reference of an image's copy.
    assert_eq!(
        errors_of(json!({
            "url": "https://summarizer.summarizer.svc:8443", "worker_spec": "d.json",
            "description": "x"
        })),
        []
    );
}

#[test]
fn an_envelope_without_a_worker_spec_is_refused() {
    assert_eq!(
        errors_of(json!({ "url": "harness:pool", "envelope": "research-worker" })),
        [(
            "/agent_tools/digest/envelope".to_owned(),
            ValidationErrorKind::EnvelopeWithoutWorkerSpec
        )]
    );
}

#[test]
fn the_envelope_name_and_the_path_must_be_usable() {
    let errors = errors_of(json!({
        "url": "harness:pool", "worker_spec": " ", "envelope": "Research Worker",
        "description": "x"
    }));
    let paths: Vec<_> = errors.iter().map(|(path, _)| path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "/agent_tools/digest/worker_spec",
            "/agent_tools/digest/envelope"
        ]
    );
}
