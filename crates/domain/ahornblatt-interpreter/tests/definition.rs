//! A spec with a `definition` gives the model the four sections (ADR-0143 D5, F13.18).

use std::sync::{Arc, Mutex};

use ahornblatt_interpreter::Interpreter;
use ahornblatt_llm::{LlmClient, LlmError, PromptExecutor};
use ahornblatt_prompt::{LlModel, Message, Prompt, ToolDescriptor};
use ahornblatt_spec::{AgentSpec, AgentSpecExt};
use futures_executor::block_on;
use futures_util::future::BoxFuture;
use serde_json::json;

#[derive(Default)]
struct Recorder(Mutex<Vec<Vec<Message>>>);

impl LlmClient for Recorder {
    fn execute<'a>(
        &'a self,
        prompt: &'a Prompt,
        _model: &'a LlModel,
        _tools: &'a [ToolDescriptor],
    ) -> BoxFuture<'a, Result<Message, LlmError>> {
        self.0.lock().unwrap().push(prompt.messages.clone());
        Box::pin(async { Ok(Message::assistant("done")) })
    }
}

fn spec(extra: serde_json::Value) -> AgentSpec {
    let mut spec = json!({
        "spec_version": 1, "name": "developer",
        "model": { "provider": "mock", "id": "m" },
        "definition": { "id": "developer", "version": "1.0.0", "role": "Developer.", "goal": "Ship." },
        "types": { "WorkOrder": {
            "type": "object",
            "properties": {
                "goal": { "type": "string" },
                "acceptance_criteria": { "type": "array", "items": { "type": "string" } }
            },
            "required": ["goal", "acceptance_criteria"]
        } },
        "input": "WorkOrder",
        "limits": { "max_steps": 20, "max_tool_calls": 5 },
        "graph": {
            "nodes": [
                { "id": "task", "kind": "get_field", "params": { "type": "WorkOrder", "field": "goal" } },
                { "id": "call_llm", "kind": "llm_request" }
            ],
            "edges": [
                { "from": "start", "to": "task" },
                { "from": "task", "to": "call_llm" },
                { "from": "call_llm", "to": "finish", "when": { "kind": "on_assistant_message" } }
            ]
        }
    });
    for (key, value) in extra.as_object().unwrap() {
        spec[key] = value.clone();
    }
    AgentSpec::from_json(&spec.to_string()).unwrap()
}

fn requests(spec: &AgentSpec) -> Vec<Vec<Message>> {
    let client = Arc::new(Recorder::default());
    let agent = Interpreter::new(Arc::new(
        PromptExecutor::builder()
            .client("mock", client.clone())
            .build(),
    ))
    .load(spec)
    .unwrap();
    block_on(agent.run_json(json!({ "goal": "Fix it.", "acceptance_criteria": ["It works."] })))
        .unwrap();
    client.0.lock().unwrap().clone()
}

fn text(message: &Message) -> &str {
    match message {
        Message::System { content } => content,
        other => panic!("not a system message: {other:?}"),
    }
}

#[test]
fn the_request_holds_the_rules_the_definition_the_task_and_the_status() {
    let sent = &requests(&spec(json!({})))[0];
    assert_eq!(sent.len(), 4, "{sent:?}");
    assert!(text(&sent[0]).starts_with("# Framework rules\n"));
    assert!(text(&sent[0]).contains("at most 20 steps, 5 tool calls"));
    assert!(text(&sent[0]).contains("# Agent definition\nDefinition: developer 1.0.0"));
    assert_eq!(
        text(&sent[1]),
        "# Current task\nGoal: Fix it.\nAcceptance criteria:\n1. It works."
    );
    assert!(matches!(&sent[2], Message::User { .. }));
    assert!(text(&sent[3]).starts_with("# Running status\nSteps: 2 of at most 20 used (18 left)."));
}

#[test]
fn the_system_prompt_of_the_spec_follows_the_definition_as_additional_instructions() {
    let sent = &requests(&spec(json!({ "system_prompt": "Be brief." }))).remove(0);
    assert!(text(&sent[0]).ends_with("\n\n# Additional instructions\nBe brief."));
}

#[test]
fn a_spec_without_a_definition_gets_neither_task_nor_status() {
    let mut plain = spec(json!({}));
    plain.definition = None;
    let sent = &requests(&plain)[0];
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(matches!(&sent[0], Message::User { .. }));
}
