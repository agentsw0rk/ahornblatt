//! The agent span of a run with a definition (ADR-0143 D9, F13.21).

use ahornblatt_agents::events::{AgentEvent, DefinitionInfo, Feature, ResultSource};
use ahornblatt_otel::OtelFeature;
use opentelemetry::global::BoxedTracer;
use opentelemetry::trace::TracerProvider;
use opentelemetry_sdk::trace::{InMemorySpanExporter, SdkTracerProvider, SpanData};
use serde_json::json;

fn run(events: &[AgentEvent]) -> SpanData {
    let exporter = InMemorySpanExporter::default();
    let provider = SdkTracerProvider::builder()
        .with_simple_exporter(exporter.clone())
        .build();
    let feature = OtelFeature::new(BoxedTracer::new(Box::new(provider.tracer("test"))), "flow");
    for event in events {
        feature.on_event(event);
    }
    let spans = exporter.get_finished_spans().unwrap();
    spans
        .into_iter()
        .find(|span| span.name == "invoke_agent flow")
        .expect("agent span")
}

fn attribute(span: &SpanData, key: &str) -> Option<String> {
    span.attributes
        .iter()
        .find(|attribute| attribute.key.as_str() == key)
        .map(|attribute| attribute.value.to_string())
}

fn starting(definition: Option<DefinitionInfo>) -> AgentEvent {
    AgentEvent::AgentStarting {
        input: json!("Hello"),
        caller: None,
        trace_parent: None,
        on_behalf_of: None,
        definition,
        worker: None,
    }
}

fn completed() -> AgentEvent {
    AgentEvent::AgentCompleted {
        output: json!("Hi"),
        usage: None,
        cost: None,
    }
}

#[test]
fn the_agent_span_names_the_definition() {
    let agent = run(&[
        starting(Some(DefinitionInfo {
            id: "developer".into(),
            version: "1.2.0".into(),
            sha256: "abc123".into(),
        })),
        completed(),
    ]);

    assert_eq!(
        attribute(&agent, "ahornblatt.definition.id").as_deref(),
        Some("developer")
    );
    assert_eq!(
        attribute(&agent, "ahornblatt.definition.version").as_deref(),
        Some("1.2.0")
    );
    assert_eq!(
        attribute(&agent, "ahornblatt.definition.sha256").as_deref(),
        Some("abc123")
    );
}

#[test]
fn the_agent_span_ends_with_the_status_of_the_last_valid_result() {
    let agent = run(&[
        starting(None),
        AgentEvent::ResultChecked {
            status: Some("completed".into()),
            source: ResultSource::Model,
            problems: vec!["/criteria_met: criterion 2 is not met".into()],
        },
        AgentEvent::ResultChecked {
            status: Some("budget_exceeded".into()),
            source: ResultSource::Runtime,
            problems: vec![],
        },
        completed(),
    ]);

    assert_eq!(
        attribute(&agent, "ahornblatt.result.status").as_deref(),
        Some("budget_exceeded"),
        "a rejected result does not count"
    );
}

#[test]
fn a_run_without_a_definition_or_checked_result_has_neither_attribute() {
    let agent = run(&[starting(None), completed()]);

    assert_eq!(attribute(&agent, "ahornblatt.result.status"), None);
    assert_eq!(attribute(&agent, "ahornblatt.definition.id"), None);
}

#[test]
fn a_failed_run_has_no_result_status() {
    let agent = run(&[
        starting(None),
        AgentEvent::ResultChecked {
            status: Some("completed".into()),
            source: ResultSource::Model,
            problems: vec![],
        },
        AgentEvent::AgentFailed {
            error: "boom".into(),
            usage: None,
            cost: None,
        },
    ]);

    assert_eq!(attribute(&agent, "ahornblatt.result.status"), None);
}
