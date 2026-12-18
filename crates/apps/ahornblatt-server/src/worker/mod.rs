//! Worker agents (ADR-0142, stage 2, F09.13): a service whose spec arrives with every task.
//!
//! A [`Worker`] holds the envelope the operator wrote and runs each task in a fresh session
//! inside it: the task's spec is checked by `ahornblatt_spec::admit`, loaded from memory by the
//! host, run with a fresh `AgentContext` and tool shelf in an own temporary directory, and all of
//! it is thrown away afterwards. The HTTP side (`/run`, `/run/stream`, A2A) is in [`http`]; the
//! task pipeline is here, so tests and other front ends use the same code.

mod audit;
pub mod http;
mod masking;
mod packages;

pub use packages::Releases;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use ahornblatt_agents::FrameSink;
use ahornblatt_agents::events::{AgentEvent, Feature, TraceParent};
use ahornblatt_agents::memory::{ChatHistoryStore, MemoryChatHistoryStore};
use ahornblatt_host::config::Env;
use ahornblatt_host::loader::AgentLoader;
use ahornblatt_interpreter::RunExtras;
use ahornblatt_prompt::{Message, Usage};
use ahornblatt_spec::{
    AgentSpec, AgentSpecExt as _, LimitsSpec, Violation, WorkerEnvelope, admit, json_sha256,
};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::RequestAttachment;
use crate::auth::Delegated;
pub use audit::AuditSink;
use audit::{Audit, AuditRecord};
use masking::Masker;

/// The code of the error for a task that names a `contextId` (ADR-0142 D7).
pub const NO_CONTEXT: &str = "worker_tasks_have_no_context";

/// How a worker is set up.
pub struct WorkerOptions {
    /// Name of the envelope: a task that names an envelope must name this one (a pool is stage 3).
    pub name: String,
    /// The bounds of every task; its `check()` must report nothing.
    pub envelope: WorkerEnvelope,
    /// Loader for the task specs: it carries the environment (providers, credentials), tool
    /// builder, prices and the features every run reports to.
    pub loader: AgentLoader,
    /// The environment the credentials of the envelope are read from (to mask their values).
    pub env: Arc<dyn Env>,
    /// Parent of the temporary directories of the tasks.
    pub work_dir: PathBuf,
    /// Where the audit line of every task goes.
    pub audit: AuditSink,
    /// Files of the operator that every task directory gets a copy of: the lockfile of the
    /// envelope's tool packages and the tool policy (`ahornblatt.lock`, `ahornblatt.toml`), so
    /// the task's own resolution is `--locked` against them. Never a file of the task.
    pub carried: Vec<PathBuf>,
    /// What resolves the per-task packages of the envelope's `package_catalogs` (stage 4);
    /// without it a task that uses one fails with `package_unavailable`.
    pub releases: Option<Releases>,
}

/// The body of a task (A2A `data` part or `POST /run`, ADR-0142 "Task format").
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskBody {
    /// The envelope the task is for; may be left out.
    #[serde(default)]
    envelope: Option<String>,
    /// The agent spec to run.
    spec: Value,
    /// The input of the run: text or JSON, as the spec's input type needs.
    input: Value,
    /// What the caller brings: history and files.
    #[serde(default)]
    context: TaskContext,
    /// Limits of this task; the envelope's limits win where they are lower.
    #[serde(default)]
    limits: Option<TaskLimits>,
    /// Always refused (D7); read only to answer with a clear error.
    #[serde(
        default,
        rename = "contextId",
        alias = "context_id",
        alias = "conversation_id"
    )]
    context_id: Option<Value>,
}

/// The `context` of a task.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct TaskContext {
    /// The history before the input (ADR-0142 D7: the only source of history).
    #[serde(default)]
    messages: Vec<Message>,
    /// Attachments of the input (ADR-0081).
    #[serde(default)]
    files: Vec<RequestAttachment>,
}

/// The limits of a task body.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct TaskLimits {
    max_steps: Option<usize>,
    max_tool_calls: Option<u64>,
    max_tokens: Option<u64>,
    max_cost: Option<f64>,
    max_prompt_tokens: Option<u64>,
    /// Wall clock of the task in seconds.
    max_duration_s: Option<u64>,
}

