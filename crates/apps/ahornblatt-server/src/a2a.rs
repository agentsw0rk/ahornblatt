//! A2A 1.0 over JSON-RPC (ADR-0054): agent card, `SendMessage`, `SendStreamingMessage`,
//! `GetTask`, `CancelTask`.

use std::collections::{HashMap, VecDeque};
use std::convert::Infallible;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::{RunMode, ServedAgent};
use ahornblatt_agents::approval::{ApprovalAnswer, PendingApproval, pending_approvals};
use ahornblatt_agents::checkpoints::CheckpointStore;
use ahornblatt_agents::events::TraceParent;
use ahornblatt_agents::memory::{ChatHistoryStore, conversation_key};
use ahornblatt_interpreter::{InterpretedAgent, RunExtras};
use ahornblatt_llm::StreamFrame;
use ahornblatt_spec::{AgentSpec, STRING_TYPE};
use axum::extract::{Extension, State};
use axum::http::HeaderMap;
use axum::response::sse::{Event, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::auth::{Caller, Delegated};

/// Supported protocol version.
pub const PROTOCOL_VERSION: &str = "1.0";

/// Information for the agent card.
#[derive(Debug, Clone)]
pub struct AgentCardInfo {
    /// Name of the agent (name of the spec).
    pub name: String,
    /// Description for other agents.
    pub description: String,
    /// Public base URL of the service, e.g. `http://127.0.0.1:8080`.
    pub base_url: String,
    /// Input as JSON (named type) instead of text.
    pub json_input: bool,
    /// Output as JSON (named type) instead of text.
    pub json_output: bool,
}

impl AgentCardInfo {
    /// Information from `spec`; the service is reachable at `base_url`.
    pub fn from_spec(spec: &AgentSpec, base_url: &str) -> Self {
        Self {
            name: spec.name.clone(),
            description: spec
                .system_prompt
                .clone()
                .unwrap_or_else(|| format!("ahornblatt agent {}", spec.name)),
            base_url: base_url.trim_end_matches('/').to_owned(),
            json_input: spec.input != STRING_TYPE,
            json_output: spec.output != STRING_TYPE,
        }
    }

    fn card(&self) -> Value {
        let mode = |json: bool| {
            if json {
                "application/json"
            } else {
                "text/plain"
            }
        };
        json!({
            "name": self.name,
            "description": self.description,
            "supportedInterfaces": [ {
                "url": format!("{}/a2a", self.base_url),
                "protocolBinding": "JSONRPC",
                "protocolVersion": PROTOCOL_VERSION
            } ],
            "version": env!("CARGO_PKG_VERSION"),
            "capabilities": { "streaming": true },
            "defaultInputModes": [mode(self.json_input)],
            "defaultOutputModes": [mode(self.json_output)],
            "skills": [ {
                "id": self.name,
                "name": self.name,
                "description": self.description,
                "tags": ["ahornblatt"]
            } ]
        })
    }
}

#[derive(Clone)]
struct A2a {
    agent: Arc<dyn ServedAgent>,
    history: Arc<dyn ChatHistoryStore>,
    info: Arc<AgentCardInfo>,
    /// Finished tasks with their owner (user of a user token).
    tasks: Arc<Mutex<TaskStore>>,
    /// Tools and memory per run, as with `/run` (ADR-0089).
    handles: crate::ServiceOptions,
}

/// This many finished tasks are kept for `GetTask`; the oldest is dropped first.
pub const MAX_STORED_TASKS: usize = 1000;

/// Finished tasks with owner, limited to `capacity` (ADR-0054 addendum).
pub(crate) struct TaskStore {
    capacity: usize,
    order: VecDeque<String>,
    tasks: HashMap<String, (Option<String>, Value)>,
    /// The input of every task in `TASK_STATE_INPUT_REQUIRED`: what its continuation starts from,
    /// and whether it waits for an approval (a data part) and not for a text (ADR-0149).
    waiting: HashMap<String, (Value, bool)>,
}

/// What a message with a `taskId` finds (ADR-0143 D8).
enum TaskWait {
    /// No such task of this owner.
    Unknown,
    /// The task exists but is not waiting for input.
    NotWaiting,
    /// The task waits; its input and the task as it was.
    Input(Value, Value),
    /// The task waits for the other kind of answer: `true` if it waits for an approval.
    Wrong(bool),
}

impl TaskStore {
    pub(crate) fn new(capacity: usize) -> Self {
        Self {
            capacity,
            order: VecDeque::new(),
            tasks: HashMap::new(),
            waiting: HashMap::new(),
        }
    }

    /// Marks the stored task `id` as waiting for a decision; `input` is the one it ran with.
    fn wait(&mut self, id: &str, input: Value, approval: bool) {
        if self.tasks.contains_key(id) {
            self.waiting.insert(id.to_owned(), (input, approval));
        }
    }

    /// Takes the waiting task `id` of `owner`: a second decision finds nothing to continue.
    fn take_waiting(&mut self, id: &str, owner: Option<&str>, approval: bool) -> TaskWait {
        let Some((task_owner, task)) = self.tasks.get(id) else {
            return TaskWait::Unknown;
        };
        if task_owner.as_deref() != owner {
            return TaskWait::Unknown;
        }
        let task = task.clone();
        if let Some((_, waits_for_approval)) = self.waiting.get(id)
            && *waits_for_approval != approval
        {
            return TaskWait::Wrong(*waits_for_approval);
        }
        match self.waiting.remove(id) {
            Some((input, _)) => TaskWait::Input(input, task),
            None => TaskWait::NotWaiting,
        }
    }

    /// Stores `task` of `owner`; above the capacity the oldest task is dropped.
    pub(crate) fn insert(&mut self, id: String, owner: Option<String>, task: Value) {
        if self.tasks.insert(id.clone(), (owner, task)).is_none() {
            self.order.push_back(id);
        }
        while self.order.len() > self.capacity {
            if let Some(oldest) = self.order.pop_front() {
                self.tasks.remove(&oldest);
                self.waiting.remove(&oldest);
            }
        }
    }

    /// The task `id`, if it belongs to `owner`; foreign tasks count as unknown.
    pub(crate) fn get(&self, id: &str, owner: Option<&str>) -> Option<Value> {
        let (task_owner, task) = self.tasks.get(id)?;
        (task_owner.as_deref() == owner).then(|| task.clone())
    }
}

/// Router with `/.well-known/agent-card.json` and `/a2a`; conversations (`contextId`) live in
/// `history`.
pub fn router(
    agent: Arc<InterpretedAgent>,
    history: Arc<dyn ChatHistoryStore>,
    info: AgentCardInfo,
) -> Router {
    router_with(agent, history, info, crate::ServiceOptions::default())
}

/// Like [`router`]; every task additionally runs with the handles from `options` for its
/// owner – the user's tools, tools directory, memory (ADR-0089).
pub fn router_with(
    agent: Arc<InterpretedAgent>,
    history: Arc<dyn ChatHistoryStore>,
    info: AgentCardInfo,
    options: crate::ServiceOptions,
) -> Router {
    router_for(agent, history, info, options)
}

/// Like [`router_with`] for any [`ServedAgent`], e.g. a generated one (ADR-0093).
pub fn router_for(
    agent: Arc<dyn ServedAgent>,
    history: Arc<dyn ChatHistoryStore>,
    info: AgentCardInfo,
    options: crate::ServiceOptions,
) -> Router {
    Router::new()
        .route("/.well-known/agent-card.json", get(agent_card))
        .route("/a2a", post(rpc))
        .with_state(A2a {
            agent,
            history,
            info: Arc::new(info),
            tasks: Arc::new(Mutex::new(TaskStore::new(MAX_STORED_TASKS))),
            handles: options,
        })
}

async fn agent_card(State(a2a): State<A2a>) -> Json<Value> {
    Json(a2a.info.card())
}

/// JSON-RPC error as the response to the request `id`.
fn error(id: &Value, code: i64, message: &str) -> Response {
    Json(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }))
        .into_response()
}

