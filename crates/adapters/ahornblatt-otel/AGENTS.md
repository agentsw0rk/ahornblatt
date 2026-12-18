# ahornblatt-otel

**Layer:** `adapters` · **Status:** `gen_ai.response.model` from `llm_call_completed.model` (ADR-0094); `llm_fallback` as a span event on the open LLM call (`ahornblatt.fallback.from`/`.to`, `error.message`; ADR-0088); `OtelFeature::new(BoxedTracer, agent_name)` is a `Feature`: `invoke_agent <name>` → `node <path>` → `chat <model>` / `execute_tool <name>` (GenAI attributes `gen_ai.operation.name`, `gen_ai.agent.name`, `gen_ai.provider.name`, `gen_ai.request.model`, `gen_ai.tool.name`, `gen_ai.tool.call.id`; `ahornblatt.node.path`, `ahornblatt.tools`); errors as span status (tool results with "Error:"); costs as `ahornblatt.cost` on the chat and agent spans (ADR-0071); token usage on the chat span and as a sum on the `invoke_agent` span (`gen_ai.usage.input_tokens`, `.output_tokens`, `.cache_read.input_tokens`, `.cache_creation.input_tokens`; ADR-0067); planner events and automatic memory (`memory_recalled`/`memory_remembered` with `ahornblatt.memory.facts`, `memory_failed`; ADR-0069; `knowledge_injected` with `ahornblatt.knowledge.sections`, `knowledge_failed`; ADR-0113) as span events; moderations as `moderate <model>` under the node (`gen_ai.operation.name = moderation`, provider, model, `ahornblatt.moderation.harmful`/`.categories`, usage and `ahornblatt.cost` as for `chat`, errors as status; the moderated text is never recorded, not even with `with_content`; ADR-0066); decisions as `decide <node>` under the node (`ahornblatt.decision.node`/`.answer`/`.probability`/`.confidence`/`.model`; errors as status; the LLM call of a model-based decider is nested in it; the state is never recorded; ADR-0100); `with_content(true)` records responses, tool arguments/results, and plans. The end of an agent closes all open spans.

## Purpose
OpenTelemetry tracing for agent runs (E06 F06.9, F06.10).

## Features / ADRs
E06 F06.9–F06.11, ADR-0049, ADR-0066, ADR-0100, ADR-0067, ADR-0069, ADR-0071

## Allowed dependencies
- ahornblatt crates: ahornblatt-agents, ahornblatt-prompt
- External: opentelemetry (API, trace), opentelemetry_sdk (only `propagation::TraceContextPropagator` for the W3C headers, ADR-0123), serde_json; dev: opentelemetry_sdk (testing)

Other dependencies only after checking against [ADR-0016](../../../docs/adr/0016-layered-architecture.md).

## Invariants
- The application sets up the exporter and SDK (facade `ahornblatt::otel`); this crate uses the SDK only for the W3C `TraceContextPropagator` (nowhere else in the workspace, ADR-0123).
- `Feature::trace_headers(call)` gives `traceparent`/`tracestate` of the open tool call span `call` (or of the innermost open node or the agent) for calls out of the run (A2A, MCP).
- Content only with `with_content(true)`.
- LLM calls have no ID; they are attributed to the most recently started open call (imprecise in parallel branches).

## Tests
- Against the SDK's `InMemorySpanExporter` with a fixed event sequence.

## Working on this crate
- TDD: one test case per cycle, test + implementation + docs in one commit.
- `cargo test -p ahornblatt-otel`; before the commit `cargo fmt --all` and `cargo xtask check --affected`; before a push `cargo xtask check --full`.
- Update this file when purpose, API, dependencies, or invariants change.

`agent_starting.on_behalf_of` (ADR-0111) becomes `ahornblatt.on_behalf_of.oid`, `.name`, `.upn`, `ahornblatt.txn` and, for a grant run, `ahornblatt.grant` on the `invoke_agent` span; the Txn-Token itself never reaches the feature.

`result_checked` (ADR-0143 D6) becomes a span event on the innermost open span with `ahornblatt.result.status`, `.source` (`model`/`runtime`) and `.problems` (the number); the `invoke_agent` span of a run that completes gets `ahornblatt.result.status` = the status of the last valid (no problems) check (ADR-0143 D9, stage 4; a failed run has none), and `agent_starting.definition` becomes `ahornblatt.definition.id`, `.version` and `.sha256` on it. Test `tests/definition_span.rs`.

Worker tasks (ADR-0142 stage 2, F09.13): the `invoke_agent` span gets `worker.task_id`, `worker.envelope` and `worker.spec_sha256` from `agent_starting.worker`; the caller's `traceparent` is continued as for every run. Test `events_and_spans_carry_the_task_the_envelope_the_spec_hash_and_the_callers_trace` in `ahornblatt-server/tests/worker.rs`.
