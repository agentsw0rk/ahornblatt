//! Tools of `approval.tools` pause a checkpointed run and a decision continues it (ADR-0149).

use std::sync::Arc;

use ahornblatt_agents::approval::{ApprovalAnswer, pending_approvals};
use ahornblatt_agents::checkpoints::{CheckpointStore, MemoryCheckpointStore};
use ahornblatt_interpreter::{InterpretedAgent, Interpreter, InterpreterError, RunExtras};
use ahornblatt_llm::PromptExecutor;
use ahornblatt_prompt::ToolDescriptor;
use ahornblatt_spec::{AgentSpec, AgentSpecExt};
use ahornblatt_test::MockLlmClient;
use ahornblatt_tools::{DynTool, ToolError};
use futures_executor::block_on;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};

/// Writes text in uppercase and counts its calls.
struct Upper(Arc<std::sync::Mutex<usize>>);

impl DynTool for Upper {
    fn name(&self) -> &str {
        "upper"
    }

    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "upper".into(),
            description: "Writes text in uppercase".into(),
            parameters: json!({ "type": "object" }),
        }
    }

    fn call_json(&self, args: Value) -> BoxFuture<'_, Result<String, ToolError>> {
        *self.0.lock().unwrap() += 1;
        let text = args["text"].as_str().unwrap_or_default().to_uppercase();
        Box::pin(async move { Ok(text) })
    }
}

fn agent(calls: Arc<std::sync::Mutex<usize>>) -> InterpretedAgent {
    let spec = AgentSpec::from_json(
        &json!({
            "spec_version": 1, "name": "shouter",
            "model": { "provider": "mock", "id": "m" },
            "mcp_servers": { "text": { "command": "text-server", "tools": ["upper"] } },
            "approval": { "tools": ["up*"] },
            "graph": {
                "nodes": [ { "id": "call_llm", "kind": "llm_request" },
                           { "id": "execute_tool", "kind": "execute_tool" },
                           { "id": "send_result", "kind": "llm_send_tool_result" } ],
                "edges": [ { "from": "start", "to": "call_llm" },
                           { "from": "call_llm", "to": "execute_tool", "when": { "kind": "on_tool_call" } },
                           { "from": "call_llm", "to": "finish", "when": { "kind": "on_assistant_message" } },
                           { "from": "execute_tool", "to": "send_result" },
                           { "from": "send_result", "to": "finish", "when": { "kind": "on_assistant_message" } } ]
            }
        })
        .to_string(),
    )
    .unwrap();
    let mock = MockLlmClient::new("?")
        .call_tool_when_contains("loudly", "upper", json!({ "text": "hello" }))
        .answer_when_contains("HELLO", "Done")
        .answer_when_contains("rejected", "Rejected")
        .answer_when_contains("nobody can give", "Refused");
    Interpreter::new(Arc::new(
        PromptExecutor::builder()
            .client("mock", Arc::new(mock))
            .build(),
    ))
    .with_tools(vec![Arc::new(Upper(calls)) as Arc<dyn DynTool>])
    .load(&spec)
    .unwrap()
}

fn paused() -> (
    InterpretedAgent,
    Arc<MemoryCheckpointStore>,
    Arc<std::sync::Mutex<usize>>,
) {
    let calls = Arc::default();
    let agent = agent(Arc::clone(&calls));
    let store = Arc::new(MemoryCheckpointStore::default());
    let error = block_on(agent.run_checkpointed_with(
        json!("Say it loudly"),
        store.clone(),
        "r1",
        RunExtras::default(),
    ))
    .unwrap_err();
    let InterpreterError::ApprovalPending(pending) = error else {
        panic!("expected a pause, got {error}");
    };
    assert_eq!(pending.calls.len(), 1);
    assert_eq!(pending.calls[0].tool, "upper");
    (agent, store, calls)
}

#[test]
fn a_checkpointed_run_pauses_at_a_listed_tool_and_runs_nothing() {
    let (_, store, calls) = paused();

    let state = block_on(store.load("r1")).unwrap().unwrap();
    let pending = pending_approvals(&state.context.storage);
    assert_eq!(pending[0].args, json!({ "text": "hello" }));
    assert_eq!(*calls.lock().unwrap(), 0);
}

#[test]
fn an_approval_runs_the_tool_and_the_run_goes_on() {
    let (agent, store, calls) = paused();
    let answer = ApprovalAnswer {
        approved: true,
        reason: None,
        call_id: None,
    };

    let output = block_on(agent.approve_with(store, "r1", answer, RunExtras::default())).unwrap();

    assert_eq!(output, json!("Done"));
    assert_eq!(*calls.lock().unwrap(), 1);
}

#[test]
fn a_rejection_tells_the_model_and_the_tool_does_not_run() {
    let (agent, store, calls) = paused();
    let answer = ApprovalAnswer {
        approved: false,
        reason: Some("not today".into()),
        call_id: None,
    };

    let output = block_on(agent.approve_with(store, "r1", answer, RunExtras::default())).unwrap();

    assert_eq!(output, json!("Rejected"));
    assert_eq!(*calls.lock().unwrap(), 0);
}

#[test]
fn a_plain_run_without_checkpoints_still_rejects_the_tool() {
    let agent = agent(Arc::default());

    let output = block_on(agent.run("Say it loudly")).unwrap();

    assert_eq!(output, "Refused");
}

#[test]
fn the_pattern_rule_is_the_one_of_the_spec() {
    for (pattern, name) in [
        ("up*", "upper"),
        ("*_delete_*", "jira_delete_issue"),
        ("a*b*c", "axxbyyc"),
        ("a*b*c", "acb"),
        ("exact", "exact2"),
        ("*", ""),
    ] {
        assert_eq!(
            ahornblatt_agents::approval::approval_matches(pattern, name),
            ahornblatt_spec::approval_matches(pattern, name),
            "{pattern} {name}"
        );
    }
}
