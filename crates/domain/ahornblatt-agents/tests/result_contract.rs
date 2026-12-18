//! The result contract of an agent with `definition.result` (ADR-0143 D6, F13.19).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use ahornblatt_agents::events::{AgentEvent, Feature, ResultSource};
use ahornblatt_agents::result_contract::{CRITERIA_KEY, TOOL_LEDGER_KEY};
use ahornblatt_agents::run_lifecycle::AgentRun;
use ahornblatt_agents::{AgentContext, implementations};
use ahornblatt_llm::PromptExecutor;
use ahornblatt_prompt::{LlModel, Prompt};
use ahornblatt_test::MockLlmClient;
use futures_executor::block_on;
use serde_json::{Value, json};

fn context() -> AgentContext {
    AgentContext::new(
        Arc::new(PromptExecutor::builder().build()),
        LlModel::new("mock", "m"),
        Prompt::builder("p").system("rules").build(),
    )
}

#[test]
fn a_fresh_run_with_a_result_contract_keeps_the_criteria_and_an_empty_ledger() {
    let mut ctx = context();
    let run = AgentRun::new(json!("go")).with_result_contract(2);

    block_on(run.run(&mut ctx, |_ctx, _observer| {
        Box::pin(async { Ok(json!("done")) })
    }))
    .unwrap();

    assert_eq!(ctx.load::<usize>(CRITERIA_KEY).unwrap(), Some(2));
    assert_eq!(ctx.load::<Value>(TOOL_LEDGER_KEY).unwrap(), Some(json!([])));
}

#[test]
fn a_resumed_run_keeps_the_ledger_of_its_checkpoint() {
    let mut ctx = context();
    ctx.store(
        TOOL_LEDGER_KEY,
        &json!([{ "id": "1", "tool": "t", "ok": true }]),
    )
    .unwrap();
    let run = AgentRun::new(json!("go")).with_result_contract(2).resumed();

    block_on(run.run(&mut ctx, |_ctx, _observer| {
        Box::pin(async { Ok(json!("done")) })
    }))
    .unwrap();

    assert_eq!(
        ctx.load::<Value>(TOOL_LEDGER_KEY).unwrap(),
        Some(json!([{ "id": "1", "tool": "t", "ok": true }]))
    );
}

#[test]
fn a_fresh_run_with_a_result_contract_keeps_its_input_for_a_continuation() {
    use ahornblatt_agents::result_contract::RUN_INPUT_VALUE_KEY;
    let mut ctx = context();
    let run = AgentRun::new(json!({ "goal": "Fix it." })).with_result_contract(1);

    block_on(run.run(&mut ctx, |_ctx, _observer| {
        Box::pin(async { Ok(json!("done")) })
    }))
    .unwrap();

    assert_eq!(
        ctx.load::<Value>(RUN_INPUT_VALUE_KEY).unwrap(),
        Some(json!({ "goal": "Fix it." }))
    );
}

#[test]
fn a_continued_run_keeps_the_state_of_its_checkpoint_but_forgets_that_it_was_blocked() {
    use ahornblatt_agents::result_contract::{RESULT_STATUS_KEY, RUN_INPUT_VALUE_KEY};
    let mut ctx = context();
    ctx.store(RESULT_STATUS_KEY, &"blocked").unwrap();
    ctx.store(CRITERIA_KEY, &2).unwrap();
    ctx.store(RUN_INPUT_VALUE_KEY, &json!({ "goal": "Fix it." }))
        .unwrap();
    ctx.store(
        TOOL_LEDGER_KEY,
        &json!([{ "id": "1", "tool": "t", "ok": true }]),
    )
    .unwrap();
    let run = AgentRun::new(json!({ "goal": "Use serde." }))
        .with_definition_prompt("# Current task\nAnother", None)
        .with_result_contract(2)
        .continued();

    block_on(run.run(&mut ctx, |_ctx, _observer| {
        Box::pin(async { Ok(json!("done")) })
    }))
    .unwrap();

    assert_eq!(ctx.load::<Value>(RESULT_STATUS_KEY).unwrap(), None);
    assert_eq!(ctx.load::<usize>(CRITERIA_KEY).unwrap(), Some(2));
    assert_eq!(
        ctx.load::<Value>(RUN_INPUT_VALUE_KEY).unwrap(),
        Some(json!({ "goal": "Fix it." }))
    );
    assert_eq!(
        ctx.load::<Value>(TOOL_LEDGER_KEY).unwrap().unwrap()[0]["id"],
        "1"
    );
    // The task of the checkpoint stays pinned; it is not pinned a second time.
    assert!(!format!("{:?}", ctx.prompt().messages).contains("Another"));
}

fn result_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "status": { "type": "string" },
            "summary": { "type": "string" },
            "criteria_met": { "type": "array", "items": { "type": "integer" } },
            "verification_calls": { "type": "array", "items": { "type": "string" } },
            "escalation": { "type": "string" }
        },
        "required": ["status", "summary"]
    })
}

