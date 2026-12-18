//! Export of the agent spans via OTLP/HTTP (ADR-0049).
//!
//! Without an explicit endpoint, the standard OpenTelemetry variables apply:
//! `OTEL_EXPORTER_OTLP_ENDPOINT` or `OTEL_EXPORTER_OTLP_TRACES_ENDPOINT`,
//! `OTEL_EXPORTER_OTLP_HEADERS` (e.g. for Langfuse or Datadog) and `OTEL_SERVICE_NAME`
//! (default `ahornblatt`).

use std::sync::Arc;

use ahornblatt_agents::events::Feature;
use ahornblatt_otel::OtelFeature;
use opentelemetry::global::BoxedTracer;
use opentelemetry::trace::TracerProvider;
use opentelemetry_otlp::{SpanExporter, WithExportConfig};
use opentelemetry_sdk::Resource;
use opentelemetry_sdk::trace::SdkTracerProvider;

use crate::config::{ProcessEnv, TelemetryConfig};

/// Configured export; `shutdown` sends spans still pending. Clones share the same export.
#[derive(Clone)]
pub struct OtelTracing {
    provider: SdkTracerProvider,
}

impl OtelTracing {
    /// Sets up the export, to `endpoint` (base URL, `/v1/traces` is appended) or according to
    /// the standard variables.
    pub fn init(endpoint: Option<&str>) -> Result<Self, String> {
        Self::init_with(endpoint, &TelemetryConfig::from_env(&ProcessEnv))
    }

    /// Like [`init`](Self::init) with the service name from `config`. The endpoint variables
    /// (`OTEL_EXPORTER_OTLP_*`) are read by the OpenTelemetry SDK from the process environment.
    pub fn init_with(endpoint: Option<&str>, config: &TelemetryConfig) -> Result<Self, String> {
        let mut exporter = SpanExporter::builder().with_http();
        if let Some(endpoint) = endpoint {
            exporter =
                exporter.with_endpoint(format!("{}/v1/traces", endpoint.trim_end_matches('/')));
        }
        let exporter = exporter
            .build()
            .map_err(|error| format!("OpenTelemetry export: {error}"))?;
        let service = config.service_name();
        let provider = SdkTracerProvider::builder()
            .with_batch_exporter(exporter)
            .with_resource(Resource::builder().with_service_name(service).build())
            .build();
        Ok(Self { provider })
    }

    /// Wraps a ready provider (tests with an in-memory exporter).
    pub fn from_provider(provider: SdkTracerProvider) -> Self {
        Self { provider }
    }

    /// One finished span of an HTTP server request (ADR-0145 D5/F14.61): `name`, the time it took
    /// and plain text attributes; `error` marks it as failed. No content is ever put into it.
    pub fn record_request(
        &self,
        name: &str,
        started: std::time::SystemTime,
        attributes: Vec<(&'static str, String)>,
        error: bool,
    ) {
        use opentelemetry::trace::{Span, SpanKind, Status, Tracer};
        use opentelemetry::{KeyValue, Value};
        let tracer = self.provider.tracer("ahornblatt");
        let mut span = tracer
            .span_builder(name.to_owned())
            .with_kind(SpanKind::Server)
            .with_start_time(started)
            .with_attributes(
                attributes
                    .into_iter()
                    .map(|(key, value)| KeyValue::new(key, Value::from(value))),
            )
            .start(&tracer);
        if error {
            span.set_status(Status::error("request failed"));
        }
        span.end();
    }

    /// Feature for the agent `agent_name`; `content` also records contents.
    pub fn feature(&self, agent_name: &str, content: bool) -> Arc<dyn Feature> {
        let tracer = BoxedTracer::new(Box::new(self.provider.tracer("ahornblatt")));
        Arc::new(OtelFeature::new(tracer, agent_name).with_content(content))
    }

    /// Sends pending spans and ends the export; blocks (do not call in an async context).
    pub fn shutdown(self) -> Result<(), String> {
        self.provider
            .shutdown()
            .map_err(|error| format!("OpenTelemetry export: {error}"))
    }
}
