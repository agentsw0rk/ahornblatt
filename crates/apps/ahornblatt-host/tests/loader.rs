//! Loads specs with their tools and sub-agents (ADR-0040, ADR-0050).

use std::path::PathBuf;

use ahornblatt_host::loader::AgentLoader;
use ahornblatt_host::provisioning::SubAgentSupplier as _;
use ahornblatt_toolbuild::ToolBuilder;

fn specs() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../examples/specs")
}

#[tokio::test]
async fn loads_specs_with_sub_agents_and_offers_them_as_tools() {
    let tools_cache = ahornblatt_test::TestDir::new("loader-tools");
    let loader = AgentLoader::new(ToolBuilder::new(tools_cache.path()));

    let (spec, _agent) = loader
        .load(&specs().join("coordinator.json"), None)
        .await
        .unwrap();
    let tools: Vec<_> = loader
        .supply(&spec, &specs())
        .await
        .unwrap()
        .iter()
        .map(|agent| agent.tool_for(None))
        .collect();

    assert_eq!(spec.name, "coordinator");
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].name(), "translator");
    assert_eq!(
        tools[0].descriptor().description,
        "Translates a German text into English"
    );
}

#[tokio::test]
async fn reports_invalid_specs_with_their_file_and_pointer() {
    let dir = ahornblatt_test::TestDir::new("loader");
    let file = dir.join("broken.json");
    std::fs::write(
        &file,
        r#"{ "spec_version": 1, "name": "broken", "model": { "provider": "ollama", "id": "m" },
            "graph": { "edges": [ { "from": "start", "to": "nowhere" } ] } }"#,
    )
    .unwrap();

    let error = AgentLoader::new(ToolBuilder::new(&dir))
        .load(&file, None)
        .await
        .err()
        .unwrap();

    assert!(error.contains("broken.json:/graph/edges/0/to"), "{error}");
}

/// A fixed answer, to stand in for a System One service.
struct Technical;

impl ahornblatt_agents::decision::Decider for Technical {
    fn decide<'a>(
        &'a self,
        _decision: &'a ahornblatt_agents::decision::Decision,
        _state: &'a serde_json::Value,
    ) -> futures_util::future::BoxFuture<
        'a,
        Result<ahornblatt_agents::decision::Verdict, ahornblatt_agents::decision::DecideError>,
    > {
        Box::pin(std::future::ready(Ok(
            ahornblatt_agents::decision::Verdict::new("technical"),
        )))
    }
}

#[tokio::test]
async fn gives_the_decider_to_specs_with_system_one_decisions() {
    let dir = ahornblatt_test::TestDir::new("decider");
    let mut spec: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(specs().join("ticket_router.json")).unwrap())
            .unwrap();
    spec["graph"]["nodes"][0]["params"]["decider"] = "system_one".into();
    let file = dir.join("ticket_router.json");
    std::fs::write(&file, spec.to_string()).unwrap();
    // No service in the environment, whatever the process has.
    let loader = || {
        AgentLoader::new(ToolBuilder::new(&dir)).with_env(std::sync::Arc::new(
            ahornblatt_host::config::MapEnv::default(),
        ))
    };

    let without = loader().load(&file, None).await.err().unwrap();
    let with = loader().with_decider(std::sync::Arc::new(Technical));

    assert!(without.contains("system_one"), "{without}");
    assert!(with.load(&file, None).await.is_ok());
}

