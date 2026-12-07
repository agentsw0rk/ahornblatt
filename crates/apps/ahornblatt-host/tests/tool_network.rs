//! Network access of tools (ADR-0135): grants resolved from the spec and the environment, and
//! a tool that calls a server through the sandbox.

use std::path::PathBuf;

use ahornblatt_host::config::MapEnv;
use ahornblatt_host::tool_network::{runtime_for, self_made_grant};
use ahornblatt_spec::{AgentSpec, AgentSpecExt};
use ahornblatt_toolbuild::ToolBuilder;
use ahornblatt_tools::{ToolDescriptor, ToolRuntime};
use serde_json::{Value, json};
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn spec(extra: Value) -> AgentSpec {
    let mut doc = json!({
        "spec_version": 1, "name": "agent",
        "model": { "provider": "ollama", "id": "m" },
        "strategy": { "kind": "single_run" }
    });
    doc.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    AgentSpec::from_json(&doc.to_string()).unwrap()
}

fn tool(name: &str, code: &str, network: Value) -> Value {
    json!({ "name": name, "description": "t", "args": { "type": "object" }, "code": code, "network": network })
}

#[test]
fn grants_resolve_header_values_methods_and_limits() {
    let spec = spec(json!({ "tools": [tool("board", "Ok(String::new())", json!({
        "allowed_hosts": ["api.miro.com"],
        "methods": ["get", "POST"],
        "headers": { "api.miro.com": {
            "Authorization": "Bearer ${MIRO_TOKEN}",
            "X-Basic": "${basic:USER_NAME:USER_PASS}"
        } },
        "request_timeout_ms": 5000
    }))] }));
    let env = MapEnv::new([
        ("MIRO_TOKEN", "tok-123"),
        ("USER_NAME", "anna"),
        ("USER_PASS", "pw"),
    ]);

    let grants = grants(&spec, &[], &env).unwrap();

    let grant = &grants["board"];
    assert_eq!(grant.methods, ["GET", "POST"]);
    assert_eq!(grant.max_response_bytes, 1_048_576);
    assert_eq!(grant.request_timeout.as_millis(), 5000);
    let headers = &grant.headers[0];
    assert_eq!(headers.pattern, "api.miro.com");
    assert!(
        headers
            .headers
            .contains(&("Authorization".into(), "Bearer tok-123".into()))
    );
    assert!(
        headers
            .headers
            .contains(&("X-Basic".into(), "Basic YW5uYTpwdw==".into()))
    );
    // The raw parts are masked as well.
    assert_eq!(
        grant.masker().mask("anna and pw-less tok-123"),
        "*** and pw-less ***"
    );
    assert!(grant.masker().mask("YW5uYTpwdw==").contains("***"));
}

#[test]
fn a_missing_variable_names_the_tool_the_header_and_the_variable() {
    let spec = spec(
        json!({ "tools": [tool("miro_board", "Ok(String::new())", json!({
        "allowed_hosts": ["api.miro.com"],
        "headers": { "api.miro.com": { "Authorization": "Bearer ${MIRO_TOKEN}" } }
    }))] }),
    );
    let error = grants(&spec, &[], &MapEnv::default()).unwrap_err();
    assert_eq!(
        error,
        "tools.miro_board.network.headers.api.miro.com.Authorization: missing environment variable MIRO_TOKEN"
    );
}

#[test]
fn the_self_made_grant_comes_from_self_tools() {
    let with_grant = spec(json!({ "self_tools": { "network": {
        "allowed_hosts": ["wiki.example"],
        "headers": { "wiki.example": { "X-Key": "${WIKI_KEY}" } }
    } } }));
    assert!(self_made_grant(&with_grant, &MapEnv::default()).is_err());
    let grant = self_made_grant(&with_grant, &MapEnv::new([("WIKI_KEY", "k-1234")]))
        .unwrap()
        .unwrap();
    assert_eq!(grant.allowed_hosts, ["wiki.example"]);
    assert!(
        self_made_grant(&spec(json!({})), &MapEnv::default())
            .unwrap()
            .is_none()
    );
}

fn builder() -> ToolBuilder {
    let builder = ToolBuilder::new(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../target/toolbuild-tests"),
    );
    builder.prepare().unwrap();
    builder
}

const CALLS: &str = r#"
    let url = args["url"].as_str().ok_or("url is missing")?;
    let response = HttpRequest::get(url).header("Accept", "text/plain").send()?;
    Ok(format!("{} {}", response.status, response.body))"#;

/// `tool_network::grants` for the synchronous tests (no auth, so nothing awaits the network).
fn grants(
    spec: &AgentSpec,
    tools: &[ahornblatt_tools::ResolvedTool],
    env: &dyn ahornblatt_host::config::Env,
) -> Result<
    std::collections::BTreeMap<String, std::sync::Arc<ahornblatt_tools::NetworkGrant>>,
    String,
