//! The `config` of a `tool_packages` entry against the package's schema (ADR-0141).

use ahornblatt_spec::{AgentSpec, AgentSpecExt};
use ahornblatt_test::TestDir;
use ahornblatt_toolpkg::testing::{PONG_MODULE, TestPackage, TestRegistry};
use ahornblatt_toolpkg::{PackageFetchError, PackageResolver, RegistryClient};
use serde_json::{Value, json};

fn package(schema: Option<Value>) -> TestPackage {
    let package = TestPackage::new("atl", "1.0.0").tool(
        "search",
        "Searches",
        json!({ "type": "object" }),
        PONG_MODULE.as_bytes(),
    );
    match schema {
        Some(schema) => package.field("config", schema),
        None => package,
    }
}

fn schema() -> Value {
    json!({ "type": "object", "required": ["base_url"], "additionalProperties": false,
        "properties": { "base_url": { "type": "string" }, "page_size": { "type": "integer" } } })
}

fn spec(reference: &str, config: Option<Value>) -> AgentSpec {
    let mut entry = json!({ "oci": reference });
    if let Some(config) = config {
        entry["config"] = config;
    }
    AgentSpec::from_json(
        &json!({ "spec_version": 1, "name": "agent",
            "model": { "provider": "ollama", "id": "m" },
            "strategy": { "kind": "single_run" },
            "tool_packages": [entry] })
        .to_string(),
    )
    .unwrap()
}

async fn resolve(
    schema: Option<Value>,
    config: Option<Value>,
) -> Result<Vec<ahornblatt_tools::ResolvedTool>, PackageFetchError> {
    let registry = TestRegistry::start().await;
    registry.push("test/atl", "1", &package(schema));
    let reference = format!("{}/test/atl:1", registry.host());
    let work = TestDir::new("pkg-config");
    PackageResolver::new(work.join("cache"), RegistryClient::default())
        .resolve(&spec(&reference, config), &work.join("ahornblatt.lock"))
        .await
}

#[tokio::test]
async fn a_fitting_config_reaches_the_resolved_tools() {
    let config = json!({ "base_url": "https://x", "page_size": 5 });
    let tools = resolve(Some(schema()), Some(config.clone())).await.unwrap();
    assert_eq!(tools[0].config, Some(config));
}

#[tokio::test]
async fn a_config_that_violates_the_schema_is_refused_with_its_pointer() {
    let error = resolve(Some(schema()), Some(json!({ "base_url": 3 })))
        .await
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("/tool_packages/0/config/base_url"),
        "{error}"
    );
    let error = resolve(Some(schema()), Some(json!({ "base_url": "u", "x": 1 })))
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("/tool_packages/0/config/x"), "{error}");
}

#[tokio::test]
async fn a_package_with_a_schema_checks_the_empty_config_too() {
    let error = resolve(Some(schema()), None).await.unwrap_err().to_string();
    assert!(error.contains("'base_url' is required"), "{error}");
    let tools = resolve(Some(json!({ "type": "object" })), None)
        .await
        .unwrap();
    assert_eq!(tools[0].config, Some(json!({})));
}

#[tokio::test]
async fn a_package_without_a_schema_takes_no_config() {
    let error = resolve(None, Some(json!({ "a": 1 })))
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("declares no `config` schema"), "{error}");
    assert_eq!(resolve(None, None).await.unwrap()[0].config, None);
}