/// Who sent the task and how the run is told about it.
#[derive(Default, Clone)]
pub struct Origin {
    /// ID of the task = run ID = A2A task ID.
    pub task_id: String,
    /// The caller as it appears in the audit line: SPIFFE ID, user or `service`/`anonymous`.
    pub caller: String,
    /// The SPIFFE ID of the calling workload, reported as `caller` in the run's events.
    pub spiffe: Option<String>,
    /// The user of a user token (or a mapped caller).
    pub user: Option<String>,
    /// Trace context of the caller (ADR-0123).
    pub trace_parent: Option<TraceParent>,
    /// The person the task acts for (ADR-0111).
    pub(crate) delegated: Option<Delegated>,
}

impl Origin {
    /// An origin without a workload identity, user, trace or delegation.
    pub fn new(task_id: impl Into<String>, caller: impl Into<String>) -> Self {
        Self {
            task_id: task_id.into(),
            caller: caller.into(),
            ..Self::default()
        }
    }
}

/// What watches a running task.
#[derive(Default, Clone)]
pub struct Live {
    /// Gets every event of the run (before masking: the receiver masks with [`Worker::mask`]).
    pub feature: Option<Arc<dyn Feature>>,
    /// Gets the stream frames (text deltas) of the run.
    pub frame_sink: Option<FrameSink>,
}

/// Why a task did not produce a result.
#[derive(Debug, Clone, PartialEq)]
pub enum TaskFailure {
    /// The task is malformed or not for this worker (HTTP 400 / A2A -32602).
    Refused { code: &'static str, message: String },
    /// The spec is not inside the envelope (HTTP 422); nothing ran.
    Violations(Vec<Violation>),
    /// No free slot and the queue is full (HTTP 503 with `Retry-After`).
    Busy { retry_after_s: u64 },
    /// The wall clock ran out (HTTP 504); the run was stopped and cleaned up.
    TimedOut { seconds: u64 },
    /// A per-task package could not be provided: not fetched, not verified, not compiled or
    /// outside the envelope (HTTP 502, A2A failed). The pod is fine; the task failed.
    PackageUnavailable(String),
    /// The run failed (HTTP 500).
    Failed(String),
}

impl TaskFailure {
    /// A short stable code: `refused`'s own code, `admit_refused`, `busy`, `max_duration_exceeded`,
    /// `run_failed`.
    pub fn code(&self) -> &str {
        match self {
            Self::Refused { code, .. } => code,
            Self::Violations(_) => "admit_refused",
            Self::Busy { .. } => "busy",
            Self::TimedOut { .. } => "max_duration_exceeded",
            Self::PackageUnavailable(_) => "package_unavailable",
            Self::Failed(_) => "run_failed",
        }
    }

    /// The error in words.
    pub fn message(&self) -> String {
        match self {
            Self::Refused { message, .. } => message.clone(),
            Self::Violations(violations) => format!(
                "the task spec is outside the envelope ({} violation{})",
                violations.len(),
                if violations.len() == 1 { "" } else { "s" }
            ),
            Self::Busy { .. } => "the worker is busy; try again later".to_owned(),
            Self::TimedOut { seconds } => format!("the task exceeded max_duration_s ({seconds})"),
            Self::PackageUnavailable(error) | Self::Failed(error) => error.clone(),
        }
    }

