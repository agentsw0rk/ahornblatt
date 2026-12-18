//! The agent definition section (ADR-0143, F13.17): parsing and validation.

use ahornblatt_spec::AgentSpecExt;
use ahornblatt_spec::{AgentSpec, SpecError};
use serde_json::{Value, json};

fn developer() -> Value {
    json!({
        "schema_version": 1,
        "id": "developer",
        "version": "1.2.0",
        "role": "Software developer for the ahornblatt Rust workspace.",
        "goal": "Deliver small, review-ready changes.",
        "backstory": "You work in a checked-out git repository.",
        "working_principles": ["Read the code you change first."],
        "autonomy": {
            "independent_decisions": ["Names inside the named files."],
            "escalation_triggers": ["A new dependency is needed."],
            "escalation_report": ["What blocks you."]
        },
        "result": {
            "required_fields": ["status", "summary", "changes", "verification", "open_issues"],
            "allowed_statuses": ["completed", "blocked", "budget_exceeded"]
        }
    })
}

fn spec_with(definition: Value) -> Value {
    json!({
        "spec_version": 1, "name": "agent",
        "model": { "provider": "ollama", "id": "m" },
        "definition": definition,
        "strategy": { "kind": "single_run" }
    })
}

fn load(document: &Value) -> Result<AgentSpec, SpecError> {
    AgentSpec::from_json(&document.to_string())
}

#[test]
fn parses_a_definition_and_serializes_it_unchanged() {
    let spec = load(&spec_with(developer())).unwrap();

    let definition = spec.definition.as_ref().expect("definition");
    assert_eq!(definition.id, "developer");
    assert_eq!(definition.version, "1.2.0");
    assert_eq!(
        definition.autonomy.as_ref().unwrap().escalation_triggers,
        ["A new dependency is needed."]
    );
    assert_eq!(
        serde_json::to_value(&spec).unwrap()["definition"],
        developer()
    );
    assert_eq!(spec.validate(), Ok(()));
}

#[test]
fn a_spec_without_a_definition_serializes_without_the_keys() {
    let mut document = spec_with(developer());
    document.as_object_mut().unwrap().remove("definition");

    let spec = load(&document).unwrap();

    let written = serde_json::to_value(&spec).unwrap();
    assert!(written.get("definition").is_none(), "{written}");
    assert!(written.get("definition_file").is_none(), "{written}");
}

#[test]
fn an_unknown_field_is_refused_with_its_pointer() {
    let mut definition = developer();
    definition["autonomy"]["may_push"] = json!(["yes"]);
    let mut top = developer();
    top["persona"] = json!("x");

    let nested = load(&spec_with(definition)).unwrap_err().to_string();
    let flat = load(&spec_with(top)).unwrap_err().to_string();

    assert!(
        nested.starts_with("/definition/autonomy/may_push: unknown field"),
        "{nested}"
    );
    assert!(
        flat.starts_with("/definition/persona: unknown field"),
        "{flat}"
    );
}

/// The errors of `definition` as `(pointer, message)`.
fn problems(definition: Value) -> Vec<(String, String)> {
    problems_of(&spec_with(definition))
}

fn problems_of(document: &Value) -> Vec<(String, String)> {
    load(document)
        .unwrap()
        .validate()
        .err()
        .unwrap_or_default()
        .into_iter()
        .map(|error| (error.path, error.kind.to_string()))
        .collect()
}

/// The errors at `pointer`.
fn at(errors: Vec<(String, String)>, pointer: &str) -> Vec<(String, String)> {
    errors
        .into_iter()
        .filter(|(path, _)| path == pointer)
        .collect()
}

fn with(mutate: impl FnOnce(&mut Value)) -> Value {
    let mut definition = developer();
    mutate(&mut definition);
    definition
}

#[test]
fn refuses_wrong_identity_and_blank_texts_with_pointers() {
    let errors = problems(with(|d| {
        d["schema_version"] = json!(2);
        d["id"] = json!("Developer");
        d["version"] = json!(" ");
        d["role"] = json!("");
        d["goal"] = json!("  \n");
        d["backstory"] = json!(" ");
    }));

    let pointers: Vec<&str> = errors.iter().map(|(path, _)| path.as_str()).collect();
    assert_eq!(
        pointers,
        [
            "/definition/schema_version",
            "/definition/id",
            "/definition/version",
            "/definition/role",
            "/definition/goal",
            "/definition/backstory"
        ]
    );
    assert!(errors[0].1.contains("only 1"), "{errors:?}");
    assert!(errors[1].1.contains("not a valid ID"), "{errors:?}");
    assert!(errors[3].1.contains("must not be blank"), "{errors:?}");
}

