//! A runtime stop of a run with a result contract ends with a `budget_exceeded` result
//! (ADR-0143 D7, F13.20).

use std::sync::{Arc, Mutex};

use ahornblatt_agents::events::{AgentEvent, Feature, ResultSource};
use ahornblatt_agents::observer::AgentObserver;
use ahornblatt_agents::run_lifecycle::{AgentRun, RunError};
use ahornblatt_agents::{AgentContext, Budget};
use ahornblatt_graph::EngineError;
use ahornblatt_llm::PromptExecutor;
use ahornblatt_prompt::{LlModel, Prompt};
use futures_executor::block_on;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};

#[derive(Default)]
struct Events(Mutex<Vec<AgentEvent>>);

impl Feature for Events {
    fn on_event(&self, event: &AgentEvent) {
        self.0.lock().unwrap().push(event.clone());
    }
}

fn context() -> (AgentContext, Arc<Events>) {
    let events = Arc::new(Events::default());
    let ctx = AgentContext::new(
        Arc::new(PromptExecutor::builder().build()),
        LlModel::new("mock", "m"),
        Prompt::builder("p").system("rules").build(),
    )
    .install(events.clone());
    (ctx, events)
}

fn names(events: &Events) -> Vec<String> {
    events
        .0
        .lock()
        .unwrap()
        .iter()
        .map(|event| {
            serde_json::to_value(event).unwrap()["event"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect()
}

fn too_many_steps<'a>(
    _ctx: &'a mut AgentContext,
    _observer: &'a AgentObserver,
) -> BoxFuture<'a, Result<Value, EngineError>> {
    Box::pin(async { Err(EngineError::MaxStepsExceeded { limit: 5 }) })
}

#[test]
fn the_step_limit_ends_a_run_with_a_contract_as_a_budget_exceeded_result() {
    let (mut ctx, events) = context();

    let output = block_on(
        AgentRun::new(json!("go"))
            .with_result_contract(2)
            .run(&mut ctx, too_many_steps),
    )
    .unwrap();

    assert_eq!(output["status"], "budget_exceeded");
    assert_eq!(
        output["summary"],
        "Stopped by the runtime: more than 5 node executions – probably an endless loop"
    );
    for field in ["changes", "verification", "criteria_met"] {
        assert_eq!(output[field], json!([]), "{field}");
    }
    assert_eq!(
        names(&events),
        ["agent_starting", "result_checked", "agent_completed"]
    );
    assert_eq!(
        events.0.lock().unwrap()[1],
        AgentEvent::ResultChecked {
            status: Some("budget_exceeded".into()),
            source: ResultSource::Runtime,
            problems: vec![]
        }
    );
}

#[test]
fn without_a_contract_a_step_limit_stays_a_failure() {
    let (mut ctx, events) = context();

    let error = block_on(AgentRun::new(json!("go")).run(&mut ctx, too_many_steps)).unwrap_err();

    assert!(matches!(
        error,
        RunError::Graph(EngineError::MaxStepsExceeded { .. })
    ));
    assert_eq!(names(&events), ["agent_starting", "agent_failed"]);
}

#[test]
fn an_exhausted_budget_stops_with_the_progress_the_runtime_knows() {
    let (ctx, _events) = context();
    let mut ctx = ctx.with_budget(Budget {
        max_prompt_tokens: Some(1),
        ..Budget::default()
    });
    ctx.store(
        "ahornblatt.todo",
        &json!({ "next_id": 3, "tasks": [
            { "id": 1, "title": "read the code", "completed": true },
            { "id": 2, "title": "write the test", "completed": false }
        ] }),
    )
    .unwrap();
    let run = AgentRun::new(json!("go")).with_result_contract(2);

    let output: Value = block_on(run.run(&mut ctx, |ctx, _| {
        ctx.store(
            "ahornblatt.tool_ledger",
            &json!([
                { "id": "a", "tool": "t", "ok": true },
                { "id": "b", "tool": "t", "ok": false },
                { "id": "c", "tool": "t", "ok": true }
            ]),
        )
        .unwrap();
        Box::pin(async {
            Err::<Value, _>(EngineError::Node {
                node: "n".into(),
                source: "budget".into(),
            })
        })
    }))
    .unwrap();

    assert_eq!(output["status"], "budget_exceeded");
    assert!(
        output["summary"].as_str().unwrap().starts_with(
            "Stopped by the runtime: run budget exhausted: the request would have about"
        )
    );
    assert_eq!(output["open_issues"], json!(["write the test"]));
    assert_eq!(
        output["progress"],
        json!([
            "2 tool calls ended without error",
            "completed: read the code",
            "open: write the test"
        ])
    );
}

#[test]
fn another_failure_stays_a_failure_even_with_a_contract() {
    let (mut ctx, events) = context();

    let error = block_on(AgentRun::new(json!("go")).with_result_contract(2).run(
        &mut ctx,
        |_, _| {
            Box::pin(async {
                Err::<Value, _>(EngineError::Node {
                    node: "n".into(),
                    source: "boom".into(),
                })
            })
        },
    ))
    .unwrap_err();

    assert!(error.to_string().contains("boom"));
    assert_eq!(names(&events), ["agent_starting", "agent_failed"]);
}

/// A typed result whose spec lists every field as required, `escalation` included.
#[derive(serde::Serialize, serde::Deserialize)]
struct StrictResult {
    status: String,
    summary: String,
    changes: Vec<String>,
    verification: Vec<String>,
    verification_calls: Vec<String>,
    criteria_met: Vec<i64>,
    open_issues: Vec<String>,
    escalation: String,
}

#[test]
fn the_runtime_result_fills_every_required_field_of_a_typed_result() {
    let (mut ctx, _events) = context();

    let output: StrictResult = block_on(
        AgentRun::new(json!("go"))
            .with_result_contract(2)
            .run(&mut ctx, |_, _| {
                Box::pin(async { Err(EngineError::MaxStepsExceeded { limit: 5 }) })
            }),
    )
    .unwrap();

    assert_eq!(output.status, "budget_exceeded");
    assert_eq!(output.escalation, "");
}
