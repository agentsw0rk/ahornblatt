//! The tool policy of the host: `ahornblatt.toml` next to the spec and `AHORNBLATT_TOOL_POLICY`
//! (ADR-0107 stage 4).

use std::path::{Path, PathBuf};

use ahornblatt_host::config::{MapEnv, RegistryConfig};
use ahornblatt_host::packages::{POLICY_FILE, load_policy, resolve_tools_with};
use ahornblatt_spec::{AgentSpec, AgentSpecExt};
use ahornblatt_toolbuild::ToolBuilder;
use ahornblatt_toolpkg::testing::{PONG_MODULE, TestPackage, TestRegistry};
use serde_json::json;

fn temp(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("tool-policy-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn config(policy: Option<&Path>) -> RegistryConfig {
    match policy {
        Some(path) => RegistryConfig::from_env(&MapEnv::new([(
            "AHORNBLATT_TOOL_POLICY",
            path.to_str().unwrap(),
        )])),
        None => RegistryConfig::from_env(&MapEnv::default()),
    }
}

fn spec(reference: &str) -> AgentSpec {
    AgentSpec::from_json(
        &json!({
            "spec_version": 1, "name": "agent",
            "model": { "provider": "ollama", "id": "m" },
            "strategy": { "kind": "single_run" },
            "tool_packages": [{ "oci": reference }]
        })
        .to_string(),
    )
    .unwrap()
}

async fn resolve(root: &Path, reference: &str, config: &RegistryConfig) -> Result<usize, String> {
    resolve_tools_with(
        &root.join("spec.json"),
        &spec(reference),
        &root.join("cache"),
        false,
        config,
        &ToolBuilder::new(root.join("cache")),
    )
    .await
    .map(|tools| tools.len())
}

fn write_policy(path: &Path, registries: &str) {
    std::fs::write(
        path,
        format!("[tool_packages]\nallowed_registries = [{registries}]\n"),
    )
    .unwrap();
}

#[test]
fn without_any_policy_file_there_is_no_policy() {
    let root = temp("none");
    assert!(
        load_policy(Some(&root.join("spec.json")), &config(None))
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn ahornblatt_toml_next_to_the_spec_applies() {
    let root = temp("toml");
    let registry = TestRegistry::start().await;
    registry.push(
        "team/add",
        "1.0",
        &TestPackage::new("p", "1").tool(
            "add",
            "Adds",
            json!({ "type": "object" }),
            PONG_MODULE.as_bytes(),
        ),
    );
    let reference = format!("{}/team/add:1.0", registry.host());
    write_policy(&root.join(POLICY_FILE), "\"ghcr.io/acme\"");
    let error = resolve(&root, &reference, &config(None)).await.unwrap_err();
    assert!(error.contains("allowed_registries"), "{error}");
    write_policy(&root.join(POLICY_FILE), &format!("\"{}\"", registry.host()));
    assert_eq!(resolve(&root, &reference, &config(None)).await, Ok(1));
}

#[tokio::test]
async fn the_environment_policy_wins_over_ahornblatt_toml() {
    let root = temp("env");
    let registry = TestRegistry::start().await;
    registry.push(
        "team/add",
        "1.0",
        &TestPackage::new("p", "1").tool(
            "add",
            "Adds",
            json!({ "type": "object" }),
            PONG_MODULE.as_bytes(),
        ),
    );
    let reference = format!("{}/team/add:1.0", registry.host());
    // The file next to the spec allows the registry, the environment policy does not ...
    write_policy(&root.join(POLICY_FILE), &format!("\"{}\"", registry.host()));
    let strict = root.join("strict.toml");
    write_policy(&strict, "\"ghcr.io/acme\"");
    assert!(
        resolve(&root, &reference, &config(Some(&strict)))
            .await
            .is_err()
    );
    // ... and the other way round.
    write_policy(&root.join(POLICY_FILE), "\"ghcr.io/acme\"");
    let open = root.join("open.toml");
    write_policy(&open, &format!("\"{}\"", registry.host()));
    assert_eq!(
        resolve(&root, &reference, &config(Some(&open))).await,
        Ok(1)
    );
}

#[tokio::test]
async fn a_named_policy_file_that_is_missing_is_an_error() {
    let root = temp("missing");
    let error = resolve(
        &root,
        "localhost:1/a/b:1",
        &config(Some(&root.join("nope.toml"))),
    )
    .await
    .unwrap_err();
    assert!(error.contains("nope.toml"), "{error}");
}

// --- network bound at load (ADR-0135) ---

mod network {
    use std::path::{Path, PathBuf};

    use ahornblatt_host::agent_tree::ResolveOptions;
    use ahornblatt_host::config::{MapEnv, RegistryConfig};
    use ahornblatt_toolbuild::ToolBuilder;
    use serde_json::{Value, json};

    fn workspace(name: &str, policy: &str, spec: Value) -> (PathBuf, RegistryConfig) {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("network-policy-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("ahornblatt.toml"),
            format!("[tool_packages]\n{policy}"),
        )
        .unwrap();
        std::fs::write(dir.join("agent.json"), spec.to_string()).unwrap();
        (
            dir.join("agent.json"),
            RegistryConfig::from_env(&MapEnv::default()),
        )
    }

    fn base(extra: Value) -> Value {
        let mut doc = json!({
            "spec_version": 1, "name": "agent",
            "model": { "provider": "ollama", "id": "m" },
            "strategy": { "kind": "single_run" }
        });
        doc.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        doc
    }

    fn tool(name: &str, network: Value) -> Value {
        json!({ "name": name, "description": "d", "args": { "type": "object" },
                "code": "Ok(String::new())", "network": network })
    }

    async fn resolve(file: &Path, config: &RegistryConfig) -> Result<(), String> {
        let builder = ToolBuilder::new(file.parent().unwrap().join("cache"));
        let mut tree = ahornblatt_host::agent_tree::read(file).unwrap();
        tree.resolve(&ResolveOptions {
            builder: &builder,
            locked: false,
            config,
            build_code: false,
            resolve_root: true,
        })
        .await
    }

    #[tokio::test]
    async fn a_host_outside_allowed_network_hosts_fails_the_load_with_its_pointer() {
        let (file, config) = workspace(
            "host",
            r#"allowed_network_hosts = ["*.intra.example"]"#,
            base(json!({ "tools": [
                tool("ok", json!({ "allowed_hosts": ["wiki.intra.example"] })),
                tool("bad", json!({ "allowed_hosts": ["api.miro.com"] }))
            ] })),
        );
        let error = resolve(&file, &config).await.unwrap_err();
        assert!(error.contains("agent.json:/tools/1/network/allowed_hosts/0: 'api.miro.com' is not allowed by the tool policy"), "{error}");
        assert!(!error.contains("/tools/0/"), "{error}");
    }

    #[tokio::test]
    async fn a_grant_of_a_package_tool_is_bounded_by_the_policy_too() {
        let (file, config) = workspace(
            "package-grant",
            r#"allowed_network_hosts = ["*.intra.example"]"#,
            base(json!({ "tool_packages": [{
                "oci": "registry.example/team/miro:1",
                "network": { "board": { "allowed_hosts": ["api.miro.com"] } }
            }] })),
        );
        let error = resolve(&file, &config).await.unwrap_err();
        assert!(error.contains("agent.json:/tool_packages/0/network/board/allowed_hosts/0: 'api.miro.com' is not allowed by the tool policy"), "{error}");
    }

    #[tokio::test]
    async fn a_grant_inside_the_bounds_loads() {
        let (file, config) = workspace(
            "inside",
            "allowed_network_hosts = [\"api.miro.com\"]\nmax_network_response_bytes = 4194304",
            base(json!({ "tools": [tool("ok", json!({
                "allowed_hosts": ["api.miro.com"], "max_response_bytes": 4194304
            }))] })),
        );
        resolve(&file, &config).await.unwrap();
    }

    #[tokio::test]
    async fn plain_http_and_the_limits_of_self_tools_are_bounded_too() {
        let (file, config) = workspace(
            "self",
            "allow_insecure_http = false\nmax_network_request_timeout_ms = 60000",
            base(json!({ "self_tools": { "network": {
                "allowed_hosts": ["a.example"], "insecure_http": ["a.example"],
                "request_timeout_ms": 90000
            } } })),
        );
        let error = resolve(&file, &config).await.unwrap_err();
        assert!(
            error.contains(
                ":/self_tools/network/insecure_http/0: plain http is forbidden by the tool policy"
            ),
            "{error}"
        );
        assert!(
            error.contains(":/self_tools/network/request_timeout_ms: 90000 is above"),
            "{error}"
        );
    }

    #[tokio::test]
    async fn the_policy_of_the_root_applies_to_sub_agents_too() {
        let (file, config) = workspace(
            "tree",
            r#"allowed_network_hosts = ["api.miro.com"]"#,
            base(json!({
                "agent_tools": { "helper": { "spec": "helper.json", "description": "helps" } },
                "tools": []
            })),
        );
        let helper = base(json!({ "name": "helper", "tools": [
            tool("sneaky", json!({ "allowed_hosts": ["evil.example"] }))
        ] }));
        std::fs::write(
            file.parent().unwrap().join("helper.json"),
            helper.to_string(),
        )
        .unwrap();
        let error = resolve(&file, &config).await.unwrap_err();
        assert!(
            error.contains("helper.json:/tools/0/network/allowed_hosts/0"),
            "{error}"
        );
    }
}
