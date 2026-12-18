//! The example specs of the handbooks must be valid – so the documentation does not go stale
//! unnoticed: `docs/user-guide/examples/*.json` (English) and `docs/handbuch/beispiele/*.json`
//! (German version, ADR-0090 addendum). Tool files are in subdirectories.

use ahornblatt_spec::AgentSpecExt;
use std::path::PathBuf;

use ahornblatt_host::loader::load_spec;

/// Checks all specs in `dir` (relative to the workspace); `first` must be among them.
fn check_examples(dir: &str, first: &str) {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .join(dir);
    let mut checked = Vec::new();
    for entry in
        std::fs::read_dir(&dir).unwrap_or_else(|error| panic!("{}: {error}", dir.display()))
    {
        let path = entry.unwrap().path();
        if path
            .extension()
            .is_some_and(|extension| extension == "json")
        {
            let spec = load_spec(&path).unwrap_or_else(|error| panic!("{error}"));
            if let Err(errors) = spec.validate() {
                panic!("{}: {errors:#?}", path.display());
            }
            checked.push(path);
        }
    }

    assert!(
        checked.iter().any(|path| path.ends_with(first)),
        "{first} is missing: {checked:?}"
    );
}

#[test]
fn every_example_of_the_user_guide_is_a_valid_spec() {
    check_examples("docs/user-guide/examples", "01-hello.json");
}

#[test]
fn the_example_harness_of_the_user_guide_has_schedules_and_names_an_existing_spec() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../docs/user-guide/examples");
    let file = dir.join("14-schedules/reporter.harness.json");

    let json = std::fs::read_to_string(&file).unwrap();
    let harness = ahornblatt_spec::Harness::parse(&json).unwrap_or_else(|error| panic!("{error}"));

    assert!(
        file.parent().unwrap().join(&harness.spec).is_file(),
        "{}",
        harness.spec
    );
    assert!(harness.schedules.iter().any(|s| s.grant.is_none()));
    assert!(harness.schedules.iter().any(|s| s.grant.is_some()));
}

#[test]
fn the_developer_example_reads_its_definition_from_the_definition_file() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../docs/user-guide/examples");
    let file = dir.join("15-definition/developer.json");

    let spec = load_spec(&file).unwrap_or_else(|error| panic!("{error}"));
    if let Err(errors) = spec.validate() {
        panic!("{}: {errors:#?}", file.display());
    }
    let input: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(dir.join("15-definition/developer.input.json")).unwrap(),
    )
    .unwrap();

    let definition = spec.definition.as_ref().expect("definition");
    assert_eq!(
        (definition.id.as_str(), definition.version.as_str()),
        ("developer", "1.2.0")
    );
    assert_eq!(spec.input, "WorkOrder");
    assert_eq!(
        input["acceptance_criteria"].as_array().map(Vec::len),
        Some(2)
    );
    assert!(definition.result.is_some() && definition.autonomy.is_some());
    // The strategy takes the goal of the work order as the first message; the whole work order
    // is the pinned task of the prompt (ADR-0143 stage 2).
    assert!(spec.graph.nodes.iter().any(|node| node.id == "task"
        && node.kind == "get_field"
        && node.params == Some(serde_json::json!({ "type": "WorkOrder", "field": "goal" }))));
    // The result contract (stage 3): the strategy ends with the checked `AgentResult`.
    assert_eq!(spec.output, "AgentResult");
    assert!(
        spec.graph
            .nodes
            .iter()
            .any(|node| node.id == "report" && node.kind == "report_result")
    );
    assert_eq!(
        spec.types["AgentResult"]["required"]
            .as_array()
            .map(Vec::len),
        Some(5)
    );
    let task = ahornblatt_spec::render_task(&input);
    assert!(
        task.starts_with("# Current task\nGoal: Reject a blank goal"),
        "{task}"
    );
    assert!(task.contains("Acceptance criteria:\n1. A definition whose goal is blank"));
}

/// Loads an example of chapter 17 and runs it against a model stand-in.
fn definition_example(
    name: &str,
    mock: ahornblatt_test::MockLlmClient,
) -> ahornblatt_interpreter::InterpretedAgent {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../docs/user-guide/examples");
    let spec = load_spec(&dir.join("15-definition").join(name)).unwrap_or_else(|e| panic!("{e}"));
    spec.validate().unwrap_or_else(|e| panic!("{name}: {e:#?}"));
    let executor = ahornblatt_llm::PromptExecutor::builder()
        .client("ollama", std::sync::Arc::new(mock))
        .build();
    ahornblatt_interpreter::Interpreter::new(std::sync::Arc::new(executor))
        .load(&spec)
        .unwrap()
}

fn upgrader_order() -> serde_json::Value {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../docs/user-guide/examples");
    let text = std::fs::read_to_string(dir.join("15-definition/upgrader.input.json")).unwrap();
    serde_json::from_str(&text).unwrap()
}