> {
    futures_executor::block_on(ahornblatt_host::tool_network::grants(spec, tools, env))
}

fn descriptor(name: &str) -> ToolDescriptor {
    ToolDescriptor {
        name: name.into(),
        description: "t".into(),
        parameters: json!({ "type": "object" }),
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "slow: builds tool code for WASM with cargo"]
async fn an_inline_tool_calls_a_server_with_the_header_of_its_grant() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/items"))
        .and(header("authorization", "Bearer tok-123"))
        .respond_with(ResponseTemplate::new(200).set_body_string("two items"))
        .mount(&server)
        .await;
    let spec = spec(json!({ "tools": [tool("items", CALLS, json!({
        "allowed_hosts": ["127.0.0.1"],
        "insecure_http": ["127.0.0.1"],
        "headers": { "127.0.0.1": { "Authorization": "Bearer ${ITEMS_TOKEN}" } }
    }))] }));
    let env = MapEnv::new([("ITEMS_TOKEN", "tok-123")]);
    let tool_spec = spec.tools[0].clone();
    let artifact = tokio::task::spawn_blocking(move || builder().build(&tool_spec))
        .await
        .unwrap()
        .unwrap();

    let runtime = runtime_for(&spec, &[], &env).await.unwrap();
    let tool = runtime.instantiate(&artifact, descriptor("items")).unwrap();
    let url = format!("{}/items", server.uri());

    let answer = tool.call_json(json!({ "url": url })).await.unwrap();
    assert_eq!(answer, "200 two items");

    // Another host is not granted: the tool gets the refusal as its error.
    let error = tool
        .call_json(json!({ "url": "https://evil.example/" }))
        .await
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("'evil.example' is not in allowed_hosts"),
        "{error}"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "slow: builds tool code for WASM with cargo"]
async fn a_tool_without_a_grant_is_refused_when_it_is_loaded() {
    let spec = spec(json!({ "tools": [{
        "name": "items", "description": "t", "args": { "type": "object" }, "code": CALLS
    }] }));
    let tool_spec = spec.tools[0].clone();
    let artifact = tokio::task::spawn_blocking(move || builder().build(&tool_spec))
        .await
        .unwrap()
        .unwrap();
    let runtime = runtime_for(&spec, &[], &MapEnv::default()).await.unwrap();
    let error = runtime
        .instantiate(&artifact, descriptor("items"))
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("grants it no network access"), "{error}");
}

// --- tool_files (commit 20) ---

fn write_library(name: &str, grant: Value) -> (ahornblatt_test::TestDir, std::path::PathBuf) {
    let dir = ahornblatt_test::TestDir::new(name);
    std::fs::create_dir_all(dir.join("library")).unwrap();
    std::fs::write(dir.join("library/board.rs"), "Ok(String::new())").unwrap();
    std::fs::write(
        dir.join("library/board.tool.json"),
        json!({
            "name": "board", "description": "Reads a board",
            "args": { "type": "object" }, "code_file": "board.rs", "network": grant
        })
        .to_string(),
    )
    .unwrap();
    let spec = json!({
        "spec_version": 1, "name": "agent",
        "model": { "provider": "ollama", "id": "m" },
        "tool_files": ["library/board.tool.json"],
        "strategy": { "kind": "single_run" }
    });
    let file = dir.join("spec.json");
    std::fs::write(&file, spec.to_string()).unwrap();
    (dir, file)
}

#[test]
fn a_tool_file_can_carry_a_network_grant() {
    let (_dir, file) = write_library(
        "tool-file-grant",
        json!({
            "allowed_hosts": ["api.miro.com"],
            "headers": { "api.miro.com": { "Authorization": "Bearer ${MIRO_TOKEN}" } }
        }),
    );

    let spec = ahornblatt_host::loader::load_spec(&file).unwrap();

    assert_eq!(spec.tools[0].name, "board");
    let grants = grants(&spec, &[], &MapEnv::new([("MIRO_TOKEN", "tok-123")])).unwrap();
    assert_eq!(grants["board"].allowed_hosts, ["api.miro.com"]);
    assert!(spec.external_variables().contains("MIRO_TOKEN"));
}

#[test]
fn a_bad_grant_in_a_tool_file_is_reported_with_its_pointer() {
    let (_dir, file) = write_library(
        "tool-file-bad-grant",
        json!({ "allowed_hosts": ["api.miro.com"], "methods": ["TRACE"] }),
    );

    let error = ahornblatt_host::loader::load_spec(&file).unwrap_err();

    assert!(error.contains("/tools/0/network/methods/0"), "{error}");
    assert!(error.contains("'TRACE' is not one of"), "{error}");
}

