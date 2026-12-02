//! The type check of `harness:<name>` entries against the target's root spec (ADR-0128 H13 type
//! check): the same rule as for local sub-agents (ADR-0101), plus what an A2A call cannot carry.

use std::path::Path;

use ahornblatt_agent_tree::{HarnessLinks, HarnessTypeProblem, TypeSeverity, check_harness_types};
use ahornblatt_spec::{AgentSpec, AgentSpecExt};

const TYPES: &str = r#"{ "Review": { "type": "object", "properties": { "ok": { "type": "boolean" } } },
                         "Draft": { "type": "object", "properties": { "text": { "type": "string" } } } }"#;

/// A workspace with the harnesses `caller` and `reviewer`; the reviewer's root spec has the
/// types `input` and `output` (`string`: none declared). Returns the caller's spec file whose
/// only node is an `agent` step on `harness:reviewer` declaring `declared_input` and
/// `declared_output`.
fn workspace(
    name: &str,
    (input, output): (&str, &str),
    (declared_input, declared_output): (&str, &str),
) -> (ahornblatt_test::TestDir, std::path::PathBuf) {
    let dir = ahornblatt_test::TestDir::new(&format!("tree-types-{name}"));
    let mut reviewer = serde_json::json!({
        "spec_version": 1, "name": "review", "model": { "provider": "ollama", "id": "m" },
        "types": serde_json::from_str::<serde_json::Value>(TYPES).unwrap(),
        "strategy": { "kind": "single_run" }
    });
    if input != "string" {
        reviewer["input"] = input.into();
    }
    if output != "string" {
        reviewer["output"] = output.into();
    }
    let caller = serde_json::json!({
        "spec_version": 1, "name": "caller", "model": { "provider": "ollama", "id": "m" },
        "types": serde_json::from_str::<serde_json::Value>(TYPES).unwrap(),
        "input": declared_input, "output": declared_output,
        "agent_tools": { "reviewer": { "url": "harness:reviewer", "description": "Reviews" } },
        "graph": {
            "nodes": [ { "id": "review", "kind": "agent", "params": {
                "agent": "reviewer", "input": declared_input, "output": declared_output } } ],
            "edges": [ { "from": "start", "to": "review" }, { "from": "review", "to": "finish" } ] }
    });
    for (folder, harness, spec, json) in [
        ("caller", "caller", "root.json", caller),
        ("reviewer", "reviewer", "review.json", reviewer),
    ] {
        std::fs::create_dir_all(dir.join(folder)).unwrap();
        std::fs::write(dir.join(format!("{folder}/{spec}")), json.to_string()).unwrap();
        std::fs::write(
            dir.join(format!("{folder}/{harness}.harness.json")),
            format!(r#"{{ "version": 1, "name": "{harness}", "spec": "{spec}" }}"#),
        )
        .unwrap();
    }
    std::fs::write(dir.join("ahornblatt.toml"), "").unwrap();
    let file = dir.join("caller/root.json");
    (dir, file)
}

fn all_problems(file: &Path, root: &Path) -> Vec<HarnessTypeProblem> {
    let spec = AgentSpec::from_json(&std::fs::read_to_string(file).unwrap()).unwrap();
    let links = HarnessLinks::in_workspace(root, None, "caller").unwrap();
    check_harness_types(&spec, &links)
}

fn problems(file: &Path, root: &Path) -> Vec<HarnessTypeProblem> {
    let mut found = all_problems(file, root);
    found.retain(|problem| problem.severity == TypeSeverity::Error);
    found
}

#[test]
fn matching_untyped_sides_are_fine() {
    let (dir, file) = workspace("untyped", ("string", "string"), ("string", "string"));

    assert_eq!(problems(&file, &dir), []);
}

#[test]
fn a_declared_input_type_that_is_not_the_targets_is_an_error_naming_both() {
    let (dir, file) = workspace("input", ("Review", "string"), ("Draft", "string"));

    let found = problems(&file, &dir);

    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].tool, "reviewer");
    assert_eq!(
        found[0].message,
        "harness:reviewer (reviewer/review.json) has the input type 'Review', but the node at \
         /graph/nodes/0/params declares 'Draft'"
    );
}

