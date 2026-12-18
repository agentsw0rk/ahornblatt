//! `model.allowed`: the models a caller may pick per message (ADR-0147 Q26, F09.21).

use ahornblatt_spec::AgentSpecExt;
use ahornblatt_spec::{AgentSpec, ValidationErrorKind};
use serde_json::{Value, json};

fn spec(model: Value) -> AgentSpec {
    AgentSpec::from_json(
        &json!({
            "name": "allowed", "spec_version": 1, "model": model,
            "strategy": { "kind": "single_run" }
        })
        .to_string(),
    )
    .unwrap()
}

fn errors(spec: &AgentSpec) -> Vec<(String, ValidationErrorKind)> {
    spec.validate()
        .unwrap_err()
        .into_iter()
        .map(|error| (error.path, error.kind))
        .collect()
}

#[test]
fn a_list_of_provider_and_model_ids_is_valid_and_its_providers_count() {
    let spec = spec(json!({
        "provider": "ollama", "id": "m", "allowed": ["openai/gpt-4o", "anthropic/claude-sonnet-4-5"]
    }));

    assert_eq!(spec.validate(), Ok(()));
    assert_eq!(spec.providers(), ["anthropic", "ollama", "openai"]);
    let uses: Vec<_> = spec.provider_uses();
    assert!(
        uses.contains(&("/model/allowed/0".to_owned(), "openai")),
        "{uses:?}"
    );
}

#[test]
fn an_empty_list_is_refused() {
    let spec = spec(json!({ "provider": "ollama", "id": "m", "allowed": [] }));

    assert_eq!(
        errors(&spec),
        [(
            "/model/allowed".to_owned(),
            ValidationErrorKind::EmptyAllowedModels
        )]
    );
}

#[test]
fn an_entry_must_be_provider_slash_id() {
    let spec = spec(json!({
        "provider": "ollama", "id": "m", "allowed": ["gpt-4o", "openai/", "/x", "openai/gpt-4o"]
    }));

    let bad = |entry: &str| ValidationErrorKind::InvalidAllowedModel {
        entry: entry.into(),
    };
    assert_eq!(
        errors(&spec),
        [
            ("/model/allowed/0".to_owned(), bad("gpt-4o")),
            ("/model/allowed/1".to_owned(), bad("openai/")),
            ("/model/allowed/2".to_owned(), bad("/x")),
        ]
    );
}

#[test]
fn only_the_main_model_has_a_list() {
    let spec = AgentSpec::from_json(
        &json!({
            "name": "allowed", "spec_version": 1,
            "model": { "provider": "ollama", "id": "m" },
            "subgraphs": { "s": { "input": "string", "output": "string",
                "model": { "provider": "ollama", "id": "n", "allowed": ["openai/gpt-4o"] },
                "graph": { "nodes": [], "edges": [ { "from": "start", "to": "finish" } ] } } },
            "strategy": { "kind": "single_run" }
        })
        .to_string(),
    )
    .unwrap();

    assert_eq!(
        errors(&spec),
        [(
            "/subgraphs/s/model/allowed".to_owned(),
            ValidationErrorKind::AllowedOnMainModelOnly
        )]
    );
}