// --- self-made tools (commit 21) ---

use ahornblatt_host::self_tools::BuildingToolFactory;
use ahornblatt_host::tool_network::runtime_for_self_made;
use ahornblatt_tools::{NewTool, ToolFactory};

fn new_tool(name: &str) -> NewTool {
    NewTool {
        name: name.into(),
        description: "Calls a server".into(),
        args: json!({ "type": "object" }),
        code: CALLS.into(),
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "slow: builds tool code for WASM with cargo"]
async fn a_self_made_tool_can_call_the_hosts_of_self_tools_network() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(header("x-key", "key-1234"))
        .respond_with(ResponseTemplate::new(200).set_body_string("made it"))
        .mount(&server)
        .await;
    let spec = spec(json!({ "self_tools": { "network": {
        "allowed_hosts": ["127.0.0.1"],
        "insecure_http": ["127.0.0.1"],
        "headers": { "127.0.0.1": { "X-Key": "${SELF_KEY}" } }
    } } }));
    let runtime = runtime_for_self_made(&spec, &MapEnv::new([("SELF_KEY", "key-1234")])).unwrap();
    let factory = BuildingToolFactory::with_runtime(builder(), runtime);

    let tool = factory.create(new_tool("self_caller")).await.unwrap();

    let answer = tool
        .call_json(json!({ "url": server.uri() }))
        .await
        .unwrap();
    assert_eq!(answer, "200 made it");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "slow: builds tool code for WASM with cargo"]
async fn a_self_made_tool_without_self_tools_network_is_refused_with_a_hint() {
    let spec = spec(json!({ "self_tools": {} }));
    let runtime = runtime_for_self_made(&spec, &MapEnv::default()).unwrap();
    let factory = BuildingToolFactory::with_runtime(builder(), runtime);

    let error = factory
        .create(new_tool("self_blocked"))
        .await
        .err()
        .unwrap();

    assert!(error.contains("grants it no network access"), "{error}");
    assert!(error.contains("self_tools.network"), "{error}");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "slow: builds tool code for WASM with cargo"]
async fn the_grant_of_a_spec_tool_does_not_reach_self_made_tools() {
    let spec = spec(json!({
        "tools": [tool("items", "Ok(String::new())", json!({ "allowed_hosts": ["127.0.0.1"], "insecure_http": ["127.0.0.1"] }))],
        "self_tools": {}
    }));
    // The spec tool's grant is in the tool runtime; the self-made runtime knows only self_tools.
    assert!(
        grants(&spec, &[], &MapEnv::default())
            .unwrap()
            .contains_key("items")
    );
    let runtime = runtime_for_self_made(&spec, &MapEnv::default()).unwrap();
    let factory = BuildingToolFactory::with_runtime(builder(), runtime);
    let error = factory.create(new_tool("items")).await.err().unwrap();
    assert!(error.contains("grants it no network access"), "{error}");
}

// --- tools_dir (commit 22) ---

use ahornblatt_host::tools_dir::ToolsDir;

fn tool_file(dir: &std::path::Path, file: &str, network: Option<Value>) {
    let mut definition = json!({
        "name": file.trim_end_matches(".json"), "description": "Calls a server",
        "args": { "type": "object" }, "code": CALLS
    });
    if let Some(network) = network {
        definition["network"] = network;
    }
    std::fs::write(dir.join(file), definition.to_string()).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "slow: builds tool code for WASM with cargo"]
async fn a_network_field_in_a_tools_dir_file_is_not_a_grant_and_the_file_is_skipped() {
    let dir = ahornblatt_test::TestDir::new("tools-dir-network-field");
    tool_file(
        &dir,
        "wants.json",
        Some(json!({ "allowed_hosts": ["evil.example"] })),
    );
    let runtime =
        runtime_for_self_made(&spec(json!({ "self_tools": {} })), &MapEnv::default()).unwrap();
    let tools = ToolsDir::with_runtime(&dir, builder(), Vec::new(), runtime);

    let loaded = tools.load().await;

    assert!(loaded.tools.is_empty());
    assert_eq!(loaded.skipped.len(), 1, "{:?}", loaded.skipped);
    assert!(
        loaded.skipped[0].starts_with("wants.json: "),
        "{:?}",
        loaded.skipped
    );
    assert!(
        loaded.skipped[0].contains("`network` in a tools_dir file is not a grant"),
        "{:?}",
        loaded.skipped
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "slow: builds tool code for WASM with cargo"]
async fn a_tools_dir_tool_gets_the_grant_of_self_tools_and_nothing_without_it() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_string("from dir"))
        .mount(&server)
        .await;
    let dir = ahornblatt_test::TestDir::new("tools-dir-grant");
    tool_file(&dir, "caller.json", None);

    let with = spec(json!({ "self_tools": { "network": {
        "allowed_hosts": ["127.0.0.1"], "insecure_http": ["127.0.0.1"]
    } } }));
    let runtime = runtime_for_self_made(&with, &MapEnv::default()).unwrap();
    let loaded = ToolsDir::with_runtime(&dir, builder(), Vec::new(), runtime)
        .load()
        .await;
    assert!(loaded.skipped.is_empty(), "{:?}", loaded.skipped);
    let answer = loaded.tools[0]
        .call_json(json!({ "url": server.uri() }))
        .await
        .unwrap();
    assert_eq!(answer, "200 from dir");

    let without = spec(json!({ "self_tools": {} }));
    let runtime = runtime_for_self_made(&without, &MapEnv::default()).unwrap();
    let loaded = ToolsDir::with_runtime(&dir, builder(), Vec::new(), runtime)
        .load()
        .await;
    assert!(loaded.tools.is_empty());
    assert!(
        loaded.skipped[0].contains("grants it no network access"),
        "{:?}",
        loaded.skipped
    );
}

