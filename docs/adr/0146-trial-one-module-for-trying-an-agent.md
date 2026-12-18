# ADR-0146: Trial – one module for trying an agent, in the studio or in the cluster

- **Status:** Accepted (owner, 2026-12-08: architecture review candidate 1, questions Q1–Q8 decided below)
- **Date:** 2026-12-08
- **Related:** ADR-0126 (ahornblatt studio), ADR-0136 stage 3 (test call, F14.37), ADR-0140 (light shell), ADR-0144 (runs as the signed-in person, `test_deployed`), ADR-0145 (request id, 424, one error line). Feature F14.68.

## Context
"Try my agent" has two places today and two implementations of the same question – send an input, wait, report the answer:

| Path | What it does | Where |
|---|---|---|
| Assistant tool `run_test` | `Runs::start_for`, then polls `Run::subscribe` with **its own 180 s** deadline, stops a chat run that went `Idle`, picks the last `RunEvent::Output` itself, builds `Note::TestResult` by hand | `src/mcp_tools/light.rs:297-381`, `src/runs.rs:823` (`start_for`), `:1060` (`stop_run`) |
| Assistant tool `test_deployed` | serialises a JSON body to bytes, calls the **HTTP handler** `test_call::test_call` in-process, reads the `axum` response body with **another 180 s**, re-parses the SSE with `SseParser`, flattens `ApiError` to `code: message`, builds `Note::TestResult` by hand (no cost, no missing variable) | `src/mcp_tools/light.rs:385-430` |
| Approval of `test_deployed` | repeats the cheap refusals (target, sign-in) before the question | `src/mcp_tools.rs:1201-1215` |
| Route `POST …/harnesses/{path}/test-call` | parses `TestCallBody`, resolves target and endpoint, port-forward, `send`, relays SSE with masking; no overall limit | `src/test_call.rs:212-318` (`run_test_call`), `:320` (`send`), `:347` (`Relay`), dispatched at `src/api.rs:1610` |

The interface of the cluster path is an HTTP response, so the tool depends on wire details (body bytes, SSE framing, the 4 MiB cap); timeout, answer extraction, error shape and cost live in three places. Nothing tests the 180 s limits.

## Decision (owner's answers)
- **Q1 – backend first.** The UI (`TestCard.tsx`, `TestCallBox.tsx`, `testCallStore.ts`) does not change in this ADR.
- **Q2 – name "Trial".** A Trial is one try of an agent: an input, a **place** (in the studio, or deployed in the cluster) and optionally the signed-in person; it yields events and **one** result. Both terms are in `GLOSSARY.md`.
- **Q3 – two thin tools.** `run_test` and `test_deployed` stay as assistant tools; both are thin entries over Trial. Only the cluster place needs the approval card.
- **Q4 – routes and OpenAPI unchanged.** `POST …/test-call` keeps its body, its status codes and its SSE events and uses Trial inside. `POST …/runs` keeps its contract too; see D6 for what "inside" means there.
- **Q5 – one result shape** for both places: answer, ok or an error with code, missing variable, cost (when known), duration, request id. What a place cannot know stays empty.
- **Q6 – one 180 s limit**, in the module.
- **Q7 – tests at the Trial interface** replace duplicates of both paths (deleting old tests is allowed; a `push-guard` exit 3 is shown to the owner).
- **Q8 – recorded here.**

### D1 The module and its interface
New module `crates/apps/ahornblatt-studio/src/trial.rs` with the adapters in `src/trial/studio.rs` and `src/trial/cluster.rs` (`mod trial;` in `lib.rs`, crate-private).

