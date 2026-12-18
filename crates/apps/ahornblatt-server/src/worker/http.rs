//! The HTTP side of a worker (ADR-0142 D2): `POST /run`, `POST /run/stream` and A2A
//! (`SendMessage`, `SendStreamingMessage`, `GetTask`) with the task as a `data` part. Both take
//! the same body. Authentication is the server's own ([`crate::with_spiffe_auth`]), put around
//! this router by the caller.

use std::convert::Infallible;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use ahornblatt_agents::events::{AgentEvent, Feature};
use ahornblatt_llm::StreamFrame;
use axum::extract::{Extension, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::sse::{Event, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::{Live, Origin, TaskFailure, TaskReport, Worker, WorkerPool, violations_json};
use crate::a2a::{MAX_STORED_TASKS, PROTOCOL_VERSION, TaskStore, output_parts, success, timestamp};
use crate::auth::{Caller, Delegated};
use crate::{CallerSpiffe, trace_parent_of};

#[derive(Clone)]
struct Http {
    pool: Arc<WorkerPool>,
    tasks: Arc<Mutex<TaskStore>>,
    public_url: Arc<str>,
}

/// The routes of a worker; `public_url` is what the agent card names as the endpoint.
pub fn router(worker: Arc<Worker>, public_url: &str) -> Router {
    pool_router(WorkerPool::single(worker), public_url)
}

/// The routes of a pod that serves several envelopes (ADR-0142 D4): a task names its envelope.
pub fn pool_router(pool: Arc<WorkerPool>, public_url: &str) -> Router {
    Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/run", post(run))
        .route("/run/stream", post(run_stream))
        .route("/.well-known/agent-card.json", get(card))
        .route("/a2a", post(rpc))
        .with_state(Http {
            pool,
            tasks: Arc::new(Mutex::new(TaskStore::new(MAX_STORED_TASKS))),
            public_url: public_url.trim_end_matches('/').into(),
        })
}

fn new_id() -> String {
    format!("task-{}", crate::approvals::new_id())
}

/// Who sent the request, from what the authentication layer put there.
fn origin(
    caller: Option<Extension<Caller>>,
    spiffe: Option<Extension<CallerSpiffe>>,
    delegation: Option<Extension<Delegated>>,
    headers: &HeaderMap,
) -> Origin {
    let spiffe = spiffe.map(|Extension(CallerSpiffe(id))| id.to_string());
    let user = match &caller {
        Some(Extension(Caller::User(user))) => Some(user.clone()),
        _ => None,
    };
    let name = match (&spiffe, &user, &caller) {
        (Some(id), _, _) => id.clone(),
        (None, Some(user), _) => format!("user:{user}"),
        (None, None, Some(_)) => "service".to_owned(),
        (None, None, None) => "anonymous".to_owned(),
    };
    Origin {
        task_id: new_id(),
        caller: name,
        spiffe,
        user,
        trace_parent: trace_parent_of(headers),
        delegated: delegation.map(|Extension(delegated)| delegated),
    }
}

fn status_of(failure: &TaskFailure) -> StatusCode {
    match failure {
        TaskFailure::Refused { .. } => StatusCode::BAD_REQUEST,
        TaskFailure::Violations(_) => StatusCode::UNPROCESSABLE_ENTITY,
        TaskFailure::Busy { .. } => StatusCode::SERVICE_UNAVAILABLE,
        TaskFailure::TimedOut { .. } => StatusCode::GATEWAY_TIMEOUT,
        TaskFailure::PackageUnavailable(_) => StatusCode::BAD_GATEWAY,
        TaskFailure::Failed(_) => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

/// `{ output, task_id, usage?, cost? }` or the error with its status.
fn run_response(report: TaskReport) -> Response {
    match report.result {
        Ok(output) => {
            let mut body = json!({ "output": output, "task_id": report.task_id });
            if let Some(usage) = &report.usage {
                body["usage"] = json!(usage);
            }
            if let Some(cost) = report.cost {
                body["cost"] = json!(cost);
            }
            Json(body).into_response()
        }
        Err(failure) => {
            let mut body = failure.to_json();
            body["task_id"] = json!(report.task_id);
            let mut response = (status_of(&failure), Json(body)).into_response();
            if let TaskFailure::Busy { retry_after_s } = failure
                && let Ok(value) = HeaderValue::from_str(&retry_after_s.to_string())
            {
                response.headers_mut().insert(header::RETRY_AFTER, value);
            }
            response
        }
    }
}

async fn run(
    State(http): State<Http>,
    caller: Option<Extension<Caller>>,
    spiffe: Option<Extension<CallerSpiffe>>,
    delegation: Option<Extension<Delegated>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let origin = origin(caller, spiffe, delegation, &headers);
    run_response(
        http.pool
            .select(&body)
            .run(&body, origin, Live::default())
            .await,
    )
}

/// Sends the events of a run to an SSE channel, masked.
struct Forward {
    worker: Arc<Worker>,
    sender: mpsc::UnboundedSender<Event>,
}

impl Feature for Forward {
    fn on_event(&self, event: &AgentEvent) {
        if let Ok(text) = serde_json::to_string(event) {
            let _ = self.sender.send(
                Event::default()
                    .event("agent")
                    .data(self.worker.mask(&text)),
            );
        }
    }
}

async fn run_stream(
    State(http): State<Http>,
    caller: Option<Extension<Caller>>,
    spiffe: Option<Extension<CallerSpiffe>>,
    delegation: Option<Extension<Delegated>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let origin = origin(caller, spiffe, delegation, &headers);
    let worker = Arc::clone(http.pool.select(&body));
    let prepared = match worker.prepare(&body, origin).await {
        Ok(prepared) => prepared,
        Err(report) => return run_response(*report),
    };
    let (sender, receiver) = mpsc::unbounded_channel();
    let frames = sender.clone();
    let live = Live {
        feature: Some(Arc::new(Forward {
            worker: Arc::clone(&worker),
            sender: sender.clone(),
        })),
        frame_sink: Some(Arc::new(move |frame: &StreamFrame| {
            if let StreamFrame::TextDelta { text } = frame {
                let _ = frames.send(Event::default().event("text").data(worker.mask(text)));
            }
        })),
    };
    tokio::spawn(async move {
        let report = prepared.execute(live).await;
        let last = match report.result {
            Ok(output) => Event::default().event("output").json_data(json!({
                "output": output,
                "task_id": report.task_id,
                "usage": report.usage,
                "cost": report.cost,
            })),
            Err(failure) => {
                let mut body = failure.to_json();
                body["task_id"] = json!(report.task_id);
                Event::default().event("error").json_data(body)
            }
        };
        if let Ok(event) = last {
            let _ = sender.send(event);
        }
    });
    Sse::new(futures_util::stream::unfold(
        receiver,
        |mut receiver| async move {
            receiver
                .recv()
                .await
                .map(|event| (Ok::<_, Infallible>(event), receiver))
        },
    ))
    .into_response()
}

async fn card(State(http): State<Http>) -> Json<Value> {
    let name = http.pool.names().join(", ");
    Json(json!({
        "name": name,
        "description": format!(
            "ahornblatt worker '{name}': runs the agent spec that comes with the task, once, in a fresh session inside the envelope"
        ),
        "supportedInterfaces": [ {
            "url": format!("{}/a2a", http.public_url),
            "protocolBinding": "JSONRPC",
            "protocolVersion": PROTOCOL_VERSION
        } ],
        "version": env!("CARGO_PKG_VERSION"),
        "capabilities": { "streaming": true },
        "defaultInputModes": ["application/json"],
        "defaultOutputModes": ["text/plain", "application/json"],
        "skills": [ {
            "id": "run-spec",
            "name": "run-spec",
            "description": "Send { spec, input, context?, limits? } as a data part; the spec must stay inside the envelope.",
            "tags": ["ahornblatt", "worker"]
        } ]
    }))
}

/// JSON-RPC error with a stable `data.code`.
fn rpc_error(id: &Value, code: i64, message: &str, data: Option<Value>) -> Response {
    let mut error = json!({ "code": code, "message": message });
    if let Some(data) = data {
        error["data"] = data;
    }
    Json(json!({ "jsonrpc": "2.0", "id": id, "error": error })).into_response()
}

async fn rpc(
    State(http): State<Http>,
    caller: Option<Extension<Caller>>,
    spiffe: Option<Extension<CallerSpiffe>>,
    delegation: Option<Extension<Delegated>>,
    headers: HeaderMap,
    Json(request): Json<Value>,
) -> Response {
    let origin = origin(caller, spiffe, delegation, &headers);
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    let version = headers
        .get("A2A-Version")
        .and_then(|value| value.to_str().ok());
    if version.is_some_and(|version| version.split('.').next() != Some("1")) {
        return rpc_error(
            &id,
            -32009,
            "A2A version not supported (supported: 1.0)",
            None,
        );
    }
    let params = request.get("params").cloned().unwrap_or(Value::Null);
    match request["method"].as_str() {
        Some(method @ ("SendMessage" | "SendStreamingMessage")) => {
            let (message, body) = match task_of(&params) {
                Ok(task) => task,
                Err((message, code)) => {
                    return rpc_error(
                        &id,
                        -32602,
                        &message,
                        code.map(|code| json!({ "code": code })),
                    );
                }
            };
            let streaming = method == "SendStreamingMessage";
            http.send(id, origin, message, body, streaming).await
        }
        Some("GetTask") => {
            let owner = origin.user.as_deref();
            let found = params["id"]
                .as_str()
                .and_then(|task| http.tasks.lock().expect("A2A-Tasks").get(task, owner));
            match found {
                Some(task) => Json(success(&id, task)).into_response(),
                None => rpc_error(&id, -32001, "task not found", None),
            }
        }
        Some("CancelTask") => {
            let owner = origin.user.as_deref();
            let found = params["id"]
                .as_str()
                .and_then(|task| http.tasks.lock().expect("A2A-Tasks").get(task, owner));
            match found {
                Some(_) => rpc_error(&id, -32002, "task is finished and cannot be canceled", None),
                None => rpc_error(&id, -32001, "task not found or still running", None),
            }
        }
        Some(
            "ListTasks"
            | "SubscribeToTask"
            | "CreateTaskPushNotificationConfig"
            | "GetTaskPushNotificationConfig"
            | "ListTaskPushNotificationConfigs"
            | "DeleteTaskPushNotificationConfig"
            | "GetExtendedAgentCard",
        ) => rpc_error(&id, -32004, "method not supported by this service", None),
        _ => rpc_error(&id, -32601, "method not found", None),
    }
}

/// The message of the request and the task in its `data` part; a refusal is the error text and
/// the code of the error, if it has one.
fn task_of(params: &Value) -> Result<(Value, Value), (String, Option<&'static str>)> {
    let message = params
        .get("message")
        .ok_or_else(|| ("params.message is missing".to_owned(), None))?;
    if message.get("contextId").is_some_and(|id| !id.is_null()) {
        return Err((
            format!(
                "{}: a worker keeps no conversation; send the history in context.messages instead of a contextId",
                super::NO_CONTEXT
            ),
            Some(super::NO_CONTEXT),
        ));
    }
    if message.get("taskId").is_some_and(|id| !id.is_null()) {
        return Err((
            "a worker task cannot be continued: send a new task".to_owned(),
            None,
        ));
    }
    let body = message["parts"]
        .as_array()
        .into_iter()
        .flatten()
        .find_map(|part| part.get("data"))
        .ok_or_else(|| {
            (
                "the task goes in a `data` part: { spec, input, context?, limits? }".to_owned(),
                None,
            )
        })?;
    Ok((message.clone(), body.clone()))
}

/// The parts of a failed task: the error as text and as a data part with its code (and the
/// violations by pointer).
fn failure_parts(failure: &TaskFailure) -> Value {
    let mut data = json!({ "code": failure.code(), "message": failure.message() });
    if let TaskFailure::Violations(violations) = failure {
        data["violations"] = violations_json(violations);
    }
    json!([
        { "text": format!("{}: {}", failure.code(), failure.message()) },
        { "data": { "error": data }, "mediaType": "application/json" }
    ])
}

/// The task of `report` for A2A.
fn task_json(report: &TaskReport, user_message: &Value) -> Value {
    let (state, parts) = match &report.result {
        Ok(output) => ("TASK_STATE_COMPLETED", output_parts(output)),
        Err(failure @ TaskFailure::Busy { .. }) => ("TASK_STATE_REJECTED", failure_parts(failure)),
        Err(failure) => ("TASK_STATE_FAILED", failure_parts(failure)),
    };
    let reply = json!({
        "messageId": format!("message-{}", crate::approvals::new_id()),
        "contextId": report.task_id,
        "taskId": report.task_id,
        "role": "ROLE_AGENT",
        "parts": parts
    });
    let mut task = json!({
        "id": report.task_id,
        "contextId": report.task_id,
        "status": { "state": state, "timestamp": timestamp() },
        "history": [user_message, reply]
    });
    if report.result.is_ok() {
        task["artifacts"] = json!([ { "artifactId": "answer", "parts": parts } ]);
    } else {
        task["status"]["message"] = reply;
    }
    let mut metadata = json!({});
    if let Some(usage) = &report.usage {
        metadata["usage"] = json!(usage);
    }
    if let Some(cost) = report.cost {
        metadata["cost"] = json!(cost);
    }
    if metadata.as_object().is_some_and(|map| !map.is_empty()) {
        task["metadata"] = metadata;
    }
    task
}

impl Http {
    fn record(&self, owner: Option<&str>, task: &Value) {
        if let Some(id) = task["id"].as_str() {
            self.tasks.lock().expect("A2A-Tasks").insert(
                id.to_owned(),
                owner.map(str::to_owned),
                task.clone(),
            );
        }
    }

    async fn send(
        self,
        id: Value,
        origin: Origin,
        message: Value,
        body: Value,
        streaming: bool,
    ) -> Response {
        let owner = origin.user.clone();
        let worker = Arc::clone(self.pool.select(&body));
        let prepared = match worker.prepare(&body, origin.clone()).await {
            Ok(prepared) => prepared,
            // A refused task is a protocol error; the other failures are tasks that failed.
            Err(report) if matches!(report.result, Err(TaskFailure::Refused { .. })) => {
                let Err(TaskFailure::Refused { code, message }) = report.result else {
                    unreachable!("matched above")
                };
                return rpc_error(
                    &id,
                    -32602,
                    &format!("{code}: {message}"),
                    Some(json!({ "code": code })),
                );
            }
            Err(report) => {
                let task = task_json(&report, &message);
                self.record(owner.as_deref(), &task);
                return if streaming {
                    let events = vec![
                        json!({ "task": task }),
                        json!({ "statusUpdate": {
                            "taskId": task["id"], "contextId": task["contextId"],
                            "status": task["status"] } }),
                    ];
                    sse(id, events)
                } else {
                    Json(success(&id, json!({ "task": task }))).into_response()
                };
            }
        };
        if !streaming {
            let report = prepared.execute(Live::default()).await;
            let task = task_json(&report, &message);
            self.record(owner.as_deref(), &task);
            return Json(success(&id, json!({ "task": task }))).into_response();
        }
        let (sender, receiver) = mpsc::unbounded_channel::<Value>();
        let task_id = origin.task_id.clone();
        let _ = sender.send(json!({ "task": {
            "id": task_id,
            "contextId": task_id,
            "status": { "state": "TASK_STATE_WORKING", "timestamp": timestamp() },
            "history": [message]
        } }));
        let streamed = Arc::new(AtomicBool::new(false));
        let (deltas, streamed_deltas) = (sender.clone(), Arc::clone(&streamed));
        let delta_task = task_id.clone();
        let live = Live {
            feature: None,
            frame_sink: Some(Arc::new(move |frame: &StreamFrame| {
                if let StreamFrame::TextDelta { text } = frame {
                    streamed_deltas.store(true, Ordering::Relaxed);
                    let _ = deltas.send(json!({ "artifactUpdate": {
                        "taskId": delta_task,
                        "contextId": delta_task,
                        "artifact": { "artifactId": "answer", "parts": [ { "text": worker.mask(text) } ] },
                        "append": true
                    } }));
                }
            })),
        };
        let http = self;
        tokio::spawn(async move {
            let report = prepared.execute(live).await;
            let task = task_json(&report, &message);
            http.record(owner.as_deref(), &task);
            if let Some(artifact) = task["artifacts"].get(0)
                && !streamed.load(Ordering::Relaxed)
            {
                let _ = sender.send(json!({ "artifactUpdate": {
                    "taskId": task["id"], "contextId": task["contextId"],
                    "artifact": artifact, "lastChunk": true
                } }));
            }
            let _ = sender.send(json!({ "statusUpdate": {
                "taskId": task["id"], "contextId": task["contextId"], "status": task["status"]
            } }));
        });
        Sse::new(futures_util::stream::unfold(
            receiver,
            move |mut receiver| {
                let id = id.clone();
                async move {
                    let result = receiver.recv().await?;
                    let event = Event::default().data(success(&id, result).to_string());
                    Some((Ok::<_, Infallible>(event), receiver))
                }
            },
        ))
        .into_response()
    }
}

/// An SSE answer with the given results, one event each.
fn sse(id: Value, results: Vec<Value>) -> Response {
    Sse::new(futures_util::stream::iter(results.into_iter().map(
        move |result| Ok::<_, Infallible>(Event::default().data(success(&id, result).to_string())),
    )))
    .into_response()
}
