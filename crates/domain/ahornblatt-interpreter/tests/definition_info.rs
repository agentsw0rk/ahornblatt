//! `agent_starting` names the definition of the spec (ADR-0143 D9, F13.21).

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use ahornblatt_agents::events::{AgentEvent, Feature};
use ahornblatt_interpreter::Interpreter;
use ahornblatt_llm::PromptExecutor;
use ahornblatt_spec::{AgentSpec, AgentSpecExt, DefinitionSpec};
use ahornblatt_test::MockLlmClient;
use futures_executor::block_on;
use serde_json::{Value, json};

#[derive(Default)]
struct Starting(Mutex<Vec<Value>>);

impl Feature for Starting {
    fn on_event(&self, event: &AgentEvent) {
        if matches!(event, AgentEvent::AgentStarting { .. }) {
            self.0
                .lock()
                .unwrap()
                .push(serde_json::to_value(event).unwrap());
        }
    }
}

fn echo() -> AgentSpec {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../examples/specs/echo.json");
    AgentSpec::from_json(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn starting_events(spec: &AgentSpec) -> Vec<Value> {
    let starting = Arc::new(Starting::default());
    let executor = PromptExecutor::builder()
        .client("ollama", Arc::new(MockLlmClient::new("Hello")))
        .build();
    let agent = Interpreter::new(Arc::new(executor))
        .with_feature(starting.clone())
        .load(spec)
        .unwrap();
    block_on(agent.run_json(json!("Hello"))).unwrap();
    starting.0.lock().unwrap().clone()
}

#[test]
fn agent_starting_names_the_definition_of_the_spec() {
    let mut spec = echo();
    spec.definition = Some(
        DefinitionSpec::parse(
            r#"{ "id": "developer", "version": "1.2.0", "role": "Developer.", "goal": "Ship." }"#,
        )
        .unwrap(),
    );
    let digest = spec.definition.as_ref().unwrap().sha256();

    let events = starting_events(&spec);

    assert_eq!(
        events[0]["definition"],
        json!({ "id": "developer", "version": "1.2.0", "sha256": digest })
    );
}

#[test]
fn agent_starting_of_a_spec_without_a_definition_has_none() {
    let events = starting_events(&echo());

    assert!(events[0].get("definition").is_none());
}