#[tokio::test]
async fn loads_the_flow_example_and_refuses_agent_types_that_differ_from_the_sub_agent() {
    let tools_cache = ahornblatt_test::TestDir::new("loader-tools");
    let loader = AgentLoader::new(ToolBuilder::new(tools_cache.path()));
    loader
        .load(&specs().join("topic_report.json"), None)
        .await
        .unwrap();

    let dir = ahornblatt_test::TestDir::new("loader-flow");
    std::fs::copy(specs().join("echo.json"), dir.join("echo.json")).unwrap();
    let file = dir.join("flow.json");
    std::fs::write(
        &file,
        r#"{ "spec_version": 1, "name": "flow", "model": { "provider": "ollama", "id": "m" },
             "output": "Topic",
             "types": { "Topic": { "type": "object", "properties": { "title": { "type": "string" } } } },
             "agent_tools": { "worker": { "spec": "echo.json", "description": "Echoes" } },
             "graph": {
               "nodes": [ { "id": "work", "kind": "agent", "params": { "agent": "worker", "output": "Topic" } } ],
               "edges": [ { "from": "start", "to": "work" }, { "from": "work", "to": "finish" } ]
             } }"#,
    )
    .unwrap();

    let error = loader.load(&file, None).await.err().unwrap();

    assert!(
        error.contains(
            "the agent 'worker' has the output type 'string', but the node declares 'Topic'"
        ),
        "{error}"
    );
}

/// A sub-agent runs on behalf of the user of the calling run (ADR-0114): its key-value store is
/// that user's.
#[tokio::test]
async fn sub_agents_use_the_key_value_store_of_the_calling_user() {
    use ahornblatt_host::config::MapEnv;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let ollama = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "message": { "role": "assistant", "content": "", "tool_calls": [
                { "function": { "name": "store_value",
                                "arguments": { "key": "color", "value": "red" } } }
            ] },
            "done": true
        })))
        .up_to_n_times(1)
        .mount(&ollama)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "message": { "role": "assistant", "content": "stored" }, "done": true
        })))
        .mount(&ollama)
        .await;
    let dir = ahornblatt_test::TestDir::new("sub-user");
    let model = serde_json::json!({ "provider": "ollama", "id": "m" });
    std::fs::write(
        dir.join("helper.json"),
        serde_json::json!({
            "spec_version": 1, "name": "helper", "model": model,
            "builtin_tools": { "tools": ["store_value"], "root": "." },
            "strategy": { "kind": "single_run" }
        })
        .to_string(),
    )
    .unwrap();
    std::fs::write(
        dir.join("main.json"),
        serde_json::json!({
            "spec_version": 1, "name": "main", "model": model,
            "agent_tools": { "helper": { "spec": "helper.json", "description": "Helps" } },
            "strategy": { "kind": "single_run" }
        })
        .to_string(),
    )
    .unwrap();
    let loader = AgentLoader::new(ToolBuilder::new(dir.join("tools"))).with_env(
        std::sync::Arc::new(MapEnv::new([("OLLAMA_HOST", ollama.uri().as_str())])),
    );
    let (spec, _agent, provisioned) = loader
        .load_provisioned(&dir.join("main.json"), None)
        .await
        .unwrap();

    let tools = provisioned.run(Some("anna")).unwrap().user_tools();
    let helper = tools.iter().find(|tool| tool.name() == "helper").unwrap();
    helper
        .call_json(serde_json::json!({ "request": "remember red" }))
        .await
        .unwrap();

    assert_eq!(spec.name, "main");
    let hex: String = "anna".bytes().map(|byte| format!("{byte:02x}")).collect();
    assert!(
        dir.join(format!("users/{hex}/kv.json")).exists(),
        "{:?}",
        std::fs::read_dir(&dir).unwrap().collect::<Vec<_>>()
    );
}

