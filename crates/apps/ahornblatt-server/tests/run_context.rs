//! The run context (ADR-0147, F09.19): a run started over A2A makes MCP tool calls that carry
//! its ids and the metadata of the message, and only these.

use std::sync::Arc;

use ahornblatt_agents::memory::MemoryChatHistoryStore;
use ahornblatt_interpreter::RunExtras;
use ahornblatt_mcp::{McpClient, PROTOCOL_VERSION};
use ahornblatt_server::ServedAgent;
use ahornblatt_server::a2a::AgentCardInfo;
use ahornblatt_spec::{AgentSpec, AgentSpecExt};
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use wiremock::matchers::{body_partial_json, method};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// An agent whose run makes one call to an MCP server.
struct Caller(McpClient);

impl ServedAgent for Caller {
    fn input_schema(&self) -> Option<Value> {
        None
    }

    fn run(
        &self,
        _input: Value,
        _extras: RunExtras,
        _user: Option<String>,
    ) -> BoxFuture<'_, Result<Value, String>> {
        Box::pin(async {
            self.0
                .call_tool("echo", json!({}))
                .await
                .map(Value::String)
                .map_err(|error| error.to_string())
        })
    }
}

async fn mcp_server() -> MockServer {
    let server = MockServer::start().await;
    let init = json!({ "protocolVersion": PROTOCOL_VERSION, "capabilities": { "tools": {} },
        "serverInfo": { "name": "t", "version": "1" } });
    for (name, response) in [
        (
            "initialize",
            ResponseTemplate::new(200)
                .set_body_json(json!({ "jsonrpc": "2.0", "id": 1, "result": init })),
        ),
        ("notifications/initialized", ResponseTemplate::new(202)),
    ] {
        Mock::given(method("POST"))
            .and(body_partial_json(json!({ "method": name })))
            .respond_with(response)
            .mount(&server)
            .await;
    }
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

async fn serve(agent: Arc<dyn ServedAgent>) -> String {
    let spec = AgentSpec::from_json(
        &json!({ "spec_version": 1, "name": "caller", "model": { "provider": "mock", "id": "m" },
                 "strategy": { "kind": "single_run" } })
        .to_string(),
    )
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let router = ahornblatt_server::a2a::router_for(
        agent,
        Arc::new(MemoryChatHistoryStore::default()),
        AgentCardInfo::from_spec(&spec, &base),
        Default::default(),
    );
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    base
}

/// `params._meta` of the `tools/call` the MCP server received.
async fn meta(server: &MockServer) -> Value {
    let calls: Vec<Value> = server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter_map(|request| serde_json::from_slice::<Value>(&request.body).ok())
        .filter(|body| body["method"] == "tools/call")
        .collect();
    assert_eq!(calls.len(), 1);
    calls[0]["params"]["_meta"].clone()
}

async fn send(base: &str, method_name: &str, message: Value) -> String {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method_name,
                       "params": { "message": message } });
    reqwest::Client::new()
        .post(format!("{base}/a2a"))
        .json(&body)
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap()
}

#[tokio::test]
async fn a2a_metadata_and_ids_reach_the_mcp_calls_of_the_run() {
    for streaming in [false, true] {
        let mcp = mcp_server().await;
        let client = McpClient::connect_http(&format!("{}/mcp", mcp.uri()), &[])
            .await
            .unwrap();
        let base = serve(Arc::new(Caller(client))).await;
        let message = json!({ "messageId": "m", "role": "ROLE_USER", "contextId": "c-1",
            "parts": [ { "text": "hi" } ],
            "metadata": { "ahornblatt.io/turn": "t1", "ahornblatt.io/run": "spoofed" } });

        let answer = send(
            &base,
            if streaming {
                "SendStreamingMessage"
            } else {
                "SendMessage"
            },
            message,
        )
        .await;

        assert!(answer.contains("TASK_STATE_COMPLETED"), "{answer}");
        let meta = meta(&mcp).await;
        assert_eq!(meta["ahornblatt.io/turn"], "t1");
        assert_eq!(meta["ahornblatt.io/context"], "c-1");
        assert!(
            meta["ahornblatt.io/task"]
                .as_str()
                .unwrap()
                .starts_with("task-")
        );
        assert!(
            meta["ahornblatt.io/run"]
                .as_str()
                .unwrap()
                .starts_with("run-")
        );
        assert_eq!(meta.as_object().unwrap().len(), 4, "nothing else: {meta}");
    }
}

#[tokio::test]
async fn a_run_without_metadata_carries_only_its_ids() {
    let mcp = mcp_server().await;
    let client = McpClient::connect_http(&format!("{}/mcp", mcp.uri()), &[])
        .await
        .unwrap();
    let base = serve(Arc::new(Caller(client))).await;

    send(
        &base,
        "SendMessage",
        json!({ "role": "ROLE_USER", "parts": [ { "text": "hi" } ] }),
    )
    .await;

    let meta = meta(&mcp).await;
    let mut keys: Vec<_> = meta.as_object().unwrap().keys().cloned().collect();
    keys.sort();
    assert_eq!(
        keys,
        [
            "ahornblatt.io/context",
            "ahornblatt.io/run",
            "ahornblatt.io/task"
        ]
    );
}

#[tokio::test]
async fn message_metadata_over_the_caps_is_cut() {
    let mcp = mcp_server().await;
    let client = McpClient::connect_http(&format!("{}/mcp", mcp.uri()), &[])
        .await
        .unwrap();
    let base = serve(Arc::new(Caller(client))).await;
    let mut metadata = serde_json::Map::new();
    for i in 0..40 {
        metadata.insert(format!("ahornblatt.io/k{i:02}"), json!(i));
    }
    send(
        &base,
        "SendMessage",
        json!({ "role": "ROLE_USER", "parts": [ { "text": "hi" } ], "metadata": metadata }),
    )
    .await;
    let meta = meta(&mcp).await;
    let own = meta
        .as_object()
        .unwrap()
        .keys()
        .filter(|key| key.starts_with("ahornblatt.io/k"))
        .count();
    assert_eq!(own, 32, "{meta}");
}

#[tokio::test]
async fn message_metadata_over_16_kib_is_cut() {
    let mcp = mcp_server().await;
    let client = McpClient::connect_http(&format!("{}/mcp", mcp.uri()), &[])
        .await
        .unwrap();
    let base = serve(Arc::new(Caller(client))).await;
    let big = "x".repeat(20 * 1024);
    send(
        &base,
        "SendMessage",
        json!({ "role": "ROLE_USER", "parts": [ { "text": "hi" } ],
            "metadata": { "ahornblatt.io/small": 1, "ahornblatt.io/big": big } }),
    )
    .await;
    let meta = meta(&mcp).await;
    assert_eq!(meta["ahornblatt.io/small"], 1);
    assert!(meta.get("ahornblatt.io/big").is_none());
}