```rust
/// Where the agent runs.
pub(crate) enum Place {
    /// A run of the harness's spec in the studio, with the workspace's run variables (`Runs::start_for`).
    Studio,
    /// The deployed agent, over the port-forward test call.
    Cluster { person: Person },
}

/// Whom the deployed agent acts for (only the cluster knows a person).
pub(crate) enum Person { Nobody, User(String), SignedIn }

pub(crate) struct TrialRequest {
    pub workspace_id: String,
    pub workspace: Workspace,
    /// The harness file; the studio place runs its spec.
    pub harness: String,
    /// Text, or JSON of the spec's input type.
    pub input: Value,
    pub place: Place,
    /// `"assistant"` or `"test_call"`: the history origin of a studio run.
    pub origin: &'static str,
}

/// What the agent emits while it runs, in the vocabulary of `/run/stream` (already masked/redacted).
pub(crate) enum TrialEvent {
    /// `agent`, `text`, `approval`, … – relayed as is.
    Agent { name: String, data: Value },
    /// The answer (the last one wins).
    Output(Value),
    /// The trial failed; it ends the events.
    Failed(TrialError),
    /// Usage, when the place knows it (studio: at the end).
    Usage { cost: Option<f64>, tokens: Option<u64> },
}

pub(crate) struct TrialError {
    pub code: &'static str,          // see D3
    pub message: String,             // masked
    pub missing_variable: Option<String>,
}

/// The one result (Q5).
pub(crate) struct TrialResult {
    pub answer: Option<String>,      // a JSON output is its compact text
    pub error: Option<TrialError>,   // None = ok
    pub cost: Option<f64>,           // studio only, with a price table
    pub tokens: Option<u64>,         // studio only
    pub duration_ms: u64,
    pub request_id: String,
}
impl TrialResult {
    pub fn ok(&self) -> bool;
    /// The light chat's test card; the one place that builds `Note::TestResult` (`src/mcp_tools.rs:74`).
    pub fn note(&self, harness: &str, input: &str) -> Note;
}

/// A running trial: its events, then its result.
pub(crate) struct Trial { /* events: BoxStream<'static, TrialEvent>, started, request_id, … */ }
impl Trial {
    /// The next event; `None` after the last. The 180 s limit applies here.
    pub async fn next(&mut self) -> Option<TrialEvent>;
    /// Reads the rest and folds everything into the result.
    pub async fn finish(self) -> TrialResult;
}

/// **The one entry.** Refusals before anything runs are an `ApiError` with today's status and code,
/// so the route answers exactly as before; everything after the start is a `TrialEvent`.
pub(crate) async fn start(state: &AppState, request: TrialRequest) -> Result<Trial, ApiError>;

/// The cheap refusals of `start` without running anything (unsaved spec, `not_signed_in`, no target):
/// what the approval of `test_deployed` checks before it asks (`src/mcp_tools.rs:1201`).
pub(crate) async fn check(state: &AppState, request: &TrialRequest) -> Result<(), ApiError>;

/// The one limit (Q6).
pub(crate) const TRIAL_LIMIT: Duration = Duration::from_secs(180);
```

`check` is a strict subset of `start` (`start` calls it first), so it adds no rule of its own.

### D2 The seam and its two adapters
Inside the module the place is a seam with one trait; the module's own logic (limit, fold, request id, the log line) is written once against it:

```rust
/// No `async-trait` in this crate: a boxed future, as `PortForwarder` does.
pub(crate) trait PlaceAdapter: Send + Sync {
    /// Starts the agent. Dropping the stream must stop it (no run or connection outlives the trial).
    fn open<'a>(&'a self, request: &'a TrialRequest)
        -> BoxFuture<'a, Result<BoxStream<'static, TrialEvent>, ApiError>>;
}
pub(crate) async fn start_with(adapter: &dyn PlaceAdapter, request: TrialRequest, limit: Duration) -> Result<Trial, ApiError>;
```
`start` picks the adapter by `Place` and calls `start_with(…, TRIAL_LIMIT)`; tests call `start_with` with a fake adapter and a short limit.

- **Studio adapter** (`trial/studio.rs`): the code of `run_test` today. Refuses `unsaved_changes` (409; the check of `light.rs:301-305`, so a test always runs the saved file), resolves the spec of the harness (`target_agent`), calls `Runs::start_for(…, state.studio_registry(id)?, request.origin)`, maps `RunEvent`s to `TrialEvent`s (`Output` → `Output`, an error → `Failed` with `missing_variable` from `RunInfo`, every other event → `Agent { name: RunEvent::name(), data }`), ends the stream when the run is closed **or `Idle`** (a chat agent waits after its answer), then emits `Usage` from `RunInfo::usage`. A guard on the stream calls `Runs::stop_run` on drop. Redaction of run variables stays in `Runs` (`start_for`).
- **Cluster adapter** (`trial/cluster.rs`): the internals of `test_call.rs`, not its handler. `run_test_call` (`test_call.rs:212`) is split at the `Sse::new` line: everything before it (person and `user`, `target_with`, `endpoint`/`endpoint_without_token`, `CONNECT_TIMEOUT` port-forward over `state.port_forwarder`, `send`, the `agent_refused` explanation and hint) becomes `cluster::open`, which returns the `Relay` as a `BoxStream<TrialEvent>` (`Relay::next` yields parsed `SseEvent`s, masked; `output` → `Output`, `error` → `Failed { code: "agent_error" }`, a broken connection → `Failed { code: "connection_ended" }`, the rest → `Agent`). `ByteStream`, `PortForwarder`, `default_forwarder`, `SseParser`, `send`, `Relay`, `masked` and `explanation` move to `trial/cluster.rs`; `StudioConfig::with_port_forwarder` (`lib.rs:289`) keeps its signature (re-export from `test_call` or a path change in `lib.rs`). Dropping the stream drops `AbortOnDrop`, which ends the connection.