/// A sub-agent that two parents name (a diamond) is loaded and provisioned once and shared:
/// one connection to its MCP server (ADR-0115).
#[tokio::test]
async fn a_sub_agent_under_two_parents_is_provisioned_once() {
    use ahornblatt_mcp::testing::SseTestServer;
    let server = SseTestServer::start().await;
    let dir = ahornblatt_test::TestDir::new("diamond");
    let model = serde_json::json!({ "provider": "ollama", "id": "m" });
    let write = |file: &str, subs: &[(&str, &str)], extra: serde_json::Value| {
        let mut value = serde_json::json!({
            "spec_version": 1, "name": file.trim_end_matches(".json"), "model": model,
            "strategy": { "kind": "single_run" },
            "agent_tools": subs.iter().map(|(n, f)| ((*n).to_owned(),
                serde_json::json!({ "spec": f, "description": "d" })))
                .collect::<serde_json::Map<_, _>>()
        });
        for (key, field) in extra.as_object().into_iter().flatten() {
            value[key] = field.clone();
        }
        std::fs::write(dir.join(file), value.to_string()).unwrap();
    };
    write(
        "root.json",
        &[("left", "left.json"), ("right", "right.json")],
        serde_json::json!({}),
    );
    write(
        "left.json",
        &[("shared", "shared.json")],
        serde_json::json!({}),
    );
    write(
        "right.json",
        &[("shared", "shared.json")],
        serde_json::json!({}),
    );
    write(
        "shared.json",
        &[],
        serde_json::json!({ "mcp_servers": { "legacy": {
            "url": server.url(), "transport": "sse", "tools": ["reverse"] } } }),
    );
    let loader = AgentLoader::new(ToolBuilder::new(dir.join("tools"))).with_env(
        std::sync::Arc::new(ahornblatt_host::config::MapEnv::default()),
    );

    loader.load(&dir.join("root.json"), None).await.unwrap();

    assert_eq!(server.connections(), 1);
}

/// A workspace (`ahornblatt.toml`) with the harnesses `caller` (root spec `caller/root.json`, which
/// calls `harness:reviewer`) and `reviewer` (root spec `reviewer/review.json`).
fn harness_workspace(name: &str) -> (ahornblatt_test::TestDir, PathBuf) {
    let dir = ahornblatt_test::TestDir::new(name);
    std::fs::write(dir.join("ahornblatt.toml"), "").unwrap();
    for (folder, spec, tools) in [
        (
            "caller",
            "root",
            r#","agent_tools":{"reviewer":{"url":"harness:reviewer","description":"Reviews drafts"}}"#,
        ),
        ("reviewer", "review", ""),
    ] {
        std::fs::create_dir_all(dir.join(folder)).unwrap();
        std::fs::write(
            dir.join(format!("{folder}/{spec}.json")),
            format!(
                r#"{{"spec_version":1,"name":"{spec}","model":{{"provider":"ollama","id":"m"}},"strategy":{{"kind":"single_run"}}{tools}}}"#
            ),
        )
        .unwrap();
        std::fs::write(
            dir.join(format!("{folder}/{folder}.harness.json")),
            format!(r#"{{"version":1,"name":"{folder}","spec":"{spec}.json"}}"#),
        )
        .unwrap();
    }
    let file = dir.join("caller/root.json");
    (dir, file)
}

#[tokio::test]
async fn a_harness_reference_in_a_workspace_runs_as_a_local_sub_agent_and_says_so() {
    let (dir, file) = harness_workspace("loader-harness-local");
    let notices = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let seen = std::sync::Arc::clone(&notices);
    let loader = AgentLoader::new(ToolBuilder::new(dir.join(".ahornblatt/tools"))).with_notice(
        std::sync::Arc::new(move |line: &str| {
            seen.lock().unwrap().push(line.to_owned());
        }),
    );

    let (_spec, _agent, provisioned) = loader.load_provisioned(&file, None).await.unwrap();
    let tools = provisioned.tools_for(None).unwrap();

    let reviewer = tools
        .iter()
        .find(|tool| tool.name() == "reviewer")
        .expect("the reviewer is a tool of the caller");
    assert_eq!(reviewer.descriptor().description, "Reviews drafts");
    assert_eq!(
        *notices.lock().unwrap(),
        [
            "reviewer: harness:reviewer runs locally as a sub-agent (reviewer/review.json); \
          deployed it is an A2A call to https://reviewer.reviewer.svc:8443"
        ]
    );
}

#[tokio::test]
async fn a_harness_reference_outside_a_workspace_is_refused_and_names_the_local_run() {
    let (dir, file) = harness_workspace("loader-harness-outside");
    let lone = ahornblatt_test::TestDir::new("loader-harness-lone");
    std::fs::copy(&file, lone.join("root.json")).unwrap();

    let error = AgentLoader::new(ToolBuilder::new(dir.join(".ahornblatt/tools")))
        .load(&lone.join("root.json"), None)
        .await
        .err()
        .unwrap();

    assert!(
        error.contains("root.json:/agent_tools/reviewer/url: `harness:reviewer`")
            && error.contains("outside a workspace")
            && error.contains("inside a workspace")
            && error.contains("use the target locally"),
        "{error}"
    );
}

/// A local sub-agent called without a user still gets the tools of its `"*"` MCP server, listed
/// for the call (ADR-0147 Q27) – not only when the caller has a user.
#[tokio::test]
async fn a_sub_agent_without_a_user_gets_the_tools_of_its_star_server() {
    use ahornblatt_host::config::MapEnv;
    use ahornblatt_mcp::testing::SseTestServer;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let mcp = SseTestServer::start().await;
    let ollama = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "message": { "role": "assistant", "content": "done" }, "done": true
        })))
        .mount(&ollama)
        .await;
    let dir = ahornblatt_test::TestDir::new("sub-star");
    let model = serde_json::json!({ "provider": "ollama", "id": "m" });
    std::fs::write(
        dir.join("helper.json"),
        serde_json::json!({
            "spec_version": 1, "name": "helper", "model": model,
            "mcp_servers": { "s": { "url": mcp.url(), "transport": "sse", "tools": "*" } },
            "strategy": { "kind": "single_run" }
        })
        .to_string(),
    )
    .unwrap();
    std::fs::write(
        dir.join("main.json"),
        serde_json::json!({
            "spec_version": 1, "name": "main", "model": model,
            "agent_tools": { "helper": { "spec": "helper.json", "description": "Helps" } },
            "strategy": { "kind": "single_run" }
        })
        .to_string(),
    )
    .unwrap();
    let loader = AgentLoader::new(ToolBuilder::new(dir.join("tools"))).with_env(
        std::sync::Arc::new(MapEnv::new([("OLLAMA_HOST", ollama.uri().as_str())])),
    );
    let (_, _agent, provisioned) = loader
        .load_provisioned(&dir.join("main.json"), None)
        .await
        .unwrap();

    let tools = provisioned.tools();
    let helper = tools.iter().find(|tool| tool.name() == "helper").unwrap();
    helper
        .call_json(serde_json::json!({ "request": "hi" }))
        .await
        .unwrap();

    let request = &ollama.received_requests().await.unwrap()[0];
    let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
    assert!(
        body["tools"]
            .as_array()
            .is_some_and(|tools| !tools.is_empty()),
        "{body}"
    );
}