#[test]
fn refuses_unknown_result_fields_and_statuses() {
    let errors = problems(with(|d| {
        d["result"]["required_fields"] = json!(["status", "mood", "progress"]);
        d["result"]["allowed_statuses"] = json!(["completed", "done"]);
    }));

    let pointers: Vec<&str> = errors.iter().map(|(path, _)| path.as_str()).collect();
    assert_eq!(
        pointers,
        [
            "/definition/result/required_fields/1",
            "/definition/result/allowed_statuses/1"
        ]
    );
    assert!(errors[0].1.contains("'mood' is not a field of AgentResult"));
    assert!(errors[0].1.contains("verification_calls"), "{errors:?}");
    assert!(
        errors[1]
            .1
            .contains("completed | blocked | budget_exceeded")
    );
}

#[test]
fn allowed_statuses_must_contain_completed() {
    let errors = problems(with(|d| {
        d["result"]["allowed_statuses"] = json!(["blocked"]);
    }));

    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].0, "/definition/result/allowed_statuses");
    assert!(errors[0].1.contains("must contain \"completed\""));
}

#[test]
fn leaving_budget_exceeded_out_only_warns() {
    let spec = load(&spec_with(with(|d| {
        d["result"]["allowed_statuses"] = json!(["completed", "blocked"]);
    })))
    .unwrap();

    let warnings = spec.warnings();

    assert_eq!(spec.validate(), Ok(()));
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert_eq!(warnings[0].pointer, "/definition/result/allowed_statuses");
    assert!(warnings[0].message.contains("budget_exceeded"));
    assert!(load(&spec_with(developer())).unwrap().warnings().is_empty());
}

#[test]
fn a_user_type_named_agent_result_collides() {
    let mut document = spec_with(developer());
    document["types"] = json!({ "AgentResult": { "type": "object", "properties": {} } });

    let errors = problems_of(&document);

    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].0, "/types/AgentResult");
    assert!(errors[0].1.contains("reserved"), "{errors:?}");
}

#[test]
fn with_a_result_the_output_must_stay_string() {
    let mut document = spec_with(developer());
    document["types"] = json!({ "Report": { "type": "object", "properties": {} } });
    document["output"] = json!("Report");
    let mut without_result = document.clone();
    without_result["definition"]
        .as_object_mut()
        .unwrap()
        .remove("result");

    // The edges of the strategy also complain about the changed output type; only the
    // definition's own error is of interest here.
    let errors = at(problems_of(&document), "/output");

    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].1.contains("string"), "{errors:?}");
    assert_eq!(at(problems_of(&without_result), "/output"), []);
}

#[test]
fn acceptance_criteria_must_be_a_list_of_text() {
    let pointer = "/types/WorkOrder/properties/acceptance_criteria";
    let order = |criteria: Value| {
        let mut document = spec_with(developer());
        document["types"] = json!({ "WorkOrder": { "type": "object",
            "properties": { "goal": { "type": "string" }, "acceptance_criteria": criteria } } });
        document["input"] = json!("WorkOrder");
        at(problems_of(&document), pointer)
    };

    let text = order(json!({ "type": "string" }));
    let numbers = order(json!({ "type": "array", "items": { "type": "integer" } }));
    let good = order(json!({ "type": "array", "items": { "type": "string" } }));

    assert_eq!(text.len(), 1, "{text:?}");
    assert_eq!(text[0].0, pointer);
    assert!(text[0].1.contains("array of string"), "{text:?}");
    assert_eq!(numbers[0].0, pointer);
    assert_eq!(good, []);
}

#[test]
fn refuses_blank_list_entries_with_the_entry_pointer() {
    let errors = problems(with(|d| {
        d["working_principles"] = json!(["fine", " "]);
        d["autonomy"]["independent_decisions"] = json!([""]);
        d["autonomy"]["escalation_triggers"] = json!(["ok", "ok", "\t"]);
        d["autonomy"]["escalation_report"] = json!([" "]);
    }));

    let pointers: Vec<&str> = errors.iter().map(|(path, _)| path.as_str()).collect();
    assert_eq!(
        pointers,
        [
            "/definition/working_principles/1",
            "/definition/autonomy/independent_decisions/0",
            "/definition/autonomy/escalation_triggers/2",
            "/definition/autonomy/escalation_report/0"
        ]
    );
}