#[test]
fn a_declared_output_type_that_the_target_does_not_produce_is_an_error() {
    let (dir, file) = workspace("output", ("string", "string"), ("string", "Review"));

    let found = problems(&file, &dir);

    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(
        found[0].message,
        "harness:reviewer (reviewer/review.json) has the output type 'string', but the node at \
         /graph/nodes/0/params declares 'Review'"
    );
}

#[test]
fn a_flow_step_cannot_pass_or_receive_typed_values_over_a2a() {
    // Locally this pair is fine (ADR-0101); an A2A call carries text only.
    let (dir, file) = workspace("typed", ("Review", "Review"), ("Review", "Review"));

    let found = problems(&file, &dir);

    let messages: Vec<&str> = found.iter().map(|p| p.message.as_str()).collect();
    assert_eq!(
        messages,
        [
            "harness:reviewer (reviewer/review.json): an A2A call carries text only, but the node at \
             /graph/nodes/0/params declares the input type 'Review'; declare 'string'",
            "harness:reviewer (reviewer/review.json): an A2A call carries text only, but the node at \
             /graph/nodes/0/params declares the output type 'Review'; declare 'string'",
        ]
    );
}

#[test]
fn a_mismatch_is_reported_once_not_also_as_a_transport_problem() {
    let (dir, file) = workspace("once", ("string", "string"), ("Draft", "string"));

    assert_eq!(problems(&file, &dir).len(), 1);
}

fn read_options(links: HarnessLinks) -> ahornblatt_agent_tree::ReadOptions {
    ahornblatt_agent_tree::ReadOptions {
        providers: Some(vec!["ollama".to_owned()]),
        harness_links: Some(links),
        ..Default::default()
    }
}

/// Whether the read phase (generate/deploy view, links to the cluster) and the local-run read
/// accept the caller, as errors.
fn read_errors(file: &Path, dir: &Path) -> (String, String) {
    let deployed = HarnessLinks::in_workspace(dir, None, "caller").unwrap();
    let local = HarnessLinks::for_local_run(file).unwrap().unwrap();
    let errors = |links| match ahornblatt_agent_tree::AgentTree::read(file, &read_options(links)) {
        Ok(_) => String::new(),
        Err(errors) => errors.to_string(),
    };
    (errors(deployed), errors(local))
}

#[test]
fn generate_and_a_local_run_agree_on_a_mismatch() {
    let (dir, file) = workspace("agree", ("Review", "string"), ("Draft", "string"));

    let (deployed, local) = read_errors(&file, &dir);

    let expected = "the node at /graph/nodes/0/params declares 'Draft'";
    assert!(
        deployed.contains("/agent_tools/reviewer: harness:reviewer"),
        "{deployed}"
    );
    assert!(deployed.contains(expected), "{deployed}");
    assert!(
        local.contains("has the input type 'Review', but the node declares 'Draft'"),
        "{local}"
    );
}

#[test]
fn a_matching_untyped_pair_reads_both_ways() {
    let (dir, file) = workspace("agree-ok", ("string", "string"), ("string", "string"));

    assert_eq!(read_errors(&file, &dir), (String::new(), String::new()));
}

#[test]
fn a_typed_target_input_is_a_warning_for_the_model_that_calls_the_entry() {
    // No step uses the entry: the model calls it as a tool and writes the JSON into `request`.
    let (dir, file) = workspace("warn", ("Review", "string"), ("string", "string"));
    let mut caller: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    caller["graph"] = serde_json::json!({ "nodes": [], "edges": [] });
    std::fs::write(&file, caller.to_string()).unwrap();

    let found = all_problems(&file, &dir);

    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].severity, TypeSeverity::Warning);
    assert_eq!(
        found[0].message,
        "harness:reviewer (reviewer/review.json) has the input type 'Review': over A2A the calling model sends it as JSON text in `request`, not as typed arguments"
    );
}
