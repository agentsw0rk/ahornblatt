//! Tools from resolved packages (ADR-0107) run in the sandbox like spec tools.

use ahornblatt_spec::AgentSpecExt;
use std::sync::Arc;

use ahornblatt_interpreter::{Interpreter, InterpreterError};
use ahornblatt_llm::PromptExecutor;
use ahornblatt_sandbox::SandboxRuntime;
use ahornblatt_spec::AgentSpec;
use ahornblatt_test::MockLlmClient;
use ahornblatt_tools::{ResolvedTool, ToolArtifact};
use futures_executor::block_on;
use serde_json::json;

/// Tool ABI v1 module that always answers `pong`.
const PONG: &str = r#"(module
  (memory (export "memory") 1)
  (data (i32.const 1024) "{\"ok\":\"pong\"}")
  (func (export "gw_alloc") (param i32) (result i32) (i32.const 2048))
  (func (export "gw_call") (param i32 i32) (result i64)
    (i64.or (i64.shl (i64.const 1024) (i64.const 32)) (i64.const 13))))"#;

fn package_tool() -> ResolvedTool {
    ResolvedTool {
        name: "ping".into(),
        description: "Answers pong".into(),
        args: json!({ "type": "object" }),
        artifact: ToolArtifact {
            name: "ping".into(),
            bytes: PONG.as_bytes().to_vec(),
            hash: "test".into(),
        },
        limits: Default::default(),
        network: None,
        warnings: Vec::new(),
        config: None,
    }
}

fn spec() -> AgentSpec {
    AgentSpec::from_json(
        &json!({
            "spec_version": 1, "name": "agent",
            "model": { "provider": "ollama", "id": "m" },
            "tool_packages": [{ "oci": "registry.example/test/ping:1", "tools": ["ping"] }],
            "strategy": { "kind": "single_run" }
        })
        .to_string(),
    )
    .unwrap()
}

fn executor() -> Arc<PromptExecutor> {
    let mock = MockLlmClient::new("?")
        .call_tool_when_contains("ping please", "ping", json!({}))
        .answer_when_contains("pong", "The tool said pong.");
    Arc::new(
        PromptExecutor::builder()
            .client("ollama", Arc::new(mock))
            .build(),
    )
}

#[test]
fn offers_package_tools_to_the_model() {
    let agent = Interpreter::new(executor())
        .with_tool_runtime(Arc::new(SandboxRuntime::new().unwrap()))
        .with_package_tools(vec![package_tool()])
        .load(&spec())
        .unwrap();

    assert_eq!(
        block_on(agent.run("ping please")).unwrap(),
        "The tool said pong."
    );
}

#[test]
fn package_tools_need_a_tool_runtime() {
    let error = Interpreter::new(executor())
        .with_package_tools(vec![package_tool()])
        .load(&spec())
        .err()
        .unwrap();
    assert!(
        matches!(error, InterpreterError::MissingToolRuntime),
        "{error}"
    );
}

/// A runtime whose tools answer `pong` and record the JSON they are called with.
struct Recording(std::sync::Arc<std::sync::Mutex<Vec<serde_json::Value>>>);

impl ahornblatt_tools::ToolRuntime for Recording {
    fn instantiate(
        &self,
        _artifact: &ToolArtifact,
        descriptor: ahornblatt_tools::ToolDescriptor,
    ) -> Result<Arc<dyn ahornblatt_tools::DynTool>, ahornblatt_tools::ToolError> {
        struct Tool(
            ahornblatt_tools::ToolDescriptor,
            std::sync::Arc<std::sync::Mutex<Vec<serde_json::Value>>>,
        );
        impl ahornblatt_tools::DynTool for Tool {
            fn name(&self) -> &str {
                &self.0.name
            }
            fn descriptor(&self) -> ahornblatt_tools::ToolDescriptor {
                self.0.clone()
            }
            fn call_json(
                &self,
                args: serde_json::Value,
            ) -> futures_util::future::BoxFuture<'_, Result<String, ahornblatt_tools::ToolError>>
            {
                self.1.lock().unwrap().push(args);
                Box::pin(async { Ok("pong".to_owned()) })
            }
        }
        Ok(Arc::new(Tool(descriptor, Arc::clone(&self.0))))
    }
}

#[test]
fn package_tools_with_a_config_get_it_next_to_the_arguments() {
    let calls = Default::default();
    let mut tool = package_tool();
    tool.config = Some(json!({ "base_url": "https://x" }));
    let agent = Interpreter::new(executor())
        .with_tool_runtime(Arc::new(Recording(Arc::clone(&calls))))
        .with_package_tools(vec![tool])
        .load(&spec())
        .unwrap();

    block_on(agent.run("ping please")).unwrap();

    assert_eq!(
        calls.lock().unwrap()[0],
        json!({ "args": {}, "config": { "base_url": "https://x" } })
    );
}
