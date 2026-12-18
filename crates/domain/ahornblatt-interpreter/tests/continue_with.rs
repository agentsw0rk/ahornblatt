//! A run that ended `blocked` continues with a decision from its last checkpoint
//! (ADR-0143 D8, F13.22).

use std::sync::{Arc, Mutex};

use ahornblatt_agents::checkpoints::MemoryCheckpointStore;
use ahornblatt_interpreter::{InterpretedAgent, Interpreter};
use ahornblatt_llm::{LlmClient, LlmError, PromptExecutor};
use ahornblatt_prompt::{LlModel, Message, Prompt, ToolDescriptor};
use ahornblatt_spec::{AgentSpec, AgentSpecExt};
use futures_executor::block_on;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};

const BLOCKED: &str =
    r#"{ "status": "blocked", "summary": "Stuck.", "escalation": "Needs a new dependency." }"#;
const COMPLETED: &str =
    r#"{ "status": "completed", "summary": "Done.", "criteria_met": [1], "escalation": "" }"#;

/// Works on the task; reports `blocked` until the history holds the decision, then `completed`.
/// Keeps every prompt it was sent.
#[derive(Default)]
struct Worker {
    prompts: Mutex<Vec<String>>,
    always_complete: bool,
}

impl LlmClient for Worker {
    fn execute<'a>(
        &'a self,
        prompt: &'a Prompt,
        _model: &'a LlModel,
        _tools: &'a [ToolDescriptor],
    ) -> BoxFuture<'a, Result<Message, LlmError>> {
        let text = serde_json::to_string(&prompt.messages).unwrap();
        // The running status is appended to every request, so look at the last two messages.
        let tail =
            serde_json::to_string(&prompt.messages[prompt.messages.len().saturating_sub(2)..])
                .unwrap();
        let reporting = tail.contains("a JSON value of type AgentResult");
        let answer = match (
            reporting,
            self.always_complete || text.contains("Use serde."),
        ) {
            (false, _) => "working",
            (true, false) => BLOCKED,
            (true, true) => COMPLETED,
        };
        self.prompts.lock().unwrap().push(text);
        Box::pin(async move { Ok(Message::assistant(answer)) })
    }
}

fn agent(worker: Arc<Worker>) -> InterpretedAgent {
    let document = json!({
        "spec_version": 1, "name": "developer",
        "model": { "provider": "mock", "id": "m" },
        "definition": { "id": "developer", "version": "1.0.0", "role": "Developer.", "goal": "Ship.",
            "result": { "required_fields": ["status", "summary"] } },
        "types": { "WorkOrder": {
            "type": "object",
            "properties": {
                "goal": { "type": "string" },
                "acceptance_criteria": { "type": "array", "items": { "type": "string" } }
            },
            "required": ["goal", "acceptance_criteria"]
        } },
        "input": "WorkOrder",
        "limits": { "max_steps": 20 },
        "strategy": { "kind": "single_run" }
    });
    let spec = AgentSpec::from_json(&document.to_string()).unwrap();
    spec.validate().unwrap();
    Interpreter::new(Arc::new(
        PromptExecutor::builder().client("mock", worker).build(),
    ))
    .load(&spec)
    .unwrap()
}

fn order() -> Value {
    json!({ "goal": "Fix it.", "acceptance_criteria": ["It works."] })
}

#[test]
fn a_blocked_run_continues_with_the_decision_in_the_history_it_had() {
    let worker = Arc::new(Worker::default());
    let agent = agent(worker.clone());
    let store = Arc::new(MemoryCheckpointStore::default());

    let blocked = block_on(agent.run_checkpointed(order(), store.clone(), "r1")).unwrap();
    assert_eq!(blocked["status"], "blocked");
    let result = block_on(agent.continue_with(store.clone(), "r1", "Use serde.")).unwrap();

    assert_eq!(result["status"], "completed");
    let prompts = worker.prompts.lock().unwrap();
    let last = prompts.last().unwrap();
    assert!(last.contains("# Current task"), "the pinned task: {last}");
    assert!(
        last.contains("Needs a new dependency."),
        "the blocked report: {last}"
    );
    assert!(last.contains("Use serde."), "the decision: {last}");
    assert_eq!(last.matches("# Current task").count(), 1);
}

#[test]
fn a_run_that_did_not_end_blocked_cannot_be_continued() {
    let worker = Arc::new(Worker {
        always_complete: true,
        ..Worker::default()
    });
    let agent = agent(worker);
    let store = Arc::new(MemoryCheckpointStore::default());
    block_on(agent.run_checkpointed(order(), store.clone(), "r1")).unwrap();

    let error = block_on(agent.continue_with(store.clone(), "r1", "Use serde.")).unwrap_err();

    assert!(error.to_string().contains("did not end blocked"), "{error}");
}

#[test]
fn a_continued_run_that_blocks_again_can_be_continued_once_more() {
    let worker = Arc::new(Worker::default());
    let agent = agent(worker);
    let store = Arc::new(MemoryCheckpointStore::default());
    block_on(agent.run_checkpointed(order(), store.clone(), "r1")).unwrap();

    let again = block_on(agent.continue_with(store.clone(), "r1", "Not sure.")).unwrap();
    assert_eq!(again["status"], "blocked");
    let done = block_on(agent.continue_with(store.clone(), "r1", "Use serde.")).unwrap();

    assert_eq!(done["status"], "completed");
}