    /// `{ error, code, violations? }` as `/run` answers.
    pub fn to_json(&self) -> Value {
        let mut body = json!({
            "error": format!("{}: {}", self.code(), self.message()),
            "code": self.code(),
        });
        if let Self::Violations(violations) = self {
            body["violations"] = violations_json(violations);
        }
        body
    }
}

/// The violations as `[ { pointer, message } ]`.
pub fn violations_json(violations: &[Violation]) -> Value {
    Value::Array(
        violations
            .iter()
            .map(|violation| json!({ "pointer": violation.pointer, "message": violation.message }))
            .collect(),
    )
}

/// The end of a task.
#[derive(Debug)]
pub struct TaskReport {
    /// ID of the task.
    pub task_id: String,
    /// The output of the run or why there is none.
    pub result: Result<Value, TaskFailure>,
    /// Token usage of the run, if known.
    pub usage: Option<Usage>,
    /// Cost of the run, if a price table is known.
    pub cost: Option<f64>,
}

/// A task that passed every check and holds a slot; [`Prepared::execute`] runs it.
pub struct Prepared {
    worker: Arc<Worker>,
    origin: Origin,
    audit: Audit,
    spec: AgentSpec,
    body: TaskBody,
    seconds: Option<u64>,
    _permit: OwnedSemaphorePermit,
}

/// The workers of one pod (ADR-0142 D4): a pod serves one envelope, or several named ones (a
/// shared pool). Each worker keeps its own limits, slots and credentials masking; the pool only
/// picks the worker a task is for, by the task's `envelope` (it may be left out when the pool has
/// one worker). A task that names no member, or none while there are several, goes to the first
/// worker, which refuses it in [`Worker::prepare`] before `admit` (`unknown_envelope`,
/// `envelope_required`), so the refusal has an audit line like any other.
pub struct WorkerPool {
    workers: Vec<Arc<Worker>>,
}

impl WorkerPool {
    /// A pool of `workers` (at least one; their names must differ).
    pub fn new(workers: Vec<Arc<Worker>>) -> Result<Arc<Self>, String> {
        if workers.is_empty() {
            return Err("a pool serves at least one envelope".to_owned());
        }
        let names: Vec<String> = workers.iter().map(|w| w.name().to_owned()).collect();
        if let Some(duplicate) = names
            .iter()
            .enumerate()
            .find_map(|(i, name)| names[..i].contains(name).then_some(name))
        {
            return Err(format!("the envelope '{duplicate}' is served twice"));
        }
        for worker in &workers {
            // The same pool may be built twice (the plain and the mTLS router).
            if worker.pool_names.get_or_init(|| names.clone()) != &names {
                return Err(format!(
                    "the worker '{}' belongs to another pool already",
                    worker.name()
                ));
            }
        }
        Ok(Arc::new(Self { workers }))
    }

    /// A pool of one worker.
    pub fn single(worker: Arc<Worker>) -> Arc<Self> {
        Self::new(vec![worker]).expect("one worker is a pool")
    }

    /// The names of the envelopes, in order.
    pub fn names(&self) -> Vec<&str> {
        self.workers.iter().map(|w| w.name()).collect()
    }

    /// The worker the task `body` is for (see the type's text).
    pub fn select(&self, body: &Value) -> &Arc<Worker> {
        body.get("envelope")
            .and_then(Value::as_str)
            .and_then(|name| self.workers.iter().find(|w| w.name() == name))
            .unwrap_or(&self.workers[0])
    }
}

/// A worker: the envelope, the loader and the slots of one pod.
pub struct Worker {
    name: String,
    envelope: WorkerEnvelope,
    loader: AgentLoader,
    masker: Masker,
    work_dir: PathBuf,
    audit: AuditSink,
    carried: Vec<PathBuf>,
    releases: Option<Releases>,
    slots: Arc<Semaphore>,
    waiting: AtomicU32,
    /// The names of all envelopes of the pool this worker belongs to (set by [`WorkerPool::new`]).
    pool_names: std::sync::OnceLock<Vec<String>>,
}

impl Worker {
    /// A worker for `options`; an envelope with problems is an error naming each.
    pub fn new(options: WorkerOptions) -> Result<Arc<Self>, String> {
        let problems = options.envelope.check();
        if !problems.is_empty() {
            return Err(problems
                .iter()
                .map(|problem| format!("{}: {}", problem.pointer, problem.message))
                .collect::<Vec<_>>()
                .join("\n"));
        }
        std::fs::create_dir_all(&options.work_dir)
            .map_err(|error| format!("{}: {error}", options.work_dir.display()))?;
        let masker = Masker::new(
            options
                .envelope
                .credentials
                .iter()
                .filter_map(|name| options.env.var(name)),
        );
        Ok(Arc::new(Self {
            slots: Arc::new(Semaphore::new(options.envelope.concurrency.max(1) as usize)),
            name: options.name,
            envelope: options.envelope,
            loader: options.loader,
            masker,
            work_dir: options.work_dir,
            audit: options.audit,
            carried: options.carried,
            releases: options.releases,
            waiting: AtomicU32::new(0),
            pool_names: std::sync::OnceLock::new(),
        }))
    }

    /// The name of the envelope this worker serves.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The envelope.
    pub fn envelope(&self) -> &WorkerEnvelope {
        &self.envelope
    }

