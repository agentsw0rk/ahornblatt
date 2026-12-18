//! A stopped run drops the future that waits for a tool call; the wait ends at once, however
//! long the read timeout is (ADR-0147, F09.20).

use std::time::{Duration, Instant};

use ahornblatt_mcp::{McpClient, PROTOCOL_VERSION};
use serde_json::{Value, json};
use wiremock::matchers::{body_partial_json, method};
use wiremock::{Mock, MockServer, ResponseTemplate};

#[tokio::test]
async fn dropping_a_waiting_call_ends_the_wait_at_once() {
    let server = MockServer::start().await;
    let init = json!({ "protocolVersion": PROTOCOL_VERSION, "capabilities": { "tools": {} },
        "serverInfo": { "name": "t", "version": "1" } });
    Mock::given(method("POST"))
        .and(body_partial_json(json!({ "method": "initialize" })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "jsonrpc": "2.0", "id": 1, "result": init })))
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
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(Value::Null)
                .set_delay(Duration::from_secs(60)),
        )
        .mount(&server)
        .await;
    let client = McpClient::connect_http_with_read_timeout(
        &format!("{}/mcp", server.uri()),
        &[],
        Duration::from_secs(3600),
    )
    .await
    .unwrap();

    let started = Instant::now();
    let waiting = tokio::time::timeout(
        Duration::from_millis(200),
        client.call_tool("slow", json!({})),
    )
    .await;

    assert!(waiting.is_err(), "the call should still have been waiting");
    assert!(started.elapsed() < Duration::from_secs(5));
}
