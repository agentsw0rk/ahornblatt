//! A tool package with network access, end to end (ADR-0135 stage 2): built from source with the
//! real tool build, pushed to the in-memory registry, locked, loaded with a grant of the spec and
//! calling a local server; without the grant it is refused when it is resolved.

use std::path::PathBuf;

use ahornblatt_host::config::{MapEnv, RegistryConfig};
use ahornblatt_host::packages::{pack_folder, push_package_with, resolve_tools_with};
use ahornblatt_host::tool_network::runtime_for;
use ahornblatt_spec::{AgentSpec, AgentSpecExt};
use ahornblatt_test::TestDir;
use ahornblatt_toolbuild::ToolBuilder;
use ahornblatt_toolpkg::testing::TestRegistry;
use ahornblatt_tools::{ToolDescriptor, ToolRuntime};
use serde_json::{Value, json};
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const CODE: &str = r#"
    let url = args["url"].as_str().ok_or("url is missing")?;
    let response = HttpRequest::get(url).header("Accept", "text/plain").send()?;
    Ok(format!("{} {}", response.status, response.body))"#;

fn builder() -> ToolBuilder {
    let builder = ToolBuilder::new(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../target/toolbuild-tests"),
    );
    builder.prepare().unwrap();
    builder
}

/// The package folder: one tool that declares the network access it needs.
fn package_folder(dir: &TestDir) -> PathBuf {
    let folder = dir.join("items-pkg");
    std::fs::create_dir_all(folder.join("src")).unwrap();
    std::fs::write(folder.join("src/items.rs"), CODE).unwrap();
    std::fs::write(
        folder.join("ahornblatt-tools.json"),
        json!({
            "name": "items-pkg", "version": "1.0.0",
            "tools": [{
                "name": "items", "description": "Reads items from a server",
                "args": { "type": "object", "properties": { "url": { "type": "string" } } },
                "network": {
                    "hosts": ["127.0.0.1"], "credentials": ["ITEMS_TOKEN"],
                    "insecure_http": ["127.0.0.1"],
                    "headers": { "127.0.0.1": { "Authorization": "Bearer ${ITEMS_TOKEN}" } }
                }
            }]
        })
        .to_string(),
    )
    .unwrap();
    folder
}

fn spec(reference: &str, network: Value) -> AgentSpec {
    let mut entry = json!({ "oci": reference });
    if !network.is_null() {
        entry["network"] = network;
    }
    AgentSpec::from_json(
        &json!({
            "spec_version": 1, "name": "agent",
            "model": { "provider": "ollama", "id": "m" },
            "strategy": { "kind": "single_run" },
            "tool_packages": [entry]
        })
        .to_string(),
    )
    .unwrap()
}

fn grant() -> Value {
    json!({ "items": {
        "allowed_hosts": ["127.0.0.1", "evil.example"],
        "insecure_http": ["127.0.0.1"],
        "headers": { "127.0.0.1": { "Authorization": "Bearer ${ITEMS_TOKEN}" } }
    } })
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "slow: builds tool code for WASM with cargo"]
async fn a_package_tool_with_network_is_locked_loaded_with_a_grant_and_calls_a_server() {
    let dir = TestDir::new("package-network");
    let registry = TestRegistry::start().await;
    let config = RegistryConfig::from_env(&MapEnv::default());
    let folder = package_folder(&dir);
    let packed = tokio::task::spawn_blocking(move || pack_folder(&folder, &builder()))
        .await
        .unwrap()
        .unwrap();
    let reference = format!("{}/test/items:1.0", registry.host());
    push_package_with(&reference, &packed, &config)
        .await
        .unwrap();

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/items"))
        .and(header("authorization", "Bearer tok-123"))
        .respond_with(ResponseTemplate::new(200).set_body_string("two items"))
        .mount(&server)
        .await;
    let granted = spec(&reference, grant());
    let file = dir.join("spec.json");
    let tools = resolve_tools_with(
        &file,
        &granted,
        &dir.join("cache"),
        false,
        &config,
        &ToolBuilder::new(dir.join("cache")),
    )
    .await
    .unwrap();

    // The grant was narrowed to the declaration, and the lockfile records the declaration.
    assert_eq!(
        tools[0].network.as_ref().unwrap().allowed_hosts,
        ["127.0.0.1"]
    );
    assert!(tools[0].warnings.iter().any(|w| w.contains("evil.example")));
    let lock = std::fs::read_to_string(dir.join("ahornblatt.lock")).unwrap();
    assert!(
        lock.contains("\"network\"") && lock.contains("ITEMS_TOKEN"),
        "{lock}"
    );

    let env = MapEnv::new([("ITEMS_TOKEN", "tok-123")]);
    let runtime = runtime_for(&granted, &tools, &env).await.unwrap();
    let tool = runtime
        .instantiate_limited(
            &tools[0].artifact,
            ToolDescriptor {
                name: "items".into(),
                description: "t".into(),
                parameters: json!({ "type": "object" }),
            },
            &tools[0].limits,
        )
        .unwrap();
    let answer = tool
        .call_json(json!({ "url": format!("{}/items", server.uri()) }))
        .await
        .unwrap();
    assert_eq!(answer, "200 two items");

    // The narrowed-away host is not reachable.
    let error = tool
        .call_json(json!({ "url": "https://evil.example/" }))
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("is not in allowed_hosts"), "{error}");

    // The same package without a grant is refused, naming what it wants.
    let refused = resolve_tools_with(
        &file,
        &spec(&reference, Value::Null),
        &dir.join("cache"),
        false,
        &config,
        &ToolBuilder::new(dir.join("cache")),
    )
    .await
    .unwrap_err();
    assert!(
        refused.contains("grants none") && refused.contains("127.0.0.1"),
        "{refused}"
    );
}