    /// `text` without the values of the envelope's credentials.
    pub fn mask(&self, text: &str) -> String {
        self.masker.text(text)
    }

    /// `value` without the values of the envelope's credentials in any string.
    pub fn mask_value(&self, value: &Value) -> Value {
        self.masker.value(value)
    }

    /// Everything before the run: the task is read, its spec is checked against the envelope and a
    /// slot is taken (a waiting task waits here, up to `queue` of them). An error is final – the
    /// audit line is written, nothing has run.
    pub async fn prepare(
        self: &Arc<Self>,
        body: &Value,
        origin: Origin,
    ) -> Result<Prepared, Box<TaskReport>> {
        let mut audit = Audit::start(&self.name, &origin);
        let refuse = |audit: Audit, failure: TaskFailure| -> Box<TaskReport> {
            Box::new(self.finish(&origin, audit, Err(failure), None, None))
        };
        if let Some(spec) = body.get("spec") {
            audit.spec_sha256 = Some(json_sha256(spec));
            if self.envelope.log_specs {
                audit.spec = Some(spec.clone());
            }
        }
        let parsed: TaskBody = match serde_json::from_value(body.clone()) {
            Ok(parsed) => parsed,
            Err(error) => {
                return Err(refuse(
                    audit,
                    TaskFailure::Refused {
                        code: "invalid_task",
                        message: format!(
                            "the task needs `spec` and `input` (and may have `envelope`, `context`, `limits`): {error}"
                        ),
                    },
                ));
            }
        };
        if parsed.context_id.is_some() {
            return Err(refuse(
                audit,
                TaskFailure::Refused {
                    code: NO_CONTEXT,
                    message: "a worker keeps no conversation: send the history in context.messages instead of a contextId".to_owned(),
                },
            ));
        }
        let served = self.pool_names.get().filter(|names| names.len() > 1);
        if let Some(named) = &parsed.envelope
            && named != &self.name
        {
            let message = match served {
                Some(names) => format!(
                    "this pool serves the envelopes {}, not '{named}'",
                    names.join(", ")
                ),
                None => format!(
                    "this worker serves the envelope '{}', not '{named}'",
                    self.name
                ),
            };
            return Err(refuse(
                audit,
                TaskFailure::Refused {
                    code: "unknown_envelope",
                    message,
                },
            ));
        }
        if parsed.envelope.is_none()
            && let Some(names) = served
        {
            return Err(refuse(
                audit,
                TaskFailure::Refused {
                    code: "envelope_required",
                    message: format!(
                        "this pool serves several envelopes ({}): name one in `envelope`",
                        names.join(", ")
                    ),
                },
            ));
        }
        let (spec, seconds) = match self.admit(&parsed) {
            Ok(admitted) => admitted,
            Err(violations) => {
                audit.violations = violations.iter().map(|v| v.pointer.clone()).collect();
                audit.admit = "refused";
                return Err(refuse(audit, TaskFailure::Violations(violations)));
            }
        };
        audit.admit = "admitted";
        audit.packages = package_names(&spec);
        let permit = match self.slot().await {
            Some(permit) => permit,
            None => return Err(refuse(audit, TaskFailure::Busy { retry_after_s: 1 })),
        };
        Ok(Prepared {
            worker: Arc::clone(self),
            origin,
            audit,
            spec,
            body: parsed,
            seconds,
            _permit: permit,
        })
    }

    /// Prepares and runs a task.
    pub async fn run(self: &Arc<Self>, body: &Value, origin: Origin, live: Live) -> TaskReport {
        match self.prepare(body, origin).await {
            Ok(prepared) => prepared.execute(live).await,
            Err(report) => *report,
        }
    }

    /// The limits `body` would run with, as `(limits, max_duration_s)`: what the task asks for
    /// lowered to the envelope (`min`), or why the task is not admitted. Nothing runs.
    pub fn limits_for(
        &self,
        body: &Value,
    ) -> Result<(Option<LimitsSpec>, Option<u64>), TaskFailure> {
        let parsed: TaskBody =
            serde_json::from_value(body.clone()).map_err(|error| TaskFailure::Refused {
                code: "invalid_task",
                message: error.to_string(),
            })?;
        let (spec, seconds) = self.admit(&parsed).map_err(TaskFailure::Violations)?;
        Ok((spec.limits, seconds))
    }

