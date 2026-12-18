//! A strategy of a spec with a definition and a work order as input (ADR-0143 D5, F13.18): the
//! work order reaches the model as its pinned task, and the first user message is its goal.

use ahornblatt_spec::AgentSpec;
use ahornblatt_spec::AgentSpecExt;
use serde_json::{Value, json};

fn spec(definition: bool, input: Value) -> AgentSpec {
    let mut document = json!({
        "spec_version": 1, "name": "agent",
        "model": { "provider": "ollama", "id": "m" },
        "types": { "WorkOrder": {
            "type": "object",
            "properties": {
                "goal": { "type": "string" },
                "acceptance_criteria": { "type": "array", "items": { "type": "string" } }
            },
            "required": ["goal", "acceptance_criteria"]
        } },
        "strategy": { "kind": "single_run" }
    });
    if definition {
        document["definition"] =
            json!({ "id": "dev", "version": "1", "role": "Developer.", "goal": "Ship." });
    }
    if !input.is_null() {
        document["input"] = input;
    }
    AgentSpec::from_json(&document.to_string()).unwrap()
}

#[test]
fn a_strategy_takes_the_goal_of_a_work_order_as_the_first_message() {
    let spec = spec(true, json!("WorkOrder"));

    let task = spec
        .graph
        .nodes
        .iter()
        .find(|node| node.id == "task")
        .unwrap();
    assert_eq!(task.kind, "get_field");
    assert_eq!(
        task.params,
        Some(json!({ "type": "WorkOrder", "field": "goal" }))
    );
    let from_start: Vec<_> = spec
        .graph
        .edges
        .iter()
        .filter(|edge| edge.from == "start")
        .map(|edge| edge.to.as_str())
        .collect();
    assert_eq!(from_start, ["task"]);
    assert!(
        spec.graph
            .edges
            .iter()
            .any(|edge| edge.from == "task" && edge.to == "call_llm")
    );
    spec.validate().unwrap();
}

#[test]
fn text_input_and_specs_without_a_definition_keep_the_strategy_graph() {
    for spec in [spec(true, Value::Null), spec(false, json!("WorkOrder"))] {
        assert!(spec.graph.nodes.iter().all(|node| node.id != "task"));
    }
}

fn with_result() -> AgentSpec {
    let mut document = json!({
        "spec_version": 1, "name": "agent",
        "model": { "provider": "ollama", "id": "m" },
        "definition": { "id": "dev", "version": "1", "role": "Developer.", "goal": "Ship.",
            "result": { "required_fields": ["status", "summary"], "allowed_statuses": ["completed", "blocked", "budget_exceeded"] } },
        "strategy": { "kind": "single_run" }
    });
    document["types"] = json!({});
    AgentSpec::from_json(&document.to_string()).unwrap()
}

#[test]
fn a_result_contract_makes_the_strategy_end_with_a_checked_agent_result() {
    let spec = with_result();

    assert_eq!(spec.output, "AgentResult");
    assert_eq!(
        spec.types["AgentResult"]["required"],
        json!(["status", "summary"])
    );
    let report = spec
        .graph
        .nodes
        .iter()
        .find(|node| node.id == "report")
        .unwrap();
    assert_eq!(report.kind, "report_result");
    let into_finish: Vec<_> = spec
        .graph
        .edges
        .iter()
        .filter(|edge| edge.to == "finish")
        .map(|edge| edge.from.as_str())
        .collect();
    assert_eq!(into_finish, ["report"]);
    spec.validate().unwrap();
    let again = AgentSpec::from_json(&spec.to_json()).unwrap();
    assert_eq!(
        (&again.graph, &again.types, &again.output),
        (&spec.graph, &spec.types, &spec.output)
    );
    again.validate().unwrap();
}
