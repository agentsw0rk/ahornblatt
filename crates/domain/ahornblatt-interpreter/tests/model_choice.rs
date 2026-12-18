//! A caller picks the model of a run with `ahornblatt.io/model` among `model.allowed`
//! (ADR-0147 Q26, F09.21).

use std::sync::Arc;

use ahornblatt_interpreter::{InterpretedAgent, Interpreter};
use ahornblatt_llm::{LlmClient, LlmError, PromptExecutor};
use ahornblatt_prompt::{LlModel, Message, Prompt, ToolDescriptor};
use ahornblatt_spec::{AgentSpec, AgentSpecExt};
use ahornblatt_tools::{RunContext, with_run_context};
use futures_executor::block_on;
use futures_util::future::BoxFuture;
use serde_json::json;

/// Answers with `<provider>:<model>`.
struct Echo(&'static str);

impl LlmClient for Echo {
    fn execute<'a>(
        &'a self,
        _prompt: &'a Prompt,
        model: &'a LlModel,
        _tools: &'a [ToolDescriptor],
    ) -> BoxFuture<'a, Result<Message, LlmError>> {
        Box::pin(async move { Ok(Message::assistant(format!("{}:{}", self.0, model.id))) })
    }
}

fn agent(allowed: Option<serde_json::Value>) -> InterpretedAgent {
    let mut model = json!({ "provider": "ollama", "id": "own" });
    if let Some(allowed) = allowed {
        model["allowed"] = allowed;
    }
    let spec = AgentSpec::from_json(
        &json!({ "name": "a", "spec_version": 1, "model": model,
                 "strategy": { "kind": "single_run" } })
        .to_string(),
    )
    .unwrap();
    let executor = PromptExecutor::builder()
        .client("ollama", Arc::new(Echo("ollama")))
        .client("openai", Arc::new(Echo("openai")))
        .build();
    Interpreter::new(Arc::new(executor)).load(&spec).unwrap()
}

fn run(agent: &InterpretedAgent, model: Option<&str>) -> Result<String, String> {
    let mut context = RunContext::new("r1");
    if let Some(model) = model {
        context
            .metadata
            .insert("ahornblatt.io/model".into(), model.into());
    }
    block_on(with_run_context(Some(context), agent.run("hi"))).map_err(|error| error.to_string())
}

#[test]
fn an_allowed_model_replaces_the_spec_model_for_the_run() {
    let agent = agent(Some(json!(["openai/gpt-4o"])));

    assert_eq!(run(&agent, Some("openai/gpt-4o")).unwrap(), "openai:gpt-4o");
}

#[test]
fn the_spec_model_is_implicitly_allowed() {
    let agent = agent(Some(json!(["openai/gpt-4o"])));

    assert_eq!(run(&agent, Some("ollama/own")).unwrap(), "ollama:own");
}

#[test]
fn without_a_choice_the_spec_model_runs() {
    let agent = agent(Some(json!(["openai/gpt-4o"])));

    assert_eq!(run(&agent, None).unwrap(), "ollama:own");
}

#[test]
fn a_model_outside_the_list_is_refused_naming_the_allowed_ones() {
    let agent = agent(Some(json!(["openai/gpt-4o"])));

    let error = run(&agent, Some("openai/gpt-5")).unwrap_err();

    assert_eq!(
        error,
        "model 'openai/gpt-5' is not allowed for this agent (allowed: ollama/own, openai/gpt-4o)"
    );
}

#[test]
fn a_spec_without_a_list_ignores_the_choice() {
    let agent = agent(None);

    assert_eq!(run(&agent, Some("openai/gpt-4o")).unwrap(), "ollama:own");
}