    /// Size, parse, task limits and `admit`: the spec to run and the wall clock of the task.
    fn admit(&self, body: &TaskBody) -> Result<(AgentSpec, Option<u64>), Vec<Violation>> {
        let text = body.spec.to_string();
        if text.len() as u64 > self.envelope.max_spec_bytes {
            return Err(vec![Violation {
                pointer: String::new(),
                message: format!(
                    "the spec is {} bytes; this envelope allows at most {} (max_spec_bytes)",
                    text.len(),
                    self.envelope.max_spec_bytes
                ),
            }]);
        }
        let mut spec = AgentSpec::from_json(&text).map_err(|error| {
            let pointer = match &error {
                ahornblatt_spec::SpecError::Format { pointer, .. } => pointer.clone(),
                _ => String::new(),
            };
            vec![Violation {
                pointer,
                message: error.to_string(),
            }]
        })?;
        let mut task_seconds = None;
        if let Some(limits) = &body.limits {
            narrow(&mut spec, limits);
            task_seconds = limits.max_duration_s;
        }
        let spec = admit(&self.envelope, &spec)?;
        let seconds = match (task_seconds, self.envelope.limits.max_duration_s) {
            (Some(task), Some(envelope)) => Some(task.min(envelope)),
            (task, envelope) => task.or(envelope),
        };
        Ok((spec, seconds))
    }

    /// A free slot, or a place in the queue and then a slot; `None` when the queue is full.
    async fn slot(&self) -> Option<OwnedSemaphorePermit> {
        if let Ok(permit) = Arc::clone(&self.slots).try_acquire_owned() {
            return Some(permit);
        }
        let waiting = self.waiting.fetch_add(1, Ordering::SeqCst);
        if waiting >= self.envelope.queue {
            self.waiting.fetch_sub(1, Ordering::SeqCst);
            return None;
        }
        let permit = Arc::clone(&self.slots).acquire_owned().await.ok();
        self.waiting.fetch_sub(1, Ordering::SeqCst);
        permit
    }

    /// Writes the audit line and builds the report.
    fn finish(
        &self,
        origin: &Origin,
        audit: Audit,
        result: Result<Value, TaskFailure>,
        usage: Option<Usage>,
        cost: Option<f64>,
    ) -> TaskReport {
        let masked = |text: &str| self.masker.text(text);
        let record = AuditRecord {
            audit: &audit,
            outcome: match &result {
                Ok(_) => "completed",
                Err(TaskFailure::Violations(_)) => "refused",
                Err(TaskFailure::Refused { .. }) => "refused",
                Err(TaskFailure::Busy { .. }) => "rejected_busy",
                Err(TaskFailure::TimedOut { .. }) => "timed_out",
                Err(TaskFailure::Failed(_) | TaskFailure::PackageUnavailable(_)) => "failed",
            },
            code: result.as_ref().err().map(|failure| failure.code()),
            cost,
        };
        (self.audit)(&masked(&record.to_line()));
        TaskReport {
            task_id: origin.task_id.clone(),
            result: result.map(|output| self.masker.value(&output)).map_err(
                |failure| match failure {
                    TaskFailure::Failed(error) => TaskFailure::Failed(masked(&error)),
                    TaskFailure::PackageUnavailable(error) => {
                        TaskFailure::PackageUnavailable(masked(&error))
                    }
                    other => other,
                },
            ),
            usage,
            cost,
        }
    }
}

/// The names of the tool packages the admitted spec uses, for the audit line.
fn package_names(spec: &AgentSpec) -> Vec<String> {
    spec.tool_packages
        .iter()
        .map(|package| {
            let source = package
                .git
                .clone()
                .or_else(|| package.oci.clone())
                .unwrap_or_default();
            let at = package
                .tag
                .clone()
                .or_else(|| package.rev.clone())
                .or_else(|| package.branch.clone())
                .unwrap_or_default();
            match &package.path {
                Some(path) => format!("{source}#{path}@{at}"),
                None => format!("{source}@{at}"),
            }
        })
        .collect()
}

/// Lowers the limits of `spec` to those of the task: `min(spec, task)` where both are set.
fn narrow(spec: &mut AgentSpec, task: &TaskLimits) {
    fn lower<T: PartialOrd + Copy>(own: Option<T>, task: Option<T>) -> Option<T> {
        match (own, task) {
            (Some(own), Some(task)) => Some(if task < own { task } else { own }),
            (own, task) => own.or(task),
        }
    }
    let own = spec.limits.take().unwrap_or(LimitsSpec {
        max_steps: None,
        max_tool_calls: None,
        max_tokens: None,
        max_cost: None,
        max_prompt_tokens: None,
    });
    spec.limits = Some(LimitsSpec {
        max_steps: lower(own.max_steps, task.max_steps),
        max_tool_calls: lower(own.max_tool_calls, task.max_tool_calls),
        max_tokens: lower(own.max_tokens, task.max_tokens),
        max_cost: lower(own.max_cost, task.max_cost),
        max_prompt_tokens: lower(own.max_prompt_tokens, task.max_prompt_tokens),
    });
}

/// Keeps the totals of the run for the report.
#[derive(Default)]
struct Totals {
    inner: std::sync::Mutex<(Option<Usage>, Option<f64>)>,
    next: Option<Arc<dyn Feature>>,
}

impl Feature for Totals {
    fn on_event(&self, event: &AgentEvent) {
        if let AgentEvent::AgentCompleted { usage, cost, .. }
        | AgentEvent::AgentFailed { usage, cost, .. } = event
        {
            *self.inner.lock().expect("totals") = (*usage, *cost);
        }
        if let Some(next) = &self.next {
            next.on_event(event);
        }
    }