### D3 Limit, error codes, request id
- **Limit:** `Trial::next` waits with `tokio::time::timeout_at(started + limit, …)`. On expiry it drops the adapter stream (which stops the run or closes the connection) and yields `Failed { code: "agent_timeout", message: "the agent did not finish within 3 minutes" }`. The per-step `CONNECT_TIMEOUT` (20 s) of the cluster adapter stays: it is about reaching the pod, not the trial.
- **Error codes** of `TrialError` (after the start): `agent_timeout`, `run_failed` (studio; the run's `error` as message), `missing_variable` (studio; also `missing_variable` set), `agent_error` (cluster; the agent's `error` event), `connection_ended` (cluster). Refusals before the start stay `ApiError` codes as documented on the route (`user_with_signed_in`, `not_signed_in`, `no_kubeconfig`, `not_found`, `secret_not_found`, `no_openbao_token`, `not_prepared`, `owned_elsewhere`, `no_ready_pod`, `invalid_harness`, `port_forward_failed`, `agent_refused`, `cluster_unreachable`, `secret_failed`) plus `unsaved_changes` (studio). A tool turns a refusal into a failed result (`TrialError { code: e.code, message: e.message }`) so the card and the tool answer look the same either way.
- **Request id:** `error.rs` gets `pub(crate) fn request_id() -> String`: the `REQUEST_ID` task-local (`error.rs:110`) inside an API request, else `new_request_id()` (`error.rs:154`). `start_with` takes it once; it is `TrialResult::request_id`. A failed trial writes **one** log line (`log::log_line`, event `trial_failed`: place, harness path, code, masked message, request id) – the middleware logs only refusals (status ≥ 400), and a failure inside a `200` event stream or inside a tool was not logged at all so far (ADR-0145 D2 asks for one line per failure).

### D4 The callers become thin
- **`run_test`** (`light.rs:297`): `required(input)` → `trial::start(Place::Studio, origin "assistant")` → `finish()` → `self.note(result.note(&harness, &input))` → JSON `{ ok, answer, error, code, missing_variable, duration_ms, cost, tokens, request_id }` (the fields of today plus `code` and `request_id`).
- **`test_deployed`** (`light.rs:385`): the same with `Place::Cluster { person: SignedIn | Nobody }`; no body bytes, no `axum::body::to_bytes`, no `SseParser`. Its approval (`mcp_tools.rs:1201`) calls `trial::check` instead of `pause_api::target` and `entra.access_token` by hand.
- **Route `…/test-call`** (`test_call::test_call`, still the `utoipa::path` of today): `parse_body::<TestCallBody>` and the `user`/`as_signed_in` rule stay here (they belong to the HTTP body), then `trial::start(Place::Cluster { person })` and `Sse::new` over `Trial::next` mapped back to `event: <name>` / `data` (`Agent` → its name, `Output` → `output`, `Failed` → `error` with the message as a JSON string, as `Relay` writes today; `Usage` is not sent). New for the route: the 180 s limit (an `error` event `the agent did not finish within 3 minutes`) – the UI already shows an `error` event.
- `Note::TestResult` (`mcp_tools.rs:74`, `assistant.rs:193`) keeps its fields (Q1); only `TrialResult::note` builds it. `error` in the note stays the message.

### D5 Tests at the Trial interface
New, in `src/trial.rs` (`#[cfg(test)]`, fake `PlaceAdapter` from a `Vec<TrialEvent>` or a pending stream, `tokio::time::pause`):
1. the last `Output` is the answer, a JSON output is its text, `ok` without `Failed`;
2. `Failed` ends the events and becomes `error` with code and missing variable;
3. `Usage` fills cost and tokens; a place without it leaves them empty;
4. after the limit the result is `agent_timeout` **and the adapter stream was dropped** (a flag the fake sets in `Drop`);
5. a refusal of `open` is the `ApiError` of `start_with`, nothing runs;
6. the request id is the task-local inside a request and a fresh `r-…` outside; a failed trial writes one `trial_failed` line (`StudioConfig::with_log_sink` or the sink directly);
7. `TrialResult::note` fills every field of `Note::TestResult`.

Adapter tests keep their real stand-ins: the studio adapter through `run_test` with the model stand-in (`tests/light_run_test.rs`), the cluster adapter through the unchanged route with the fake port-forwarder (`tests/test_call.rs`).

