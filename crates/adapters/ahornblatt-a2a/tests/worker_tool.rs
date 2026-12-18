//! A worker as a tool (ADR-0142 stage 5): every call carries the caller's spec inline.

use std::sync::Arc;

use ahornblatt_a2a::A2aClient;
use ahornblatt_tools::DynTool;
use serde_json::{Value, json};
use wiremock::matchers::{body_partial_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

async fn worker(expected_task: Value, answer: Value) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/.well-known/agent-card.json"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "name": "summarizer", "description": "Runs the spec it is sent",
            "supportedInterfaces": [
                { "url": format!("{}/a2a", server.uri()), "protocolBinding": "JSONRPC", "protocolVersion": "1.0" }
            ],
            "version": "1", "capabilities": {}, "defaultInputModes": ["application/json"],
            "defaultOutputModes": ["text/plain"], "skills": []
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/a2a"))
        .and(body_partial_json(json!({
            "method": "SendMessage",
            "params": { "message": { "role": "ROLE_USER", "parts": [ { "data": expected_task } ] } }
        })))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "jsonrpc": "2.0", "id": 1, "result": answer })),
        )
        .mount(&server)
        .await;
    server
}

fn completed(text: &str) -> Value {
    json!({ "task": { "id": "t", "contextId": "t",
        "status": { "state": "TASK_STATE_COMPLETED" },
        "artifacts": [ { "artifactId": "a", "parts": [ { "text": text } ] } ] } })
}

async fn tool(server: &MockServer, spec: Value, envelope: Option<&str>) -> Arc<dyn DynTool> {
    let client = Arc::new(A2aClient::connect(&server.uri(), &[]).await.unwrap());
    client.worker_tool(
        "digest",
        Some("Summarises a text"),
        spec,
        envelope.map(str::to_owned),
    )
}

#[tokio::test]
async fn a_call_sends_the_spec_and_the_request_as_the_task_in_a_data_part() {
    let spec = json!({ "spec_version": 1, "name": "digest", "model": { "provider": "ollama", "id": "m" } });
    let server = worker(
        json!({ "spec": spec, "input": "A long text" }),
        completed("Short."),
    )
    .await;
    let tool = tool(&server, spec, None).await;

    let answer = tool
        .call_json(json!({ "request": "A long text" }))
        .await
        .unwrap();

    assert_eq!(answer, "Short.");
    let descriptor = tool.descriptor();
    assert_eq!(descriptor.name, "digest");
    assert_eq!(descriptor.description, "Summarises a text");
}

#[tokio::test]
async fn the_pool_member_goes_along_as_envelope() {
    let spec = json!({ "spec_version": 1, "name": "digest" });
    let server = worker(
        json!({ "spec": spec, "input": "x", "envelope": "research" }),
        completed("ok"),
    )
    .await;

    let answer = tool(&server, spec, Some("research"))
        .await
        .call_json(json!({ "request": "x" }))
        .await
        .unwrap();

    assert_eq!(answer, "ok");
}

#[tokio::test]
async fn a_typed_input_is_sent_as_the_json_the_request_holds() {
    let spec = json!({ "spec_version": 1, "name": "digest", "input": "Job" });
    let server = worker(
        json!({ "spec": spec, "input": { "topic": "bees" } }),
        completed("done"),
    )
    .await;
    let tool = tool(&server, spec, None).await;

    let answer = tool
        .call_json(json!({ "request": "{\"topic\":\"bees\"}" }))
        .await
        .unwrap();
    assert_eq!(answer, "done");

    let error = tool
        .call_json(json!({ "request": "bees" }))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("must be JSON"), "{error}");
}

#[tokio::test]
async fn a_task_the_worker_refuses_is_an_error_with_its_message() {
    let spec = json!({ "spec_version": 1, "name": "digest" });
    let server = worker(
        json!({ "spec": spec, "input": "x" }),
        json!({ "task": { "id": "t", "contextId": "t",
            "status": { "state": "TASK_STATE_FAILED", "message": { "role": "ROLE_AGENT,",
                "parts": [ { "text": "admit: /model: not allowed" } ] } } } }),
    )
    .await;

    let error = tool(&server, spec, None)
        .await
        .call_json(json!({ "request": "x" }))
        .await
        .unwrap_err();

    assert!(error.to_string().contains("not allowed"), "{error}");
}
