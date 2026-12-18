//! A2A: a tool of `approval.tools` makes the task wait in `INPUT_REQUIRED` with the pending call;
//! a message with the task's ID and a data part with the decision continues it (ADR-0149, F09.24).

use std::sync::{Arc, Mutex};

use ahornblatt_agents::checkpoints::{CheckpointStore, MemoryCheckpointStore};
use ahornblatt_agents::memory::MemoryChatHistoryStore;
use ahornblatt_interpreter::Interpreter;
use ahornblatt_llm::PromptExecutor;
use ahornblatt_prompt::ToolDescriptor;
use ahornblatt_server::ServiceOptions;
use ahornblatt_server::a2a::AgentCardInfo;
use ahornblatt_spec::{AgentSpec, AgentSpecExt};
use ahornblatt_test::MockLlmClient;
use ahornblatt_tools::{DynTool, ToolError};
use futures_util::future::BoxFuture;
use serde_json::{Value, json};

/// Writes text in uppercase and counts its calls.
struct Upper(Arc<Mutex<usize>>);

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

async fn serve(checkpoints: bool) -> (String, Arc<Mutex<usize>>) {
    let store =
        checkpoints.then(|| Arc::new(MemoryCheckpointStore::default()) as Arc<dyn CheckpointStore>);
    serve_with(store).await
}