Redundant after D5 – delete or rewrite:
- `tests/light_run_test.rs::a_test_card_of_a_run_that_lacks_a_variable_names_it` – delete (D5 cases 2 and 7; the studio adapter's missing variable stays covered by `a_run_that_cannot_load_for_a_missing_variable_names_it` on `Runs`, which the adapter reads).
- `tests/light_test_deployed.rs::after_a_yes_the_test_call_of_the_route_runs_and_its_error_code_comes_back` – rewrite to "after a yes the agent is reached and its answer is the card" (fake forwarder answering `output`): the refusal-code part is D5 case 5, the tool's own job is the approval.
- Stay: `light_run_test.rs` 169 (redaction and history end to end), 240 (cost per run), 273, 288, 349 (run panel, `Runs`); `light_test_deployed.rs` 135 and 188 (approval, `check`); all of `tests/test_call.rs` (the HTTP contract of the route, Q4) and the `SseParser` unit tests (they move with it); `tests/runs.rs`.

### D6 `POST …/runs` and the run panel
The run panel's run is a conversation (chat turns, attachments, approvals, `conversation`, budgets, `run_id` for later routes), not a Trial with one result. Its route (`run_api.rs:82`) keeps calling `Runs`; the Trial's studio adapter shares `Runs` (`start_for`) with it, so a run and a trial run the same code. Making the panel a Trial would put conversation features into the Trial interface; that is out of this ADR (it would be its own decision).

## Consequences
- Locality: limit, answer extraction, error shape, cost and the test card in one module; `light.rs` loses about 110 lines, `test_call.rs` becomes the HTTP edge (body, OpenAPI, SSE mapping).
- Leverage: three callers over one interface; a third place (e.g. a run as the signed-in person in the studio, F14.56) is a third adapter.
- The route gets the 180 s limit it never had; a longer agent is cut (an `error` event). Raise `TRIAL_LIMIT` if that bites; there is one place now.
- Failures inside a stream are logged for the first time (`trial_failed`).

## Commit plan (each: `cargo fmt --all`, `cargo xtask check --affected`; about 11 commits)
1. `trial.rs`: types, `start_with` with a fake adapter, the fold (D5 1–3).
2. The limit and the drop (D5 4) and refusals (D5 5).
3. `error::request_id`, `TrialResult::request_id`, the `trial_failed` line (D5 6).
4. `TrialResult::note` (D5 7).
5. Studio adapter; `run_test` over `trial::start`; delete `a_test_card_of_a_run_that_lacks_a_variable_names_it`.
6. Move `ByteStream`/`PortForwarder`/`SseParser`/`send`/`Relay` to `trial/cluster.rs` (refactor, no behaviour change; `tests/test_call.rs` green).
7. Cluster adapter (`cluster::open`); route `…/test-call` over `trial::start` (`tests/test_call.rs` green; the OpenAPI document does not change).
8. `test_deployed` over `trial::start`; approval over `trial::check`; rewrite `after_a_yes…`.
9. `AGENTS.md` of the studio crate (a Trial line), developer guide where it names the test paths, F14.68 done.

Steps 1–4 may be fewer commits if the tests are small; push-guard will report the deleted test (exit 3) for the owner.

## Implementation notes (2026-12-08)
Implemented as planned, in 7 commits (stages 1-2, 3-4, 5, 6, 7, 8, 9 as one each). Deviations:
- `start_with` takes the log sink as a fourth argument; `AppState` got `log_sink` (set from `StudioConfig::with_log_sink`).
- `Usage` is emitted before `Failed` by the studio adapter, so a failed run keeps its cost.
- A run error event is not mapped; the run's end says it (code `missing_variable` or `run_failed`).
- `check` is not called by `start` for the cluster place (it would connect to the cluster a second time); `start` does the studio's unsaved check through the same function.
- `TrialResult::tool_answer` builds the JSON of both tools; `trial::run` is `start` plus `finish` with a refusal as a failed result. A refusal of `run_test` or `test_deployed` is now a failed test card, no longer a tool error.
- The route relays agent events as parsed JSON (key order may differ from the agent's bytes); an agent `error` event's data is relayed as its message text.
- Tests: deleted `light_run_test.rs::a_test_card_of_a_run_that_lacks_a_variable_names_it`; rewritten `light_test_deployed.rs::after_a_yes_…` to `after_a_yes_the_agent_is_reached_and_its_answer_is_the_card`; new `trial.rs` unit tests and one vitest for the limit's error event.