    fn trace_headers(&self, call: Option<&str>) -> Vec<(String, String)> {
        self.next
            .as_ref()
            .map(|next| next.trace_headers(call))
            .unwrap_or_default()
    }
}

/// A spawned task that is aborted when this is dropped.
struct AbortOnDrop<T>(tokio::task::JoinHandle<T>);

impl<T> Drop for AbortOnDrop<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// The temporary directory of a task; removed when it is dropped.
struct TaskDir(PathBuf);

impl Drop for TaskDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Prepared {
    /// Runs the task in a fresh session: own temporary directory, nothing kept afterwards.
    pub async fn execute(self, live: Live) -> TaskReport {
        let Self {
            worker,
            origin,
            audit,
            spec,
            body,
            seconds,
            _permit,
        } = self;
        let spec_sha256 = audit.spec_sha256.clone().unwrap_or_default();
        let released: packages::Origins = Arc::default();
        let totals = Arc::new(Totals {
            next: live.feature.clone(),
            ..Totals::default()
        });
        let state = SessionState {
            totals: &totals,
            spec_sha256: &spec_sha256,
            released: &released,
        };
        let outcome = match seconds {
            Some(seconds) => {
                match tokio::time::timeout(
                    Duration::from_secs(seconds),
                    worker.run_in_session(&origin, spec, body, &live, &state),
                )
                .await
                {
                    Ok(outcome) => outcome,
                    Err(_) => Err(TaskFailure::TimedOut { seconds }),
                }
            }
            None => {
                worker
                    .run_in_session(&origin, spec, body, &live, &state)
                    .await
            }
        };
        let (usage, cost) = *totals.inner.lock().expect("totals");
        let mut audit = audit;
        audit.released = released
            .lock()
            .expect("origins")
            .iter()
            .map(packages::origin_json)
            .collect();
        worker.finish(&origin, audit, outcome, usage, cost)
    }
}

/// What one task's session shares with the code that wraps it (totals, the spec's digest, the
/// origins of the released packages).
struct SessionState<'a> {
    totals: &'a Arc<Totals>,
    spec_sha256: &'a str,
    released: &'a packages::Origins,
}

