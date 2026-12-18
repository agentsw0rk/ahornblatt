//! `definition_file` is resolved before validation, like `tool_files` (ADR-0143 D2, ADR-0073).

use std::path::Path;

use ahornblatt_agent_tree::{AgentTree, ReadOptions, read_spec};
use serde_json::{Value, json};

fn definition() -> Value {
    json!({
        "schema_version": 1,
        "id": "developer",
        "version": "1.2.0",
        "role": "Software developer.",
        "goal": "Deliver small changes."
    })
}

fn write(dir: &Path, name: &str, document: &Value) {
    std::fs::write(dir.join(name), document.to_string()).unwrap();
}

fn spec(extra: Value) -> Value {
    let mut spec = json!({
        "spec_version": 1, "name": "developer",
        "model": { "provider": "ollama", "id": "m" },
        "strategy": { "kind": "single_run" }
    });
    for (key, value) in extra.as_object().unwrap() {
        spec[key] = value.clone();
    }
    spec
}

fn read_errors(dir: &Path) -> String {
    AgentTree::read(&dir.join("developer.json"), &ReadOptions::default())
        .unwrap_err()
        .to_string()
}

#[test]
fn a_definition_file_becomes_the_definition_of_the_spec() {
    let dir = ahornblatt_test::TestDir::new("definition-file");
    write(&dir, "developer.agent.json", &definition());
    write(
        &dir,
        "developer.json",
        &spec(json!({ "definition_file": "developer.agent.json" })),
    );

    let tree = AgentTree::read(&dir.join("developer.json"), &ReadOptions::default()).unwrap();
    let plain = read_spec(&dir.join("developer.json")).unwrap();

    let definition = tree.root().spec().definition.as_ref().expect("definition");
    assert_eq!(definition.id, "developer");
    assert_eq!(plain.definition.as_ref(), Some(definition));
}

#[test]
fn listing_the_files_of_a_spec_with_a_definition_file_still_finds_the_others() {
    let dir = ahornblatt_test::TestDir::new("definition-references");
    let document = spec(json!({
        "definition_file": "developer.agent.json",
        "tools_dir": "tools"
    }));

    let references = ahornblatt_agent_tree::file_references(&document, dir.path());

    let pointers: Vec<&str> = references.iter().map(|r| r.pointer.as_str()).collect();
    assert_eq!(pointers, ["/tools_dir"]);
}

#[test]
fn both_an_inline_definition_and_a_file_are_refused() {
    let dir = ahornblatt_test::TestDir::new("definition-both");
    write(&dir, "developer.agent.json", &definition());
    write(
        &dir,
        "developer.json",
        &spec(json!({ "definition_file": "developer.agent.json", "definition": definition() })),
    );

    let error = read_errors(&dir);

    assert!(
        error.contains(":/definition_file: the spec also has an inline definition"),
        "{error}"
    );
}

#[test]
fn a_missing_or_malformed_file_keeps_the_pointer() {
    let dir = ahornblatt_test::TestDir::new("definition-broken");
    write(
        &dir,
        "developer.json",
        &spec(json!({ "definition_file": "nope.agent.json" })),
    );
    let missing = read_errors(&dir);
    std::fs::write(dir.join("nope.agent.json"), "{ kaputt").unwrap();
    let malformed = read_errors(&dir);
    let mut no_goal = definition();
    no_goal.as_object_mut().unwrap().remove("goal");
    write(&dir, "nope.agent.json", &no_goal);
    let format = read_errors(&dir);
    let mut typo = definition();
    typo["autonomy"] = json!({ "may_push": [] });
    write(&dir, "nope.agent.json", &typo);
    let unknown = read_errors(&dir);

    assert!(missing.contains(":/definition_file: "), "{missing}");
    assert!(missing.contains("nope.agent.json"), "{missing}");
    assert!(malformed.contains(":/definition_file: "), "{malformed}");
    assert!(malformed.contains("not JSON"), "{malformed}");
    assert!(
        format.contains(":/definition_file: nope.agent.json:/goal: missing required field"),
        "{format}"
    );
    assert!(
        unknown.contains(":/definition_file: nope.agent.json:/autonomy/may_push: unknown field"),
        "{unknown}"
    );
}

#[test]
fn semantic_errors_of_the_file_come_at_the_definition_pointer() {
    let dir = ahornblatt_test::TestDir::new("definition-semantic");
    let mut blank = definition();
    blank["goal"] = json!(" ");
    write(&dir, "developer.agent.json", &blank);
    write(
        &dir,
        "developer.json",
        &spec(json!({ "definition_file": "developer.agent.json" })),
    );

    let error = read_errors(&dir);

    assert!(
        error.contains(":/definition/goal: must not be blank"),
        "{error}"
    );
}