#[derive(Default)]
struct Events(Mutex<Vec<AgentEvent>>);

impl Feature for Events {
    fn on_event(&self, event: &AgentEvent) {
        self.0.lock().unwrap().push(event.clone());
    }
}

fn reporting_context(mock: MockLlmClient) -> (AgentContext, Arc<Events>) {
    let executor = PromptExecutor::builder()
        .client("mock", Arc::new(mock))
        .build();
    let mut ctx = AgentContext::new(
        Arc::new(executor),
        LlModel::new("mock", "m"),
        Prompt::builder("p").user("task").build(),
    );
    ctx.store(CRITERIA_KEY, &2).unwrap();
    ctx.store(
        TOOL_LEDGER_KEY,
        &json!([{ "id": "c1", "tool": "run_command", "ok": true }]),
    )
    .unwrap();
    let events = Arc::new(Events::default());
    let ctx = ctx.install(events.clone());
    (ctx, events)
}

fn report_result() -> ahornblatt_graph::NodeFn<AgentContext> {
    implementations::node(
        "report_result",
        &json!({ "type": "AgentResult", "allowed_statuses": ["completed", "blocked"] }),
        &BTreeMap::from([("AgentResult".to_string(), result_schema())]),
    )
    .unwrap()
}

const GOOD: &str = r#"{ "status": "completed", "summary": "done", "criteria_met": [1, 2], "verification_calls": ["c1"] }"#;
const MISSING_CRITERION: &str = r#"{ "status": "completed", "summary": "done", "criteria_met": [1], "verification_calls": ["c9"] }"#;

#[test]
fn report_result_asks_again_with_the_problems_and_reports_the_checks() {
    let mock =
        MockLlmClient::new(MISSING_CRITERION).answer_when_contains("Your result is rejected", GOOD);
    let (mut ctx, events) = reporting_context(mock);

    let result = block_on(report_result()(&mut ctx, json!("final answer"))).unwrap();

    assert_eq!(result["criteria_met"], json!([1, 2]));
    let checks: Vec<_> = events
        .0
        .lock()
        .unwrap()
        .iter()
        .filter_map(|event| match event {
            AgentEvent::ResultChecked {
                status,
                source,
                problems,
            } => Some((status.clone(), *source, problems.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(
        checks,
        [
            (
                Some("completed".to_string()),
                ResultSource::Model,
                vec![
                    "/criteria_met: criterion 2 is not met".to_string(),
                    "/verification_calls/0: 'c9' is not a tool call of this run".to_string()
                ]
            ),
            (Some("completed".to_string()), ResultSource::Model, vec![]),
        ]
    );
}

#[test]
fn report_result_fails_with_the_problems_when_the_retries_are_used_up() {
    let (mut ctx, events) = reporting_context(MockLlmClient::new(MISSING_CRITERION));

    let error = block_on(report_result()(&mut ctx, json!("final answer"))).unwrap_err();

    assert_eq!(
        error.to_string(),
        "result contract: /criteria_met: criterion 2 is not met; /verification_calls/0: 'c9' is not a tool call of this run"
    );
    let checked = events
        .0
        .lock()
        .unwrap()
        .iter()
        .filter(|event| matches!(event, AgentEvent::ResultChecked { .. }))
        .count();
    assert_eq!(checked, 3, "the first answer and two retries");
}

const BLOCKED: &str =
    r#"{ "status": "blocked", "summary": "stuck", "escalation": "Needs a new dependency." }"#;

#[test]
fn a_blocked_result_is_saved_with_its_status_so_the_run_can_be_continued() {
    use ahornblatt_agents::checkpoints::{CheckpointStore, MemoryCheckpointStore};
    use ahornblatt_agents::observer::AgentObserver;
    use ahornblatt_agents::result_contract::RESULT_STATUS_KEY;
    use ahornblatt_graph::{Checkpoint, CheckpointObserver};

    let (mut ctx, _events) = reporting_context(MockLlmClient::new(BLOCKED));
    let store = Arc::new(MemoryCheckpointStore::default());
    let observer = AgentObserver::new().with_checkpoints(store.clone(), "run");
    ctx.set_progress_saver(observer.progress_saver());
    let checkpoint = Checkpoint {
        path: vec!["report".into()],
        input: json!("final answer"),
    };
    block_on(observer.checkpoint(&ctx, &checkpoint)).unwrap();

    block_on(report_result()(&mut ctx, json!("final answer"))).unwrap();

    let state = block_on(store.load("run")).unwrap().unwrap();
    assert_eq!(state.context.storage[RESULT_STATUS_KEY], json!("blocked"));
    let last = state.context.prompt.messages.last().unwrap();
    assert!(
        format!("{last:?}").contains("Needs a new dependency."),
        "the saved history ends with the blocked report: {last:?}"
    );
}
