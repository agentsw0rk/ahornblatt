//! A2A task states of an agent with a result contract (ADR-0143 D8, F13.22): `blocked` waits in
//! `INPUT_REQUIRED` and a message with the task's ID continues it; `budget_exceeded` is `FAILED`
//! with the result as artifact.

use std::path::PathBuf;
use std::sync::Arc;

use ahornblatt_agents::checkpoints::{CheckpointStore, MemoryCheckpointStore};
use ahornblatt_agents::memory::MemoryChatHistoryStore;
use ahornblatt_interpreter::Interpreter;
use ahornblatt_llm::PromptExecutor;
use ahornblatt_server::ServiceOptions;
use ahornblatt_server::a2a::AgentCardInfo;
use ahornblatt_spec::{AgentSpec, AgentSpecExt};
use ahornblatt_test::MockLlmClient;
use serde_json::{Value, json};

const COMPLETED: &str = r#"{ "status": "completed", "summary": "Done.", "criteria_met": [1] }"#;
const BLOCKED: &str =
    r#"{ "status": "blocked", "summary": "Stuck.", "escalation": "Needs a new dependency." }"#;

/// Reports `blocked` until the history holds the decision "Use serde.", then `completed`.
fn mock() -> MockLlmClient {
    MockLlmClient::new("working")
        .answer_when_contains("Decided to use serde.", COMPLETED)
        .answer_when_contains("Use serde.", "Decided to use serde.")
        .answer_when_contains("Report the result of your work now", BLOCKED)
}

async fn serve(spec_name: &str, mock: MockLlmClient, checkpoints: bool) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../examples/specs")
        .join(spec_name);
    let spec = AgentSpec::from_json(&std::fs::read_to_string(path).unwrap()).unwrap();
    let executor = PromptExecutor::builder()
        .client("ollama", Arc::new(mock))
        .build();
    let agent = Arc::new(Interpreter::new(Arc::new(executor)).load(&spec).unwrap());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let options = ServiceOptions {
        checkpoints: checkpoints
            .then(|| Arc::new(MemoryCheckpointStore::default()) as Arc<dyn CheckpointStore>),
        ..ServiceOptions::default()
    };
    let router = ahornblatt_server::a2a::router_with(
        agent,
        Arc::new(MemoryChatHistoryStore::default()),
        AgentCardInfo::from_spec(&spec, &base),
        options,
    );
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    base
}

async fn call(base: &str, method: &str, params: Value) -> Value {
    reqwest::Client::new()
        .post(format!("{base}/a2a"))
        .header("A2A-Version", "1.0")
        .json(&json!({ "jsonrpc": "2.0", "id": 7, "method": method, "params": params }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap()
}

fn work_order() -> Value {
    json!({ "message": { "messageId": "m-1", "role": "ROLE_USER", "parts": [
        { "data": { "goal": "Fix it.", "acceptance_criteria": ["It works."] } }
    ] } })
}

fn decision(task_id: &str, text: &str) -> Value {
    json!({ "message": { "messageId": "m-2", "role": "ROLE_USER", "taskId": task_id,
        "parts": [ { "text": text } ] } })
}

#[tokio::test]
async fn a_blocked_task_waits_for_input_and_a_message_with_its_id_continues_it() {
    let base = serve("definition_blocked.json", mock(), true).await;

    let first = call(&base, "SendMessage", work_order()).await;
    let task = &first["result"]["task"];
    let id = task["id"].as_str().unwrap().to_owned();

    assert_eq!(
        task["status"]["state"], "TASK_STATE_INPUT_REQUIRED",
        "{first}"
    );
    assert_eq!(
        task["artifacts"][0]["parts"][0]["data"]["status"],
        "blocked"
    );
    let fetched = call(&base, "GetTask", json!({ "id": id })).await;
    assert_eq!(
        fetched["result"]["status"]["state"],
        "TASK_STATE_INPUT_REQUIRED"
    );

    let second = call(&base, "SendMessage", decision(&id, "Use serde.")).await;
    let done = &second["result"]["task"];

    assert_eq!(done["id"], id.as_str(), "{second}");
    assert_eq!(done["contextId"], task["contextId"]);
    assert_eq!(done["status"]["state"], "TASK_STATE_COMPLETED");
    assert_eq!(
        done["artifacts"][0]["parts"][0]["data"]["status"],
        "completed"
    );
    // The task was waiting once: a second decision finds nothing to continue.
    let third = call(&base, "SendMessage", decision(&id, "Use serde.")).await;
    assert_eq!(third["error"]["code"], -32602, "{third}");
}

#[tokio::test]
async fn without_checkpoints_a_blocked_result_is_a_completed_task() {
    let base = serve("definition_blocked.json", mock(), false).await;

    let first = call(&base, "SendMessage", work_order()).await;
    let task = &first["result"]["task"];

    assert_eq!(task["status"]["state"], "TASK_STATE_COMPLETED", "{first}");
    assert_eq!(
        task["artifacts"][0]["parts"][0]["data"]["status"],
        "blocked"
    );
}

#[tokio::test]
async fn a_task_that_is_not_waiting_cannot_be_continued() {
    let base = serve(
        "definition_blocked.json",
        MockLlmClient::new(COMPLETED),
        true,
    )
    .await;
    let first = call(&base, "SendMessage", work_order()).await;
    let task = &first["result"]["task"];
    assert_eq!(task["status"]["state"], "TASK_STATE_COMPLETED", "{first}");

    let finished = call(
        &base,
        "SendMessage",
        decision(task["id"].as_str().unwrap(), "Use serde."),
    )
    .await;
    let unknown = call(&base, "SendMessage", decision("task-nope", "Use serde.")).await;

    assert_eq!(finished["error"]["code"], -32602, "{finished}");
    assert_eq!(unknown["error"]["code"], -32001, "{unknown}");
}

#[tokio::test]
async fn a_runtime_stop_is_a_failed_task_that_keeps_the_result_as_its_artifact() {
    let base = serve(
        "definition_budget_stop.json",
        MockLlmClient::new("I am working on it."),
        true,
    )
    .await;

    let first = call(&base, "SendMessage", work_order()).await;
    let task = &first["result"]["task"];

    assert_eq!(task["status"]["state"], "TASK_STATE_FAILED", "{first}");
    assert_eq!(
        task["artifacts"][0]["parts"][0]["data"]["status"],
        "budget_exceeded"
    );
}
