//! `builtin_tools.fetch.headers` in provisioning (ADR-0110 addendum): placeholders are resolved from
//! the environment when the agent starts; the fetch tool then adds the headers.

use std::path::PathBuf;

use ahornblatt_host::config::MapEnv;
use ahornblatt_spec::{AgentSpec, AgentSpecExt};
use serde_json::json;
use wiremock::matchers::{header, method};
use wiremock::{Mock, MockServer, ResponseTemplate};

mod support;

fn spec() -> AgentSpec {
    AgentSpec::from_json(
        &json!({
            "spec_version": 1, "name": "agent",
            "model": { "provider": "ollama", "id": "m" },
            "builtin_tools": { "tools": ["fetch"], "fetch": {
                "allowed_hosts": ["127.0.0.1"], "allow_http": true,
                "headers": { "127.0.0.1": { "Authorization": "Bearer ${MIRO_TOKEN}" } } } },
            "strategy": { "kind": "single_run" }
        })
        .to_string(),
    )
    .unwrap()
}

#[tokio::test]
async fn a_missing_variable_of_a_fetch_header_is_a_start_error() {
    let error = support::tools_in(&spec(), &PathBuf::from("."), MapEnv::new([]), None)
        .await
        .err()
        .expect("provisioning should fail");
    assert!(
        error.contains("missing environment variable MIRO_TOKEN"),
        "{error}"
    );
    assert!(error.contains("builtin_tools.fetch.headers"), "{error}");
}

#[tokio::test]
async fn the_fetch_tool_sends_the_resolved_header_and_the_value_stays_out_of_the_result() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(header("authorization", "Bearer s3cret-miro"))
        .respond_with(ResponseTemplate::new(200).set_body_string("boards"))
        .expect(1)
        .mount(&server)
        .await;
    let tools = support::tools_in(
        &spec(),
        &PathBuf::from("."),
        MapEnv::new([("MIRO_TOKEN", "s3cret-miro")]),
        None,
    )
    .await
    .unwrap();
    let fetch = tools.iter().find(|tool| tool.name() == "fetch").unwrap();

    let text = fetch
        .call_json(json!({ "url": format!("{}/boards", server.uri()) }))
        .await
        .unwrap();

    assert!(text.ends_with("boards"), "{text}");
    assert!(!text.contains("s3cret-miro"));
}