#[tokio::test]
async fn loads_a_spec_that_exists_only_in_memory_and_runs_it() {
    use std::sync::Arc;

    use ahornblatt_host::config::MapEnv;
    use ahornblatt_interpreter::RunExtras;
    use ahornblatt_spec::AgentSpecExt as _;
    use serde_json::json;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let llm = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "message": { "role": "assistant", "content": "from memory" }, "done": true
        })))
        .expect(1)
        .mount(&llm)
        .await;
    let dir = ahornblatt_test::TestDir::new("in-memory");
    let spec = ahornblatt_spec::AgentSpec::from_json(
        &json!({
            "spec_version": 1, "name": "task",
            "model": { "provider": "ollama", "id": "m" },
            "strategy": { "kind": "single_run" }
        })
        .to_string(),
    )
    .unwrap();
    let loader = AgentLoader::new(ToolBuilder::new(dir.path()))
        .with_env(Arc::new(MapEnv::new([("OLLAMA_HOST", llm.uri().as_str())])));

    let (_, agent, _) = loader.load_in_memory(spec, dir.path(), None).await.unwrap();
    let output = agent
        .run_with(json!("hi"), RunExtras::default())
        .await
        .unwrap();

    assert_eq!(output, json!("from memory"));
    assert!(
        !dir.join("task.json").exists(),
        "no file was written for the spec"
    );
}
