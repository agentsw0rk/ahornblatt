//! `"tools": "*"` on an MCP server: the agent lists its tools again for every run
//! (ADR-0147 Q27, F09.22).

use std::path::Path;
use std::sync::{Arc, Mutex};

use ahornblatt_host::config::MapEnv;
use ahornblatt_host::provisioning::{ProvisionOptions, ProvisionedAgent};
use ahornblatt_mcp::PROTOCOL_VERSION;
use ahornblatt_spec::{AgentSpec, AgentSpecExt};
use serde_json::{Value, json};
use wiremock::matchers::{body_partial_json, method};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// An MCP server whose tool names can change between two calls of `tools/list`.
async fn server(names: Arc<Mutex<Vec<&'static str>>>) -> MockServer {
    let server = MockServer::start().await;
    mount_tools(&server, names).await;
    server
}

/// Mounts the MCP mocks on `server`.
async fn mount_tools(server: &MockServer, names: Arc<Mutex<Vec<&'static str>>>) {
    let init = json!({ "protocolVersion": PROTOCOL_VERSION, "capabilities": { "tools": {} },
        "serverInfo": { "name": "t", "version": "1" } });
    Mock::given(method("POST"))
        .and(body_partial_json(json!({ "method": "initialize" })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "jsonrpc": "2.0", "id": 1, "result": init })))
        .mount(server)
        .await;
    Mock::given(method("POST"))
        .and(body_partial_json(
            json!({ "method": "notifications/initialized" }),
        ))
        .respond_with(ResponseTemplate::new(202))
        .mount(server)
        .await;
    Mock::given(method("POST"))
        .and(body_partial_json(json!({ "method": "tools/list" })))
        .respond_with(move |request: &wiremock::Request| {
            let id = serde_json::from_slice::<Value>(&request.body).unwrap()["id"].clone();
            let tools: Vec<Value> = names
                .lock()
                .unwrap()
                .iter()
                .map(|name| json!({ "name": name, "description": "d", "inputSchema": { "type": "object" } }))
                .collect();
            ResponseTemplate::new(200).set_body_json(json!({
                "jsonrpc": "2.0", "id": id, "result": { "tools": tools } }))
        })
        .mount(server)
        .await;
}

async fn agent(url: &str, tools: Option<Value>) -> ProvisionedAgent {
    let mut entry = json!({ "url": format!("{url}/mcp") });
    if let Some(tools) = tools {
        entry["tools"] = tools;
    }
    let spec = AgentSpec::from_json(
        &json!({ "spec_version": 1, "name": "agent",
                 "model": { "provider": "ollama", "id": "m" },
                 "mcp_servers": { "studio": entry },
                 "strategy": { "kind": "single_run" } })
        .to_string(),
    )
    .unwrap();
    let options = ProvisionOptions::new(Arc::new(MapEnv::new([])))
        .with_executor(Arc::new(ahornblatt_llm::PromptExecutor::builder().build()));
    ProvisionedAgent::new(&spec, Path::new("."), options)
        .await
        .unwrap()
}

async fn names(agent: &ProvisionedAgent) -> Vec<String> {
    let mut names: Vec<String> = agent
        .run(None)
        .unwrap()
        .tools()
        .await
        .iter()
        .map(|tool| tool.name().to_owned())
        .collect();
    names.sort();
    names
}

#[tokio::test]
async fn a_tool_the_server_adds_between_two_runs_is_there_in_the_second() {
    let listed = Arc::new(Mutex::new(vec!["read"]));
    let server = server(Arc::clone(&listed)).await;
    let agent = agent(&server.uri(), Some(json!("*"))).await;

    let first = names(&agent).await;
    listed.lock().unwrap().push("write");
    let second = names(&agent).await;

    assert_eq!(
        (first, second),
        (
            vec!["read".to_owned()],
            vec!["read".to_owned(), "write".to_owned()]
        )
    );
}

#[tokio::test]
async fn a_server_without_tools_is_listed_like_a_star() {
    let listed = Arc::new(Mutex::new(vec!["read"]));
    let server = server(Arc::clone(&listed)).await;
    let agent = agent(&server.uri(), None).await;

    listed.lock().unwrap().push("write");

    assert_eq!(names(&agent).await, ["read", "write"]);
}