impl Worker {
    /// The session of one task: directory, load, run. The directory goes away with this future,
    /// also when the wall clock stops it.
    async fn run_in_session(
        &self,
        origin: &Origin,
        mut spec: AgentSpec,
        body: TaskBody,
        live: &Live,
        state: &SessionState<'_>,
    ) -> Result<Value, TaskFailure> {
        let SessionState {
            totals,
            spec_sha256,
            released,
        } = *state;
        let dir = self.work_dir.join(&origin.task_id);
        std::fs::create_dir_all(&dir)
            .map_err(|error| TaskFailure::Failed(format!("{}: {error}", dir.display())))?;
        let dir = TaskDir(dir);
        for file in &self.carried {
            if let Some(name) = file.file_name() {
                std::fs::copy(file, dir.0.join(name))
                    .map_err(|error| TaskFailure::Failed(format!("{}: {error}", file.display())))?;
            }
        }
        // The worker owns the root of the file tools: the task's own `root` is refused by `admit`.
        if let Some(builtin) = &mut spec.builtin_tools {
            builtin.root = Some(".".to_owned());
        }
        // Per-task packages: verified and downloaded (or taken from the cache) before anything
        // loads, handed to the loader as tools; the entries leave the spec (ADR-0142 D5).
        let event = |mut line: Value| {
            line["task_id"] = json!(origin.task_id);
            line["envelope"] = json!(self.name);
            (self.audit)(&self.masker.text(&line.to_string()));
        };
        let tools = packages::provide(
            self.releases.as_ref(),
            &self.envelope,
            &mut spec,
            released,
            &event,
        )
        .await?;
        let mut loader = self.loader.clone();
        let mut compile = None;
        if !tools.is_empty() {
            loader = loader.with_extra_package_tools(tools);
            compile = self
                .releases
                .as_ref()
                .map(|releases| releases.compile_timeout);
        }
        let loaded = match compile {
            // Compiling blocks a thread and cannot be interrupted, so the load runs as a task of
            // its own and the clock runs beside it: when it is up the task fails and the load is
            // dropped at its next await point (also when this future is dropped).
            Some(limit) => {
                let base = dir.0.clone();
                let mut load = AbortOnDrop(tokio::spawn(async move {
                    loader.load_in_memory(spec, &base, None).await
                }));
                match tokio::time::timeout(limit, &mut load.0).await {
                    Ok(joined) => joined.map_err(|error| TaskFailure::Failed(error.to_string()))?,
                    Err(_) => {
                        return Err(TaskFailure::PackageUnavailable(format!(
                            "compiling the packages of the task took longer than compile_timeout_s ({} s)",
                            limit.as_secs()
                        )));
                    }
                }
            }
            None => loader.load_in_memory(spec, &dir.0, None).await,
        }
        .map_err(TaskFailure::Failed)?;
        let (_, agent, provisioned) = loaded;
        let mut extras = ahornblatt_server_extras(&provisioned).await;
        let history: Arc<dyn ChatHistoryStore> = Arc::new(MemoryChatHistoryStore::default());
        if !body.context.messages.is_empty() {
            history
                .save("task", &body.context.messages)
                .await
                .map_err(|error| TaskFailure::Failed(error.to_string()))?;
            extras.conversation = Some((history, "task".to_owned()));
        }
        extras.attachments = body
            .context
            .files
            .iter()
            .enumerate()
            .map(|(index, file)| {
                file.to_attachment().map_err(|error| TaskFailure::Refused {
                    code: "invalid_task",
                    message: format!("context.files/{index}: {error}"),
                })
            })
            .collect::<Result<_, _>>()?;
        extras.caller = origin.spiffe.clone();
        extras.trace_parent = origin.trace_parent.clone();
        extras.feature = Some(Arc::clone(totals) as Arc<dyn Feature>);
        extras.frame_sink = live.frame_sink.clone();
        let mut context = ahornblatt_tools::RunContext::new(origin.task_id.clone());
        context.task_id = Some(origin.task_id.clone());
        context.worker = Some(ahornblatt_tools::WorkerInfo {
            task_id: origin.task_id.clone(),
            envelope: self.name.clone(),
            spec_sha256: spec_sha256.to_owned(),
        });
        let result = ahornblatt_tools::with_run_context(
            Some(context),
            crate::run_agent(
                &agent,
                body.input,
                extras,
                origin.user.clone(),
                origin.delegated.as_ref(),
            ),
        )
        .await
        .map_err(TaskFailure::Failed);
        drop(agent);
        drop(provisioned);
        drop(dir);
        result
    }
}

/// The handles a provisioned agent brings (tools that are looked up per run): the same as for a
/// served agent, without a user.
async fn ahornblatt_server_extras(
    provisioned: &Arc<ahornblatt_host::provisioning::ProvisionedAgent>,
) -> RunExtras {
    crate::ServiceOptions::provisioned(Arc::clone(provisioned))
        .extras_for(None)
        .await
}