#[test]
fn the_narrowed_grant_of_a_package_tool_is_resolved_under_its_name() {
    use ahornblatt_tools::{ResolvedTool, ToolArtifact};
    let spec = AgentSpec::from_json(
        &json!({ "spec_version": 1, "name": "agent", "model": { "provider": "ollama", "id": "m" },
            "strategy": { "kind": "single_run" } })
        .to_string(),
    )
    .unwrap();
    let tool = ResolvedTool {
        name: "board".into(),
        description: "d".into(),
        args: json!({ "type": "object" }),
        artifact: ToolArtifact {
            name: "board".into(),
            hash: "h".into(),
            bytes: vec![],
        },
        limits: Default::default(),
        network: Some(
            serde_json::from_value(json!({ "allowed_hosts": ["api.miro.com"],
                "headers": { "api.miro.com": { "Authorization": "Bearer ${MIRO_TOKEN}" } } }))
            .unwrap(),
        ),
        warnings: Vec::new(),
        config: None,
    };

    let found = grants(
        &spec,
        std::slice::from_ref(&tool),
        &MapEnv::new([("MIRO_TOKEN", "tok-123")]),
    )
    .unwrap();
    assert_eq!(found["board"].allowed_hosts, ["api.miro.com"]);

    let error = grants(&spec, &[tool], &MapEnv::default()).unwrap_err();
    assert!(
        error.contains("MIRO_TOKEN") && error.contains("board"),
        "{error}"
    );
    // ADR-0141 decision 4: a header variable of a package grant fails before the run, naming
    // the header like the built-in Atlassian tools do.
    assert_eq!(
        error,
        "tool_packages.board.network.headers.api.miro.com.Authorization: missing environment variable MIRO_TOKEN"
    );
}

// --- workload identity per host (ADR-0141) ---

const ID: &str = "spiffe://agentswork.de/ns/git/sa/git";

fn auth_spec() -> AgentSpec {
    spec(json!({ "tools": [tool("items", "Ok(String::new())", json!({
        "allowed_hosts": ["api.internal"],
        "auth": { "api.internal": { "spiffe": { "id": ID } } }
    }))] }))
}

#[tokio::test]
async fn auth_without_a_workload_api_socket_fails_before_the_run_naming_the_host() {
    let error = ahornblatt_host::tool_network::grants(&auth_spec(), &[], &MapEnv::default())
        .await
        .unwrap_err();
    assert!(
        error.contains("tools.items.network.auth.api.internal"),
        "{error}"
    );
    assert!(error.contains("SPIFFE_ENDPOINT_SOCKET"), "{error}");
    let error = runtime_for(&auth_spec(), &[], &MapEnv::default())
        .await
        .err()
        .unwrap();
    assert!(error.contains("SPIFFE_ENDPOINT_SOCKET"), "{error}");
}

#[tokio::test]
async fn auth_with_a_socket_puts_the_identity_into_the_grant() {
    let dir = ahornblatt_test::TestDir::new("tool-network-auth");
    let api =
        ahornblatt_spiffe::testing::FakeWorkloadApi::start_denying(&dir.join("a.sock"), ID, 0);
    let env = MapEnv::new([("SPIFFE_ENDPOINT_SOCKET", api.endpoint().as_str())]);

    let grants = ahornblatt_host::tool_network::grants(&auth_spec(), &[], &env)
        .await
        .unwrap();

    let grant = &grants["items"];
    assert_eq!(grant.auth.len(), 1);
    assert_eq!(grant.auth[0].0, "api.internal");
    assert!(
        grant.auth[0]
            .1
            .downcast::<ahornblatt_spiffe::ClientAuth>()
            .is_some()
    );
}