#[tokio::test]
async fn a_list_of_names_is_not_listed_again() {
    let listed = Arc::new(Mutex::new(vec!["read"]));
    let server = server(Arc::clone(&listed)).await;
    let agent = agent(&server.uri(), Some(json!(["read"]))).await;

    listed.lock().unwrap().push("write");

    let at_start: Vec<_> = agent
        .tools()
        .iter()
        .map(|tool| tool.name().to_owned())
        .collect();
    assert_eq!(at_start, ["read"]);
    assert!(names(&agent).await.is_empty());
}

#[tokio::test]
async fn the_url_of_a_server_can_come_from_a_variable() {
    let listed = Arc::new(Mutex::new(vec!["read"]));
    let server = server(Arc::clone(&listed)).await;
    let spec = AgentSpec::from_json(
        &json!({ "spec_version": 1, "name": "agent",
                 "model": { "provider": "ollama", "id": "m" },
                 "mcp_servers": { "studio": { "url": "${STUDIO_URL}/mcp" } },
                 "strategy": { "kind": "single_run" } })
        .to_string(),
    )
    .unwrap();
    let options = |env: MapEnv| {
        ProvisionOptions::new(Arc::new(env))
            .with_executor(Arc::new(ahornblatt_llm::PromptExecutor::builder().build()))
    };

    let agent = ProvisionedAgent::new(
        &spec,
        Path::new("."),
        options(MapEnv::new([("STUDIO_URL", server.uri().as_str())])),
    )
    .await
    .unwrap();
    let missing = ProvisionedAgent::new(&spec, Path::new("."), options(MapEnv::new([])))
        .await
        .err()
        .unwrap();

    assert_eq!(names(&agent).await, ["read"]);
    assert!(missing.contains("STUDIO_URL"), "{missing}");
}

#[tokio::test]
async fn a_server_that_does_not_answer_for_a_run_keeps_its_tools_of_the_start() {
    let listed = Arc::new(Mutex::new(vec!["read"]));
    let server = server(Arc::clone(&listed)).await;
    let agent = agent(&server.uri(), Some(json!("*"))).await;

    server.reset().await;

    assert_eq!(names(&agent).await, ["read"]);
}

fn down_spec(url: &str, tools: Value) -> AgentSpec {
    AgentSpec::from_json(
        &json!({ "spec_version": 1, "name": "agent",
                 "model": { "provider": "ollama", "id": "m" },
                 "mcp_servers": { "studio": { "url": format!("{url}/mcp"), "tools": tools } },
                 "strategy": { "kind": "single_run" } })
        .to_string(),
    )
    .unwrap()
}

async fn provision(spec: &AgentSpec) -> Result<ProvisionedAgent, String> {
    let options = ProvisionOptions::new(Arc::new(MapEnv::new([])))
        .with_executor(Arc::new(ahornblatt_llm::PromptExecutor::builder().build()));
    ProvisionedAgent::new(spec, Path::new("."), options).await
}

/// An address nothing listens on.
fn closed_address() -> std::net::SocketAddr {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap()
}

#[tokio::test]
async fn a_star_server_that_is_down_at_the_start_does_not_stop_the_agent() {
    let url = format!("http://{}", closed_address());
    let agent = provision(&down_spec(&url, json!("*")))
        .await
        .expect("the agent starts without the server");

    assert!(agent.tools().is_empty());
    assert!(names(&agent).await.is_empty());
}

#[tokio::test]
async fn a_server_with_named_tools_that_is_down_at_the_start_still_fails() {
    let url = format!("http://{}", closed_address());
    let error = provision(&down_spec(&url, json!(["read"])))
        .await
        .err()
        .expect("named tools are required");

    assert!(error.contains("MCP server 'studio'"), "{error}");
}

#[tokio::test]
async fn the_tools_of_a_server_that_came_up_after_the_start_are_there_without_a_restart() {
    let address = closed_address();
    let agent = provision(&down_spec(&format!("http://{address}"), json!("*")))
        .await
        .unwrap();
    assert!(names(&agent).await.is_empty());

    let listed = Arc::new(Mutex::new(vec!["read"]));
    let up = MockServer::builder()
        .listener(std::net::TcpListener::bind(address).unwrap())
        .start()
        .await;
    mount_tools(&up, Arc::clone(&listed)).await;

    assert_eq!(names(&agent).await, ["read"]);
    listed.lock().unwrap().push("write");
    assert_eq!(names(&agent).await, ["read", "write"]);
}
