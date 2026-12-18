//! A spec with `definition.result` ends with a checked `AgentResult` (ADR-0143 D6, F13.19).

use std::sync::Arc;

use ahornblatt_interpreter::Interpreter;
use ahornblatt_llm::{LlmClient, LlmError, PromptExecutor};
use ahornblatt_prompt::{LlModel, Message, Prompt, ToolDescriptor};
use ahornblatt_spec::{AgentSpec, AgentSpecExt};
use futures_executor::block_on;
use futures_util::future::BoxFuture;
use serde_json::json;

/// Answers "done" to the task and `report` to the request for the result.
struct Reporter(&'static str);

impl LlmClient for Reporter {
    fn execute<'a>(
        &'a self,
        prompt: &'a Prompt,
        _model: &'a LlModel,
        _tools: &'a [ToolDescriptor],
    ) -> BoxFuture<'a, Result<Message, LlmError>> {
        let asked_for_result = prompt.messages.iter().any(|message| {
            serde_json::to_string(message)
                .is_ok_and(|text| text.contains("Report the result of your work now"))
        });
        let answer = if asked_for_result { self.0 } else { "done" };
        Box::pin(async move { Ok(Message::assistant(answer)) })
    }
}

fn run_with_result(report: &'static str) -> Result<serde_json::Value, String> {
    let document = json!({
        "spec_version": 1, "name": "developer",
        "model": { "provider": "mock", "id": "m" },
        "definition": { "id": "developer", "version": "1.0.0", "role": "Developer.", "goal": "Ship.",
            "result": { "required_fields": ["status", "summary"] } },
        "types": { "WorkOrder": {
            "type": "object",
            "properties": {
                "goal": { "type": "string" },
                "acceptance_criteria": { "type": "array", "items": { "type": "string" } }
            },
            "required": ["goal", "acceptance_criteria"]
        } },
        "input": "WorkOrder",
        "limits": { "max_steps": 20 },
        "strategy": { "kind": "single_run" }
    });
    let spec = AgentSpec::from_json(&document.to_string()).unwrap();
    spec.validate().unwrap();
    let agent = Interpreter::new(Arc::new(
        PromptExecutor::builder()
            .client("mock", Arc::new(Reporter(report)))
            .build(),
    ))
    .load(&spec)
    .unwrap();
    let order = json!({ "goal": "Fix it.", "acceptance_criteria": ["It works.", "It is fast."] });
    block_on(agent.run_json(order)).map_err(|error| error.to_string())
}

#[test]
fn a_run_with_a_result_contract_ends_with_the_checked_agent_result() {
    let result =
        run_with_result(r#"{ "status": "completed", "summary": "Done.", "criteria_met": [1, 2] }"#)
            .unwrap();

    assert_eq!(
        result,
        json!({ "status": "completed", "summary": "Done.", "criteria_met": [1, 2] })
    );
}

#[test]
fn a_result_that_misses_a_criterion_fails_the_run_with_the_problems() {
    let error =
        run_with_result(r#"{ "status": "completed", "summary": "Done.", "criteria_met": [1] }"#)
            .unwrap_err();

    assert!(
        error.contains("result contract: /criteria_met: criterion 2 is not met"),
        "{error}"
    );
}