pub(crate) fn success(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

async fn rpc(
    State(a2a): State<A2a>,
    caller: Option<Extension<Caller>>,
    spiffe: Option<Extension<crate::CallerSpiffe>>,
    delegation: Option<Extension<Delegated>>,
    headers: HeaderMap,
    Json(request): Json<Value>,
) -> Response {
    // With a user token, the task belongs to that user (ADR-0068).
    let owner = match caller {
        Some(Extension(Caller::User(user))) => Some(user),
        _ => None,
    };
    let spiffe = spiffe.map(|Extension(crate::CallerSpiffe(id))| id.to_string());
    let delegated = delegation.map(|Extension(delegated)| delegated);
    let trace_parent = crate::trace_parent_of(&headers);
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    let version = headers
        .get("A2A-Version")
        .and_then(|value| value.to_str().ok());
    if version.is_some_and(|version| version.split('.').next() != Some("1")) {
        return error(&id, -32009, "A2A version not supported (supported: 1.0)");
    }
    let params = request.get("params").cloned().unwrap_or(Value::Null);
    match request["method"].as_str() {
        Some("SendMessage") => {
            match a2a
                .start(&params, owner.clone(), spiffe.clone(), trace_parent.clone())
                .await
                .map(|run| run.acting_for(delegated.clone()))
            {
                Ok(run) => {
                    Json(success(&id, json!({ "task": a2a.finish(run).await }))).into_response()
                }
                Err((code, message)) => error(&id, code, &message),
            }
        }
        Some("SendStreamingMessage") => {
            match a2a
                .start(&params, owner.clone(), spiffe.clone(), trace_parent.clone())
                .await
                .map(|run| run.acting_for(delegated.clone()))
            {
                Ok(run) => a2a.stream(id, run).into_response(),
                Err((code, message)) => error(&id, code, &message),
            }
        }
        Some("GetTask") => match a2a.task(&params, owner.as_deref()) {
            Some(task) => Json(success(&id, task)).into_response(),
            None => error(&id, -32001, "task not found"),
        },
        Some("CancelTask") => match a2a.task(&params, owner.as_deref()) {
            Some(_) => error(&id, -32002, "task is finished and cannot be canceled"),
            None => error(&id, -32001, "task not found"),
        },
        // Protocol methods that this service does not offer (ADR-0054).
        Some(
            "ListTasks"
            | "SubscribeToTask"
            | "CreateTaskPushNotificationConfig"
            | "GetTaskPushNotificationConfig"
            | "ListTaskPushNotificationConfigs"
            | "DeleteTaskPushNotificationConfig"
            | "GetExtendedAgentCard",
        ) => error(&id, -32004, "method not supported by this service"),
        _ => error(&id, -32601, "method not found"),
    }
}

/// An accepted task: task ID, context, input and the user's message.
struct Run {
    task_id: String,
    context_id: String,
    /// Conversation key: the context in the owner's area (ADR-0060).
    conversation: String,
    /// User of a user token; only they see the task.
    owner: Option<String>,
    /// SPIFFE ID of the calling workload (ADR-0109).
    caller: Option<String>,
    /// Trace context of the caller (ADR-0123).
    trace_parent: Option<TraceParent>,
    /// The person the task acts for (ADR-0111).
    delegated: Option<Delegated>,
    input: Value,
    user_message: Value,
    /// What the run tells the servers of its tool calls (ADR-0147).
    context: ahornblatt_tools::RunContext,
    /// Set when the message continues a task that waits for a decision (ADR-0143 D8).
    continuation: Option<Continuation>,
}

/// The decision that continues a blocked task, and the task as it was.
struct Continuation {
    decision: String,
    /// The decision of a task that waits for an approval (ADR-0149).
    answer: Option<ApprovalAnswer>,
    previous: Value,
}

impl Run {
    fn acting_for(mut self, delegated: Option<Delegated>) -> Self {
        self.delegated = delegated;
        self
    }
}

impl A2a {
    /// ID with `prefix` and 128 random bits – unguessable (ADR-0054 addendum).
    fn new_id(&self, prefix: &str) -> String {
        format!("{prefix}-{}", crate::approvals::new_id())
    }

    /// Reads input and context from `params.message`; `owner` is the user of a
    /// user token. A message with a `taskId` continues that task (ADR-0143 D8); the error is the
    /// JSON-RPC code and text.
    async fn start(
        &self,
        params: &Value,
        owner: Option<String>,
        caller: Option<String>,
        trace_parent: Option<TraceParent>,
    ) -> Result<Run, (i64, String)> {
        match params["message"]["taskId"].as_str() {
            Some(task_id) => {
                self.start_continued(params, task_id, owner, caller, trace_parent)
                    .await
            }
            None => self
                .start_new(params, owner, caller, trace_parent)
                .map_err(|message| (-32602, message)),
        }
    }

    /// The run that continues the task `task_id`, which waits in `TASK_STATE_INPUT_REQUIRED`,
    /// with the text of the message as the decision.
    async fn start_continued(
        &self,
        params: &Value,
        task_id: &str,
        owner: Option<String>,
        caller: Option<String>,
        trace_parent: Option<TraceParent>,
    ) -> Result<Run, (i64, String)> {
        let message = &params["message"];
        let decision = message["parts"]
            .as_array()
            .map(|parts| {
                parts
                    .iter()
                    .filter_map(|part| part["text"].as_str())
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default();
        // A decision on a pending approval is a data part `{ "approval": { "approved": … } }`.
        let answer = match message["parts"]
            .as_array()
            .into_iter()
            .flatten()
            .find_map(|part| part["data"].get("approval"))
        {
            Some(approval) => Some(
                serde_json::from_value::<ApprovalAnswer>(approval.clone()).map_err(|_| {
                    (
                        -32602,
                        "the approval needs `approved` (true or false), optionally `reason` and `call_id`"
                            .to_owned(),
                    )
                })?,
            ),
            None => None,
        };
        if answer.is_none() && decision.trim().is_empty() {
            return Err((
                -32602,
                "a message that continues a task needs a text with the decision (or a data part `approval` for a pending approval)"
                    .to_owned(),
            ));
        }
        let waiting = self.tasks.lock().expect("A2A-Tasks").take_waiting(
            task_id,
            owner.as_deref(),
            answer.is_some(),
        );
        let (input, previous) = match waiting {
            TaskWait::Unknown => match self
                .restored(message, task_id, owner.as_deref(), answer.is_some())
                .await
            {
                Some(restored) => restored,
                None => return Err((-32001, "task not found".to_owned())),
            },
            TaskWait::NotWaiting => {
                return Err((-32602, "the task is not waiting for input".to_owned()));
            }
            TaskWait::Wrong(true) => {
                return Err((
                    -32602,
                    "the task waits for an approval: send a data part { \"approval\": { \"approved\": true|false } }"
                        .to_owned(),
                ));
            }
            TaskWait::Wrong(false) => {
                return Err((
                    -32602,
                    "the task is blocked and waits for a text with the decision, not for an approval"
                        .to_owned(),
                ));
            }
            TaskWait::Input(input, previous) => (input, previous),
        };
        let context_id = previous["contextId"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let conversation =
            conversation_key(owner.as_deref(), &context_id).map_err(|error| (-32602, error))?;
        let mut context = ahornblatt_tools::RunContext::new(self.new_id("run"));
        context.context_id = Some(context_id.clone());
        context.task_id = Some(task_id.to_owned());
        if let Some(metadata) = message["metadata"].as_object() {
            context.metadata = capped_metadata(metadata);
        }
        Ok(Run {
            task_id: task_id.to_owned(),
            context_id,
            conversation,
            owner,
            caller,
            trace_parent,
            delegated: None,
            input,
            user_message: message.clone(),
            context,
            continuation: Some(Continuation {
                decision,
                answer,
                previous,
            }),
        })
    }

    /// A task that paused for an approval before the service restarted (ADR-0149): its run is
    /// still in the checkpoint store, but the task registry is in memory. An ownerless service
    /// continues it; the owner of a task is not in the checkpoint, so a per-user service cannot.
    async fn restored(
        &self,
        message: &Value,
        task_id: &str,
        owner: Option<&str>,
        approval: bool,
    ) -> Option<(Value, Value)> {
        if !approval || owner.is_some() {
            return None;
        }
        let state = self.checkpoints()?.load(task_id).await.ok()??;
        if pending_approvals(&state.context.storage).is_empty() {
            return None;
        }
        let context_id = message["contextId"]
            .as_str()
            .map_or_else(|| self.new_id("context"), str::to_owned);
        let input = if self.info.json_input {
            Value::Null
        } else {
            Value::String(String::new())
        };
        Some((input, json!({ "contextId": context_id })))
    }

    /// The run of a new task.
    fn start_new(
        &self,
        params: &Value,
        owner: Option<String>,
        caller: Option<String>,
        trace_parent: Option<TraceParent>,
    ) -> Result<Run, String> {
        let message = params.get("message").ok_or("params.message is missing")?;
        let parts = message["parts"]
            .as_array()
            .ok_or("message.parts is missing")?;
        let text: Vec<&str> = parts
            .iter()
            .filter_map(|part| part["text"].as_str())
            .collect();
        let input = if self.info.json_input {
            match parts.iter().find_map(|part| part.get("data")) {
                Some(data) => data.clone(),
                None => serde_json::from_str(&text.join("\n"))
                    .map_err(|error| format!("input is not JSON: {error}"))?,
            }
        } else {
            Value::String(text.join("\n"))
        };
        // The context is the conversation key; only plain IDs, so that no context can point at
        // another user's conversation (ADR-0060).
        let context_id = match message["contextId"].as_str() {
            Some(id) => conversation_key(None, id)?,
            None => self.new_id("context"),
        };
        let conversation = conversation_key(owner.as_deref(), &context_id)?;
        let task_id = self.new_id("task");
        let mut context = ahornblatt_tools::RunContext::new(self.new_id("run"));
        context.context_id = Some(context_id.clone());
        context.task_id = Some(task_id.clone());
        if let Some(metadata) = message["metadata"].as_object() {
            context.metadata = capped_metadata(metadata);
        }
        Ok(Run {
            task_id,
            context_id,
            conversation,
            owner,
            caller,
            trace_parent,
            delegated: None,
            input,
            user_message: message.clone(),
            context,
            continuation: None,
        })
    }

    /// The checkpoint store of tasks that can wait for a decision: the service has one and the
    /// agent has a result contract (ADR-0143 D8).
    fn checkpoints(&self) -> Option<Arc<dyn CheckpointStore>> {
        self.handles
            .checkpoints
            .clone()
            .filter(|_| self.agent.result_contract() || self.agent.has_approval_tools())
    }

    /// Handles of the task: its conversation and the tools and memory of its owner. A task with
    /// checkpoints has no conversation (the two cannot be combined, ADR-0077).
    async fn extras(&self, run: &Run) -> RunExtras {
        RunExtras {
            conversation: self
                .checkpoints()
                .is_none()
                .then(|| (Arc::clone(&self.history), run.conversation.clone())),
            caller: run.caller.clone(),
            trace_parent: run.trace_parent.clone(),
            ..self.handles.extras_for(run.owner.as_deref()).await
        }
    }

    /// Runs the agent for `run` with `extras`: plainly, with checkpoints under the task's ID, or
    /// as the continuation of the blocked task with its decision.
    async fn execute(&self, run: &Run, extras: RunExtras) -> Result<Value, String> {
        let mode = match (self.checkpoints(), &run.continuation) {
            (Some(store), Some(continuation)) => match &continuation.answer {
                Some(answer) => RunMode::Approved(store, run.task_id.clone(), answer.clone()),
                None => {
                    RunMode::Continued(store, run.task_id.clone(), continuation.decision.clone())
                }
            },
            (Some(store), None) => RunMode::Checkpointed(store, run.task_id.clone()),
            (None, _) => RunMode::Plain,
        };
        ahornblatt_tools::with_run_context(
            Some(run.context.clone()),
            crate::run_agent_as(
                &*self.agent,
                run.input.clone(),
                extras,
                run.owner.clone(),
                run.delegated.as_ref(),
                mode,
            ),
        )
        .await
    }

    /// Runs the task, stores the finished task and returns it.
    async fn finish(&self, run: Run) -> Value {
        let extras = self.extras(&run).await;
        let result = self.execute(&run, extras).await;
        let pending = self.pending_for(&run, &result).await;
        self.record(&run, result, pending)
    }

    /// The calls that wait for a decision when the run of the task paused for an approval
    /// (ADR-0149): read from its checkpoint, so it also holds after a restart.
    async fn pending_for(
        &self,
        run: &Run,
        result: &Result<Value, String>,
    ) -> Option<Vec<PendingApproval>> {
        let paused = result
            .as_ref()
            .err()
            .is_some_and(|error| error.contains("approval pending"));
        if !paused || !self.agent.has_approval_tools() {
            return None;
        }
        let state = self.checkpoints()?.load(&run.task_id).await.ok()??;
        let pending = pending_approvals(&state.context.storage);
        (!pending.is_empty()).then_some(pending)
    }

    /// Task in its final state after `result`, stored for `GetTask`.
    fn record(
        &self,
        run: &Run,
        result: Result<Value, String>,
        pending: Option<Vec<PendingApproval>>,
    ) -> Value {
        // The status of a checked result decides the state (ADR-0143 D8): `blocked` waits for a
        // decision when the task has checkpoints, a runtime stop fails the task; the result is
        // the artifact in every case.
        let status = match (&result, self.agent.result_contract()) {
            (Ok(output), true) => output["status"].as_str(),
            _ => None,
        };
        let waits = status == Some("blocked") && self.checkpoints().is_some();
        let (state, parts) = match &result {
            Err(_) if pending.is_some() => (
                "TASK_STATE_INPUT_REQUIRED",
                approval_parts(pending.as_deref().unwrap_or_default()),
            ),
            Ok(output) if waits => ("TASK_STATE_INPUT_REQUIRED", output_parts(output)),
            Ok(output) if status == Some("budget_exceeded") => {
                ("TASK_STATE_FAILED", output_parts(output))
            }
            Ok(output) => ("TASK_STATE_COMPLETED", output_parts(output)),
            Err(error) => ("TASK_STATE_FAILED", json!([ { "text": error } ])),
        };
        let reply = json!({
            "messageId": self.new_id("message"),
            "contextId": run.context_id,
            "taskId": run.task_id,
            "role": "ROLE_AGENT",
            "parts": parts
        });
        // A continued task keeps what was said before.
        let mut history = run
            .continuation
            .as_ref()
            .map_or_else(Vec::new, |continuation| {
                continuation.previous["history"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
            });
        history.push(run.user_message.clone());
        history.push(reply.clone());
        let mut task = json!({
            "id": run.task_id,
            "contextId": run.context_id,
            "status": { "state": state, "timestamp": timestamp() },
            "history": history
        });
        if result.is_ok() {
            task["artifacts"] = json!([ { "artifactId": "answer", "parts": parts } ]);
        }
        if state != "TASK_STATE_COMPLETED" {
            task["status"]["message"] = reply;
        }
        let mut tasks = self.tasks.lock().expect("A2A-Tasks");
        tasks.insert(run.task_id.clone(), run.owner.clone(), task.clone());
        if waits || pending.is_some() {
            tasks.wait(&run.task_id, run.input.clone(), pending.is_some());
        }
        task
    }

    /// The task `params.id`, if it belongs to `owner`; foreign tasks count as unknown.
    fn task(&self, params: &Value, owner: Option<&str>) -> Option<Value> {
        let id = params["id"].as_str()?;
        self.tasks.lock().expect("A2A-Tasks").get(id, owner)
    }

    /// SSE: task in state `WORKING`, text deltas as artifact updates, status at the end.
    fn stream(
        self,
        id: Value,
        run: Run,
    ) -> Sse<impl futures_util::Stream<Item = Result<Event, Infallible>>> {
        let (sender, receiver) = mpsc::unbounded_channel::<Value>();
        let working = json!({ "task": {
            "id": run.task_id,
            "contextId": run.context_id,
            "status": { "state": "TASK_STATE_WORKING", "timestamp": timestamp() },
            "history": [run.user_message]
        } });
        let _ = sender.send(working);
        let deltas = sender.clone();
        let streamed = Arc::new(AtomicBool::new(false));
        let streamed_deltas = Arc::clone(&streamed);
        let (task_id, context_id) = (run.task_id.clone(), run.context_id.clone());
        let frame_sink: ahornblatt_agents::FrameSink = Arc::new(move |frame: &StreamFrame| {
            if let StreamFrame::TextDelta { text } = frame {
                streamed_deltas.store(true, Ordering::Relaxed);
                let _ = deltas.send(json!({ "artifactUpdate": {
                    "taskId": task_id,
                    "contextId": context_id,
                    "artifact": { "artifactId": "answer", "parts": [ { "text": text } ] },
                    "append": true
                } }));
            }
        });
        let a2a = self;
        tokio::spawn(async move {
            let mut extras = a2a.extras(&run).await;
            extras.frame_sink = Some(frame_sink);
            let result = a2a.execute(&run, extras).await;
            let pending = a2a.pending_for(&run, &result).await;
            let task = a2a.record(&run, result, pending);
            // Without a streaming node there were no deltas: the whole answer as one artifact.
            if let Some(artifact) = task["artifacts"].get(0)
                && !streamed.load(Ordering::Relaxed)
            {
                let _ = sender.send(json!({ "artifactUpdate": {
                    "taskId": task["id"],
                    "contextId": task["contextId"],
                    "artifact": artifact,
                    "lastChunk": true
                } }));
            }
            let _ = sender.send(json!({ "statusUpdate": {
                "taskId": task["id"],
                "contextId": task["contextId"],
                "status": task["status"]
            } }));
        });
        Sse::new(futures_util::stream::unfold(
            receiver,
            move |mut receiver| {
                let id = id.clone();
                async move {
                    let result = receiver.recv().await?;
                    let event = Event::default().data(success(&id, result).to_string());
                    Some((Ok(event), receiver))
                }
            },
        ))
    }
}

/// The status message of a task that waits for an approval (ADR-0149): a text that names the
/// calls and a data part `{ "approval": { "pending": [ { id, tool, args } ] } }`.
fn approval_parts(calls: &[PendingApproval]) -> Value {
    let names: Vec<String> = calls
        .iter()
        .map(|call| format!("{} {}", call.tool, call.args))
        .collect();
    json!([
        { "text": format!("Approval needed: {}", names.join("; ")) },
        { "data": { "approval": { "pending": calls } } }
    ])
}

/// Output as parts: text as `text`, structured values as `data`.
pub(crate) fn output_parts(output: &Value) -> Value {
    match output {
        Value::String(text) => json!([ { "text": text } ]),
        other => json!([ { "data": other, "mediaType": "application/json" } ]),
    }
}

/// Now as an RFC 3339 timestamp in UTC (seconds).
pub(crate) fn timestamp() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or_default();
    let (days, rest) = ((seconds / 86_400) as i64, seconds % 86_400);
    // Days since 1970 → date (Howard Hinnant, "civil_from_days").
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3_600,
        rest % 3_600 / 60,
        rest % 60
    )
}

/// The most message metadata that enters a run's context: entries and serialized bytes.
const MAX_METADATA_ENTRIES: usize = 32;
const MAX_METADATA_BYTES: usize = 16 * 1024;

/// `metadata` without what exceeds the caps (the first entries stay); the drop is reported with
/// its count, never the values.
fn capped_metadata(metadata: &serde_json::Map<String, Value>) -> serde_json::Map<String, Value> {
    let mut kept = serde_json::Map::new();
    let mut bytes = 0;
    for (key, value) in metadata {
        let size = key.len() + value.to_string().len();
        if kept.len() >= MAX_METADATA_ENTRIES || bytes + size > MAX_METADATA_BYTES {
            continue;
        }
        bytes += size;
        kept.insert(key.clone(), value.clone());
    }
    if kept.len() < metadata.len() {
        eprintln!(
            "ahornblatt: A2A message metadata over the cap: {} of {} entries dropped",
            metadata.len() - kept.len(),
            metadata.len()
        );
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forgets_the_oldest_task_beyond_its_capacity() {
        let mut store = TaskStore::new(2);

        store.insert("a".into(), None, json!(1));
        store.insert("b".into(), None, json!(2));
        store.insert("c".into(), Some("anna".into()), json!(3));

        assert_eq!(store.get("a", None), None);
        assert_eq!(store.get("b", None), Some(json!(2)));
        assert_eq!(store.get("c", Some("anna")), Some(json!(3)));
        assert_eq!(store.get("c", None), None);
    }
}