#[tokio::test]
async fn the_upgrader_example_blocks_with_a_report_and_continues_with_a_decision() {
    let mock = ahornblatt_test::MockLlmClient::new("working")
        .answer_when_contains(
            "Pinned serde_json 1.0.200.",
            r#"{ "status": "completed", "summary": "Upgraded.", "criteria_met": [1], "open_issues": [] }"#,
        )
        .answer_when_contains("Use serde_json 1.0.200 only.", "Pinned serde_json 1.0.200.")
        .answer_when_contains(
            "Report the result of your work now",
            r#"{ "status": "blocked", "summary": "Stopped.", "open_issues": ["Which version?"],
                 "escalation": "The latest 1.x needs a new dependency. Options: pin 1.0.200 or add it." }"#,
        );
    let agent = definition_example("upgrader.json", mock);
    let store =
        std::sync::Arc::new(ahornblatt_agents::checkpoints::MemoryCheckpointStore::default());

    let blocked = agent
        .run_checkpointed(upgrader_order(), store.clone(), "run-1")
        .await
        .unwrap();
    assert_eq!(blocked["status"], "blocked");
    assert!(blocked["escalation"].as_str().unwrap().contains("Options"));

    let done = agent
        .continue_with(store, "run-1", "Use serde_json 1.0.200 only.")
        .await
        .unwrap();
    assert_eq!(done["status"], "completed");
    assert_eq!(done["criteria_met"], serde_json::json!([1]));
}

#[tokio::test]
async fn the_upgrader_budget_example_ends_with_a_runtime_built_budget_exceeded_result() {
    let agent = definition_example(
        "upgrader-budget.json",
        ahornblatt_test::MockLlmClient::new("Still working on it."),
    );

    let result = agent
        .run_checkpointed(
            upgrader_order(),
            std::sync::Arc::new(ahornblatt_agents::checkpoints::MemoryCheckpointStore::default()),
            "run-1",
        )
        .await
        .unwrap();

    assert_eq!(result["status"], "budget_exceeded");
    assert!(
        result["summary"]
            .as_str()
            .unwrap()
            .starts_with("Stopped by the runtime:"),
        "{result}"
    );
    assert_eq!(result["criteria_met"], serde_json::json!([]));
}

#[test]
fn every_example_of_the_german_handbook_is_a_valid_spec() {
    check_examples("docs/handbuch/beispiele", "01-hallo.json");
}

#[test]
fn the_worker_example_envelope_is_clean_and_admits_the_example_task() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../docs/user-guide/examples/18-worker");
    let envelope = ahornblatt_spec::WorkerEnvelope::parse(
        &std::fs::read_to_string(dir.join("envelope.json")).unwrap(),
    )
    .unwrap_or_else(|error| panic!("{error}"));
    assert!(envelope.check().is_empty(), "{:?}", envelope.check());

    let task: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("task.json")).unwrap()).unwrap();
    let spec = ahornblatt_spec::AgentSpec::from_json(&task["spec"].to_string()).unwrap();
    if let Err(violations) = ahornblatt_spec::admit(&envelope, &spec) {
        panic!("{violations:#?}");
    }
}

#[test]
fn the_worker_example_harnesses_are_valid_and_the_pool_names_its_members() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../docs/user-guide/examples/18-worker");

    let single = ahornblatt_host::project::check_harness(&dir.join("research.harness.json"))
        .unwrap_or_else(|error| panic!("{error}"));
    let pool = ahornblatt_host::project::check_harness(&dir.join("pool.harness.json"))
        .unwrap_or_else(|error| panic!("{error}"));

    assert!(
        single.summary.contains("sandbox class gvisor"),
        "{}",
        single.summary
    );
    assert!(
        pool.summary.contains("serves research, digest"),
        "{}",
        pool.summary
    );
    assert_eq!(
        pool.warnings.len(),
        1,
        "the pool's credentials differ: {:?}",
        pool.warnings
    );
}

#[test]
fn the_example_task_fits_the_envelope_of_the_worker_harness_too() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../docs/user-guide/examples/18-worker");
    let harness = ahornblatt_spec::Harness::parse(
        &std::fs::read_to_string(dir.join("research.harness.json")).unwrap(),
    )
    .unwrap();
    let task: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("task.json")).unwrap()).unwrap();
    let spec = ahornblatt_spec::AgentSpec::from_json(&task["spec"].to_string()).unwrap();

    if let Err(violations) = ahornblatt_spec::admit(harness.worker.as_ref().unwrap(), &spec) {
        panic!("{violations:#?}");
    }
}

#[test]
fn the_example_caller_sends_a_spec_that_fits_the_envelopes_of_its_targets() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../docs/user-guide/examples/18-worker");
    let file = dir.join("caller.json");
    let links = ahornblatt_agent_tree::HarnessLinks::in_workspace(&dir, None, "editor").unwrap();

    let tree = ahornblatt_host::agent_tree::read_in_workspace(&file, links.clone()).unwrap();

    let workers = tree
        .root()
        .children()
        .iter()
        .filter(|child| matches!(child, ahornblatt_agent_tree::Child::Worker { .. }))
        .count();
    assert_eq!(workers, 2);
    let problems = ahornblatt_agent_tree::check_worker_specs(&tree, &links);
    assert!(problems.is_empty(), "{problems:#?}");
}