// --- workload identity of a package tool's host (ADR-0141) ---

const SERVER_ID: &str = "spiffe://agentswork.de/ns/git/sa/git";
const CLIENT_ID: &str = "spiffe://agentswork.de/ns/reviewer/sa/reviewer";

/// A tool that sends its own `Authorization` header, which the host has to replace.
const AUTH_CODE: &str = r#"
    let url = args["url"].as_str().ok_or("url is missing")?;
    let response = HttpRequest::get(url).header("Authorization", "Bearer from-the-module").send()?;
    Ok(format!("{} {}", response.status, response.body))"#;

/// An https server whose certificate is the SVID of `SERVER_ID`; it records every request.
async fn svid_server(
    ca: &ahornblatt_spiffe::testing::TestCa,
) -> (u16, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    use ahornblatt_spiffe::TlsIdentity;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let identity = ahornblatt_spiffe::testing::FakeIdentity::with_ca(ca, SERVER_ID);
    let config = identity.server_tls(&["agentswork.de".to_owned()]).unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let record = Arc::clone(&seen);
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let (acceptor, record) = (acceptor.clone(), Arc::clone(&record));
            tokio::spawn(async move {
                let Ok(mut tls) = acceptor.accept(stream).await else {
                    return;
                };
                let mut buffer = vec![0; 8192];
                let Ok(read) = tls.read(&mut buffer).await else {
                    return;
                };
                record
                    .lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&buffer[..read]).into_owned());
                let _ = tls
                    .write_all(
                        b"HTTP/1.1 200 OK\r\ncontent-length: 5\r\nconnection: close\r\n\r\nhello",
                    )
                    .await;
                let _ = tls.shutdown().await;
            });
        }
    });
    (port, seen)
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "slow: builds tool code for WASM with cargo"]
async fn a_package_tool_reaches_a_grant_host_with_the_agents_svid_instead_of_its_own_authorization()
{
    let dir = TestDir::new("package-network-auth");
    let registry = TestRegistry::start().await;
    let config = RegistryConfig::from_env(&MapEnv::default());
    let folder = dir.join("items-pkg");
    std::fs::create_dir_all(folder.join("src")).unwrap();
    std::fs::write(folder.join("src/items.rs"), AUTH_CODE).unwrap();
    std::fs::write(
        folder.join("ahornblatt-tools.json"),
        json!({
            "name": "items-pkg", "version": "1.0.0",
            "tools": [{
                "name": "items", "description": "Reads items from a server",
                "args": { "type": "object", "properties": { "url": { "type": "string" } } },
                "network": { "hosts": ["127.0.0.1"] }
            }]
        })
        .to_string(),
    )
    .unwrap();
    let packed = tokio::task::spawn_blocking(move || pack_folder(&folder, &builder()))
        .await
        .unwrap()
        .unwrap();
    let reference = format!("{}/test/items:1.0", registry.host());
    push_package_with(&reference, &packed, &config)
        .await
        .unwrap();

    let ca = ahornblatt_spiffe::testing::TestCa::new("agentswork.de");
    let (port, seen) = svid_server(&ca).await;
    let api = ahornblatt_spiffe::testing::FakeWorkloadApi::start_with_ca(
        &dir.join("workload.sock"),
        CLIENT_ID,
        0,
        &ca,
    );
    let granted = spec(
        &reference,
        json!({ "items": {
            "allowed_hosts": ["127.0.0.1"],
            "auth": { "127.0.0.1": { "spiffe": { "mode": "jwt", "audience": "git", "id": SERVER_ID } } }
        } }),
    );
    let tools = resolve_tools_with(
        &dir.join("spec.json"),
        &granted,
        &dir.join("cache"),
        false,
        &config,
        &ToolBuilder::new(dir.join("cache")),
    )
    .await
    .unwrap();
    let env = MapEnv::new([("SPIFFE_ENDPOINT_SOCKET", api.endpoint().as_str())]);
    let runtime = runtime_for(&granted, &tools, &env).await.unwrap();
    let tool = runtime
        .instantiate_limited(
            &tools[0].artifact,
            ToolDescriptor {
                name: "items".into(),
                description: "t".into(),
                parameters: json!({ "type": "object" }),
            },
            &tools[0].limits,
        )
        .unwrap();

    let answer = tool
        .call_json(json!({ "url": format!("https://127.0.0.1:{port}/items") }))
        .await
        .unwrap();

    assert_eq!(answer, "200 hello");
    let request = seen.lock().unwrap()[0].clone();
    assert!(!request.contains("from-the-module"), "{request}");
    let token = request
        .lines()
        .find(|line| line.to_lowercase().starts_with("authorization:"))
        .and_then(|line| line.split_once("Bearer "))
        .map(|(_, token)| token.trim().to_owned())
        .unwrap_or_else(|| panic!("no bearer token in {request}"));
    assert_eq!(
        ahornblatt_spiffe::testing::validate_test_token(&token, "git")
            .unwrap()
            .to_string(),
        CLIENT_ID
    );
}
