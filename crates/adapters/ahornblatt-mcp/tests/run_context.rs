//! The run context (ADR-0147, F09.19) goes into `params._meta` of every `tools/call`, over
//! Streamable HTTP and over HTTP+SSE, and nothing is sent without one.

use std::time::Duration;

use ahornblatt_mcp::testing::SseTestServer;
use ahornblatt_mcp::{McpClient, PROTOCOL_VERSION};
use ahornblatt_tools::{RunContext, with_run_context};
use serde_json::{Value, json};
use wiremock::matchers::{body_partial_json, method};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn context() -> RunContext {
    let mut context = RunContext::new("run-1");
    context.context_id = Some("ctx-1".into());
    context.task_id = Some("task-1".into());
    context
        .metadata
        .insert("ahornblatt.io/turn".into(), json!("t1"));
    context
}

fn expected() -> Value {
    json!({
        "ahornblatt.io/run": "run-1",
        "ahornblatt.io/context": "ctx-1",
        "ahornblatt.io/task": "task-1",
        "ahornblatt.io/turn": "t1"
    })
}

fn rpc(id: u64, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

async fn http_server() -> MockServer {
    let server = MockServer::start().await;
    let init = json!({ "protocolVersion": PROTOCOL_VERSION, "capabilities": { "tools": {} },
        "serverInfo": { "name": "t", "version": "1" } });
    Mock::given(method("POST"))
        .and(body_partial_json(json!({ "method": "initialize" })))
        .respond_with(ResponseTemplate::new(200).set_body_json(rpc(1, init)))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(body_partial_json(
            json!({ "method": "notifications/initialized" }),
        ))
        .respond_with(ResponseTemplate::new(202))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(body_partial_json(json!({ "method": "tools/call" })))
        .respond_with(|request: &wiremock::Request| {
            let id = serde_json::from_slice::<Value>(&request.body).unwrap()["id"].clone();
            ResponseTemplate::new(200).set_body_json(json!({ "jsonrpc": "2.0", "id": id,
                "result": { "content": [ { "type": "text", "text": "ok" } ] } }))
        })
        .mount(&server)
        .await;
    server
}

/// `params._meta` of every `tools/call` the server received (`null` when absent).
async fn http_metas(server: &MockServer) -> Vec<Value> {
    server
        .received_requests()
        .await
        .unwrap()
        .into_iter()
        .filter_map(|request| serde_json::from_slice::<Value>(&request.body).ok())
        .filter(|body| body["method"] == "tools/call")
        .map(|body| body["params"]["_meta"].clone())
        .collect()
}

#[tokio::test]
async fn streamable_http_sends_the_run_context_in_meta() {
    let server = http_server().await;
    let client = McpClient::connect_http(&format!("{}/mcp", server.uri()), &[])
        .await
        .unwrap();
    with_run_context(Some(context()), client.call_tool("echo", json!({})))
        .await
        .unwrap();
    client.call_tool("echo", json!({})).await.unwrap();
    assert_eq!(http_metas(&server).await, [expected(), Value::Null]);
}

#[tokio::test]
async fn http_sse_sends_the_run_context_in_meta() {
    let server = SseTestServer::start().await;
    let client =
        McpClient::connect_sse_with_read_timeout(&server.url(), &[], Duration::from_secs(5))
            .await
            .unwrap();
    with_run_context(
        Some(context()),
        client.call_tool("echo", json!({"text": "hi"})),
    )
    .await
    .unwrap();
    client
        .call_tool("echo", json!({"text": "hi"}))
        .await
        .unwrap();
    let metas: Vec<Value> = server
        .posts()
        .iter()
        .filter(|post| post["method"] == "tools/call")
        .map(|post| post["params"]["_meta"].clone())
        .collect();
    assert_eq!(metas, [expected(), Value::Null]);
}