async fn serve_with(store: Option<Arc<dyn CheckpointStore>>) -> (String, Arc<Mutex<usize>>) {
    let spec = AgentSpec::from_json(
        &json!({
            "spec_version": 1, "name": "shouter",
            "model": { "provider": "mock", "id": "m" },
            "mcp_servers": { "text": { "command": "text-server", "tools": ["upper"] } },
            "approval": { "tools": ["upper"] },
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
    let calls = Arc::new(Mutex::new(0));
    let executor = PromptExecutor::builder()
        .client("mock", Arc::new(mock))
        .build();
    let agent = Arc::new(
        Interpreter::new(Arc::new(executor))
            .with_tools(vec![Arc::new(Upper(calls.clone())) as Arc<dyn DynTool>])
            .load(&spec)
            .unwrap(),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let options = ServiceOptions {
        checkpoints: store,
        ..ServiceOptions::default()
    };
    let router = ahornblatt_server::a2a::router_with(
        agent,
        Arc::new(MemoryChatHistoryStore::default()),
        AgentCardInfo::from_spec(&spec, &base),
        options,
    );
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (base, calls)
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

fn ask() -> Value {
    json!({ "message": { "messageId": "m-1", "role": "ROLE_USER",
        "parts": [ { "text": "Say it loudly" } ] } })
}

fn decide(task_id: &str, decision: Value) -> Value {
    json!({ "message": { "messageId": "m-2", "role": "ROLE_USER", "taskId": task_id,
        "parts": [ { "data": { "approval": decision } } ] } })
}

#[tokio::test]
async fn a_listed_tool_makes_the_task_wait_with_the_pending_call() {
    let (base, calls) = serve(true).await;

    let first = call(&base, "SendMessage", ask()).await;
    let task = &first["result"]["task"];

    assert_eq!(
        task["status"]["state"], "TASK_STATE_INPUT_REQUIRED",
        "{first}"
    );
    let parts = task["status"]["message"]["parts"].as_array().unwrap();
    let pending = &parts
        .iter()
        .find_map(|part| part.get("data"))
        .expect("a data part")["approval"]["pending"][0];
    assert_eq!(pending["tool"], "upper");
    assert_eq!(pending["args"], json!({ "text": "hello" }));
    assert_eq!(*calls.lock().unwrap(), 0);
    let fetched = call(&base, "GetTask", json!({ "id": task["id"] })).await;
    assert_eq!(
        fetched["result"]["status"]["state"],
        "TASK_STATE_INPUT_REQUIRED"
    );
}

#[tokio::test]
async fn an_approval_in_a_data_part_continues_the_task() {
    let (base, calls) = serve(true).await;
    let first = call(&base, "SendMessage", ask()).await;
    let id = first["result"]["task"]["id"].as_str().unwrap().to_owned();

    let second = call(
        &base,
        "SendMessage",
        decide(&id, json!({ "approved": true })),
    )
    .await;
    let done = &second["result"]["task"];

    assert_eq!(done["status"]["state"], "TASK_STATE_COMPLETED", "{second}");
    assert_eq!(done["id"], id.as_str());
    assert_eq!(done["artifacts"][0]["parts"][0]["text"], "Done");
    assert_eq!(*calls.lock().unwrap(), 1);
    // The task waited once: a second decision finds nothing to continue.
    let third = call(
        &base,
        "SendMessage",
        decide(&id, json!({ "approved": true })),
    )
    .await;
    assert_eq!(third["error"]["code"], -32602, "{third}");
}

#[tokio::test]
async fn a_rejection_with_a_reason_goes_to_the_model() {
    let (base, calls) = serve(true).await;
    let first = call(&base, "SendMessage", ask()).await;
    let id = first["result"]["task"]["id"].as_str().unwrap().to_owned();

    let second = call(
        &base,
        "SendMessage",
        decide(&id, json!({ "approved": false, "reason": "not today" })),
    )
    .await;
    let done = &second["result"]["task"];

    assert_eq!(done["status"]["state"], "TASK_STATE_COMPLETED", "{second}");
    assert_eq!(done["artifacts"][0]["parts"][0]["text"], "Rejected");
    assert_eq!(*calls.lock().unwrap(), 0);
}

#[tokio::test]
async fn a_text_cannot_answer_an_approval_and_does_not_end_the_wait() {
    let (base, _) = serve(true).await;
    let first = call(&base, "SendMessage", ask()).await;
    let id = first["result"]["task"]["id"].as_str().unwrap().to_owned();

    let wrong = call(
        &base,
        "SendMessage",
        json!({ "message": { "messageId": "m-3", "role": "ROLE_USER", "taskId": id,
            "parts": [ { "text": "yes" } ] } }),
    )
    .await;
    let right = call(
        &base,
        "SendMessage",
        decide(&id, json!({ "approved": true })),
    )
    .await;

    assert_eq!(wrong["error"]["code"], -32602, "{wrong}");
    assert!(
        wrong["error"]["message"]
            .as_str()
            .unwrap()
            .contains("approval"),
        "{wrong}"
    );
    assert_eq!(
        right["result"]["task"]["status"]["state"],
        "TASK_STATE_COMPLETED"
    );
}

#[tokio::test]
async fn without_checkpoints_the_tool_is_rejected_as_before() {
    let (base, calls) = serve(false).await;

    let first = call(&base, "SendMessage", ask()).await;
    let task = &first["result"]["task"];

    assert_eq!(task["status"]["state"], "TASK_STATE_COMPLETED", "{first}");
    assert_eq!(task["artifacts"][0]["parts"][0]["text"], "Refused");
    assert_eq!(*calls.lock().unwrap(), 0);
}

#[tokio::test]
async fn a_pending_task_survives_a_restart_of_the_service() {
    let store = Arc::new(MemoryCheckpointStore::default()) as Arc<dyn CheckpointStore>;
    let (before, _) = serve_with(Some(store.clone())).await;
    let first = call(&before, "SendMessage", ask()).await;
    let id = first["result"]["task"]["id"].as_str().unwrap().to_owned();

    // A new service: its task registry is empty, the checkpoint store is the same.
    let (after, calls) = serve_with(Some(store)).await;
    let second = call(
        &after,
        "SendMessage",
        decide(&id, json!({ "approved": true })),
    )
    .await;

    assert_eq!(
        second["result"]["task"]["status"]["state"], "TASK_STATE_COMPLETED",
        "{second}"
    );
    assert_eq!(*calls.lock().unwrap(), 1);
    let unknown = call(
        &after,
        "SendMessage",
        decide("task-nope", json!({ "approved": true })),
    )
    .await;
    assert_eq!(unknown["error"]["code"], -32001, "{unknown}");
}
