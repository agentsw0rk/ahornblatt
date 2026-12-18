//! Worker agents (ADR-0142 stage 2, F09.13): every task brings its spec and runs in a fresh
//! session inside the envelope.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use ahornblatt_agents::events::{AgentEvent, Feature};
use ahornblatt_host::config::MapEnv;
use ahornblatt_host::loader::AgentLoader;
use ahornblatt_server::worker::{self, AuditSink, Worker, WorkerOptions};
use ahornblatt_spec::WorkerEnvelope;
use ahornblatt_test::TestDir;
use ahornblatt_toolbuild::ToolBuilder;
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// A worker on a free port with a model stand-in (an Ollama server) and its audit lines.
struct Harness {
    url: String,
    worker: Arc<Worker>,
    llm: MockServer,
    audit: Arc<Mutex<Vec<String>>>,
    work: TestDir,
    _base: TestDir,
}

fn answer(text: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({
        "message": { "role": "assistant", "content": text }, "done": true
    }))
}

async fn start(envelope: Value) -> Harness {
    start_with(envelope, answer("done"), &[]).await
}

async fn start_with(envelope: Value, reply: ResponseTemplate, secrets: &[(&str, &str)]) -> Harness {
    start_replying(envelope, reply, secrets).await
}

/// Answers the requests one after the other, the last one for ever.
struct Script(Mutex<std::collections::VecDeque<ResponseTemplate>>);

impl wiremock::Respond for Script {
    fn respond(&self, _: &wiremock::Request) -> ResponseTemplate {
        let mut replies = self.0.lock().unwrap();
        if replies.len() > 1 {
            replies.pop_front().unwrap()
        } else {
            replies.front().unwrap().clone()
        }
    }
}

fn tool_call(name: &str, arguments: Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({
        "message": { "role": "assistant", "content": "",
                     "tool_calls": [ { "function": { "name": name, "arguments": arguments } } ] },
        "done": true
    }))
}

async fn start_replying(
    envelope: Value,
    reply: impl wiremock::Respond + 'static,
    secrets: &[(&str, &str)],
) -> Harness {
    start_full(envelope, reply, secrets, None).await
}

async fn start_full(
    envelope: Value,
    reply: impl wiremock::Respond + 'static,
    secrets: &[(&str, &str)],
    token: Option<&str>,
) -> Harness {
    start_loaded(envelope, reply, secrets, token, |loader| loader).await
}

async fn start_loaded(
    envelope: Value,
    reply: impl wiremock::Respond + 'static,
    secrets: &[(&str, &str)],
    token: Option<&str>,
    tweak: impl FnOnce(AgentLoader) -> AgentLoader,
) -> Harness {
    start_all(envelope, reply, secrets, token, tweak, false).await
}

async fn start_all(
    envelope: Value,
    reply: impl wiremock::Respond + 'static,
    secrets: &[(&str, &str)],
    token: Option<&str>,
    tweak: impl FnOnce(AgentLoader) -> AgentLoader,
    tool_lock: bool,
) -> Harness {
    let llm = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .respond_with(reply)
        .mount(&llm)
        .await;
    let base = TestDir::new("worker-base");
    let carried: Vec<std::path::PathBuf> = if tool_lock {
        std::fs::write(
            base.join("ahornblatt.lock"),
            "{\"lock_version\":1,\"packages\":{}}",
        )
        .unwrap();
        vec![base.join("ahornblatt.lock")]
    } else {
        Vec::new()
    };
    let work = TestDir::new("worker-tasks");
    let mut vars = vec![("OLLAMA_HOST", llm.uri())];
    vars.extend(secrets.iter().map(|(k, v)| (*k, v.to_string())));
    let vars: Vec<(String, String)> = vars.into_iter().map(|(k, v)| (k.to_owned(), v)).collect();
    let env = Arc::new(MapEnv::new(
        vars.iter().map(|(k, v)| (k.as_str(), v.as_str())),
    ));
    let audit: Arc<Mutex<Vec<String>>> = Arc::default();
    let sink = Arc::clone(&audit);
    let audit_sink: AuditSink =
        Arc::new(move |line: &str| sink.lock().unwrap().push(line.to_owned()));
    let worker = Worker::new(WorkerOptions {
        name: "research-worker".into(),
        envelope: WorkerEnvelope::parse(&envelope.to_string()).unwrap(),
        loader: tweak(AgentLoader::new(ToolBuilder::new(base.path())).with_env(env.clone())),
        env,
        work_dir: work.path().to_path_buf(),
        audit: audit_sink,
        carried: carried.clone(),
        releases: None,
    })
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    // The agent card names this address, so a caller that reads it finds the worker.
    let mut router = worker::http::router(Arc::clone(&worker), &url);
    if let Some(token) = token {
        router = ahornblatt_server::with_token(router, token);
    }
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    Harness {
        url,
        worker,
        llm,
        audit,
        work,
        _base: base,
    }
}

fn envelope() -> Value {
    json!({ "models": ["ollama:*"], "concurrency": 2, "queue": 2 })
}

fn spec() -> Value {
    json!({
        "spec_version": 1, "name": "summarize",
        "model": { "provider": "ollama", "id": "m" },
        "strategy": { "kind": "single_run" }
    })
}

fn task() -> Value {
    json!({ "spec": spec(), "input": "hello" })
}

impl Harness {
    async fn post(&self, route: &str, body: &Value) -> reqwest::Response {
        reqwest::Client::new()
            .post(format!("{}{route}", self.url))
            .json(body)
            .send()
            .await
            .unwrap()
    }

    async fn llm_calls(&self) -> usize {
        self.llm.received_requests().await.unwrap().len()
    }

    fn audit_lines(&self) -> Vec<Value> {
        self.audit
            .lock()
            .unwrap()
            .iter()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }
}

#[tokio::test]
async fn a_task_brings_its_spec_and_gets_the_result() {
    let worker = start(envelope()).await;

    let response = worker.post("/run", &task()).await;

    assert_eq!(response.status(), 200);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["output"], "done");
    assert!(body["task_id"].as_str().unwrap().starts_with("task-"));
    assert_eq!(worker.llm_calls().await, 1);
}

#[tokio::test]
async fn a_spec_outside_the_envelope_fails_before_any_model_call() {
    let worker = start(envelope()).await;
    let mut task = task();
    task["spec"]["model"] = json!({ "provider": "openai", "id": "gpt-5" });

    let response = worker.post("/run", &task).await;

    assert_eq!(response.status(), 422);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["code"], "admit_refused");
    let violations = body["violations"].as_array().unwrap();
    assert!(
        violations
            .iter()
            .any(|v| v["pointer"].as_str().unwrap().starts_with("/model")),
        "{body}"
    );
    assert_eq!(worker.llm_calls().await, 0);
}

#[tokio::test]
async fn a_context_id_is_refused_with_a_clear_error() {
    let worker = start(envelope()).await;
    let mut task = task();
    task["contextId"] = json!("ctx-1");

    let response = worker.post("/run", &task).await;

    assert_eq!(response.status(), 400);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["code"], "worker_tasks_have_no_context");
    assert_eq!(worker.llm_calls().await, 0);
}

#[tokio::test]
async fn a_task_names_the_envelope_of_the_worker_or_none() {
    let worker = start(envelope()).await;
    let mut named = task();
    named["envelope"] = json!("research-worker");
    let mut other = task();
    other["envelope"] = json!("summarizer");

    assert_eq!(worker.post("/run", &named).await.status(), 200);
    let refused = worker.post("/run", &other).await;

    assert_eq!(refused.status(), 400);
    let body: Value = refused.json().await.unwrap();
    assert_eq!(body["code"], "unknown_envelope");
    assert_eq!(worker.llm_calls().await, 1);
}

#[tokio::test]
async fn a_spec_over_max_spec_bytes_is_refused_before_it_is_read() {
    let mut small = envelope();
    small["max_spec_bytes"] = json!(100);
    let worker = start(small).await;

    let response = worker.post("/run", &task()).await;

    assert_eq!(response.status(), 422);
    let body: Value = response.json().await.unwrap();
    assert!(
        body["violations"][0]["message"]
            .as_str()
            .unwrap()
            .contains("max_spec_bytes")
    );
    assert_eq!(worker.llm_calls().await, 0);
}

#[tokio::test]
async fn the_audit_line_has_the_hash_and_the_verdict_but_not_the_spec() {
    let worker = start(envelope()).await;
    let mut task = task();
    task["spec"]["system_prompt"] = json!("TOPSECRET-PROMPT-TEXT");
    let mut refused = task.clone();
    refused["spec"]["model"] = json!({ "provider": "openai", "id": "gpt-5" });

    worker.post("/run", &task).await;
    worker.post("/run", &refused).await;

    let lines = worker.audit_lines();
    assert_eq!(lines.len(), 2);
    let ok = &lines[0];
    assert_eq!(ok["event"], "worker_task");
    assert_eq!(ok["envelope"], "research-worker");
    assert_eq!(ok["caller"], "anonymous");
    assert_eq!(ok["admit"]["verdict"], "admitted");
    assert_eq!(ok["outcome"], "completed");
    assert_eq!(ok["spec_sha256"].as_str().unwrap().len(), 64);
    assert!(ok["time"].as_str().unwrap().ends_with('Z'));
    let no = &lines[1];
    assert_eq!(no["admit"]["verdict"], "refused");
    assert_eq!(no["outcome"], "refused");
    assert!(
        no["admit"]["violations"][0]
            .as_str()
            .unwrap()
            .starts_with("/model")
    );
    assert_ne!(ok["spec_sha256"], no["spec_sha256"]);
    let all = worker.audit.lock().unwrap().join("\n");
    assert!(!all.contains("TOPSECRET"), "{all}");
}

#[tokio::test]
async fn log_specs_puts_the_spec_into_the_audit_line() {
    let mut logging = envelope();
    logging["log_specs"] = json!(true);
    let worker = start(logging).await;

    worker.post("/run", &task()).await;

    assert_eq!(worker.audit_lines()[0]["spec"]["name"], "summarize");
}

#[tokio::test]
async fn a_credential_value_never_reaches_the_result_or_the_audit_line() {
    let mut with_secret = envelope();
    with_secret["credentials"] = json!(["MY_TOKEN"]);
    let worker = start_with(
        with_secret,
        answer("the token is hunter2-secret"),
        &[("MY_TOKEN", "hunter2-secret")],
    )
    .await;

    let response = worker.post("/run", &task()).await;

    let body: Value = response.json().await.unwrap();
    assert_eq!(body["output"], "the token is ***");
    assert!(
        !worker
            .audit
            .lock()
            .unwrap()
            .join("")
            .contains("hunter2-secret")
    );
}

#[tokio::test]
async fn history_comes_only_from_the_context_and_nothing_is_kept_between_tasks() {
    let worker = start(envelope()).await;
    let mut first = task();
    first["input"] = json!("remember the word kumquat");
    first["context"] = json!({ "messages": [
        { "role": "user", "content": "earlier question about walnuts" },
        { "role": "assistant", "parts": [ { "type": "text", "text": "earlier answer" } ] }
    ] });

    assert_eq!(worker.post("/run", &first).await.status(), 200);
    assert_eq!(worker.post("/run", &task()).await.status(), 200);

    let requests = worker.llm.received_requests().await.unwrap();
    let text = |index: usize| String::from_utf8(requests[index].body.clone()).unwrap();
    assert!(text(0).contains("walnuts"), "{}", text(0));
    assert!(
        !text(1).contains("walnuts") && !text(1).contains("kumquat"),
        "{}",
        text(1)
    );
    assert_eq!(
        std::fs::read_dir(worker.work.path()).unwrap().count(),
        0,
        "temp directories are removed"
    );
}

fn limited() -> Value {
    json!({
        "models": ["ollama:*"],
        "limits": { "max_cost": 0.5, "max_steps": 10, "max_tokens": 1000, "max_duration_s": 30 }
    })
}

#[tokio::test]
async fn task_limits_are_the_lower_of_the_task_and_the_envelope() {
    let worker = start(limited()).await;
    let mut lower = task();
    lower["spec"]["limits"] = json!({ "max_steps": 3, "max_cost": 5.0 });
    lower["limits"] = json!({ "max_tokens": 200, "max_duration_s": 5 });
    let mut none = task();
    none["limits"] = json!({ "max_steps": 99 });

    let (limits, seconds) = worker.worker.limits_for(&lower).unwrap();
    let limits = limits.unwrap();
    assert_eq!(limits.max_steps, Some(3));
    assert_eq!(limits.max_cost, Some(0.5));
    assert_eq!(limits.max_tokens, Some(200));
    assert_eq!(seconds, Some(5));

    let (limits, seconds) = worker.worker.limits_for(&none).unwrap();
    assert_eq!(limits.unwrap().max_steps, Some(10));
    assert_eq!(seconds, Some(30));
}

#[tokio::test]
async fn a_task_that_runs_past_max_duration_is_failed_and_cleaned_up() {
    let mut envelope = envelope();
    envelope["limits"] = json!({ "max_duration_s": 1 });
    let worker = start_with(
        envelope,
        answer("late").set_delay(Duration::from_secs(5)),
        &[],
    )
    .await;

    let started = std::time::Instant::now();
    let response = worker.post("/run", &task()).await;

    assert!(started.elapsed() < Duration::from_secs(4));
    assert_eq!(response.status(), 504);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["code"], "max_duration_exceeded");
    assert_eq!(std::fs::read_dir(worker.work.path()).unwrap().count(), 0);
    assert_eq!(worker.audit_lines()[0]["outcome"], "timed_out");
}

#[tokio::test]
async fn concurrency_and_queue_are_bounded_and_the_rest_is_busy() {
    let mut envelope = envelope();
    envelope["concurrency"] = json!(1);
    envelope["queue"] = json!(1);
    let worker = start_with(
        envelope,
        answer("slow").set_delay(Duration::from_millis(500)),
        &[],
    )
    .await;
    let call = || async { worker.post("/run", &task()).await };

    let (a, b, c) = tokio::join!(call(), call(), call());

    let mut statuses = [
        a.status().as_u16(),
        b.status().as_u16(),
        c.status().as_u16(),
    ];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 200, 503]);
    let busy = [a, b, c].into_iter().find(|r| r.status() == 503).unwrap();
    assert_eq!(busy.headers()["retry-after"], "1");
    let body: Value = busy.json().await.unwrap();
    assert_eq!(body["code"], "busy");
    assert_eq!(worker.llm_calls().await, 2);
    let outcomes: Vec<_> = worker
        .audit_lines()
        .iter()
        .map(|line| line["outcome"].as_str().unwrap().to_owned())
        .collect();
    assert!(
        outcomes.contains(&"rejected_busy".to_owned()),
        "{outcomes:?}"
    );
}

/// An A2A request with the task as the data part of the message.
fn a2a(method: &str, body: &Value, extra: Value) -> Value {
    let mut message = json!({
        "messageId": "m-1", "role": "ROLE_USER",
        "parts": [ { "data": body, "mediaType": "application/json" } ]
    });
    for (key, value) in extra.as_object().unwrap() {
        message[key] = value.clone();
    }
    json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": { "message": message } })
}

#[tokio::test]
async fn the_a2a_data_part_and_run_take_the_same_body_and_give_the_same_result() {
    let worker = start(envelope()).await;

    let via_run: Value = worker.post("/run", &task()).await.json().await.unwrap();
    let reply: Value = worker
        .post("/a2a", &a2a("SendMessage", &task(), json!({})))
        .await
        .json()
        .await
        .unwrap();

    let task = &reply["result"]["task"];
    assert_eq!(task["status"]["state"], "TASK_STATE_COMPLETED", "{reply}");
    assert_eq!(task["artifacts"][0]["parts"][0]["text"], via_run["output"]);
    let id = task["id"].as_str().unwrap();
    assert!(id.starts_with("task-"));
    let fetched: Value = worker
        .post(
            "/a2a",
            &json!({ "jsonrpc": "2.0", "id": 2, "method": "GetTask", "params": { "id": id } }),
        )
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(fetched["result"]["id"], id);
    assert_eq!(worker.audit_lines().len(), 2);
}

#[tokio::test]
async fn a_streamed_a2a_task_ends_with_the_final_status() {
    let worker = start(envelope()).await;

    let response = worker
        .post("/a2a", &a2a("SendStreamingMessage", &task(), json!({})))
        .await;

    let text = response.text().await.unwrap();
    assert!(text.contains("TASK_STATE_WORKING"), "{text}");
    assert!(
        text.contains("\"lastChunk\":true") || text.contains("\"append\":true"),
        "{text}"
    );
    assert!(
        text.trim_end()
            .lines()
            .last()
            .unwrap()
            .contains("TASK_STATE_COMPLETED"),
        "{text}"
    );
}

#[tokio::test]
async fn run_stream_sends_the_events_and_ends_with_the_output() {
    let worker = start(envelope()).await;

    let response = worker.post("/run/stream", &task()).await;
    assert_eq!(response.status(), 200);
    let text = response.text().await.unwrap();

    assert!(text.contains("event: agent"), "{text}");
    assert!(
        text.contains("agent_starting") || text.contains("AgentStarting"),
        "{text}"
    );
    assert!(text.contains("event: output"), "{text}");
    assert!(text.contains("\"task_id\":\"task-"), "{text}");
    let mut refused = task();
    refused["spec"]["model"] = json!({ "provider": "openai", "id": "gpt-5" });
    assert_eq!(worker.post("/run/stream", &refused).await.status(), 422);
}

#[tokio::test]
async fn violations_fail_the_a2a_task_with_a_data_part_before_any_model_call() {
    let worker = start(envelope()).await;
    let mut task = task();
    task["spec"]["model"] = json!({ "provider": "openai", "id": "gpt-5" });

    let reply: Value = worker
        .post("/a2a", &a2a("SendMessage", &task, json!({})))
        .await
        .json()
        .await
        .unwrap();

    let status = &reply["result"]["task"]["status"];
    assert_eq!(status["state"], "TASK_STATE_FAILED", "{reply}");
    let error = &status["message"]["parts"][1]["data"]["error"];
    assert_eq!(error["code"], "admit_refused");
    assert!(
        error["violations"][0]["pointer"]
            .as_str()
            .unwrap()
            .starts_with("/model")
    );
    assert_eq!(worker.llm_calls().await, 0);
}

#[tokio::test]
async fn an_a2a_message_with_a_context_id_is_refused_with_the_code() {
    let worker = start(envelope()).await;

    let reply: Value = worker
        .post(
            "/a2a",
            &a2a("SendMessage", &task(), json!({ "contextId": "ctx-1" })),
        )
        .await
        .json()
        .await
        .unwrap();

    assert_eq!(reply["error"]["code"], -32602, "{reply}");
    assert_eq!(
        reply["error"]["data"]["code"],
        "worker_tasks_have_no_context"
    );
    assert_eq!(worker.llm_calls().await, 0);
}

#[tokio::test]
async fn a_busy_worker_rejects_the_a2a_task() {
    let mut envelope = envelope();
    envelope["concurrency"] = json!(1);
    envelope["queue"] = json!(0);
    let worker = start_with(
        envelope,
        answer("slow").set_delay(Duration::from_millis(500)),
        &[],
    )
    .await;
    let call = || async {
        worker
            .post("/a2a", &a2a("SendMessage", &task(), json!({})))
            .await
            .json::<Value>()
            .await
            .unwrap()
    };

    let (a, b) = tokio::join!(call(), call());

    let mut states = [
        a["result"]["task"]["status"]["state"]
            .as_str()
            .unwrap()
            .to_owned(),
        b["result"]["task"]["status"]["state"]
            .as_str()
            .unwrap()
            .to_owned(),
    ];
    states.sort();
    assert_eq!(states, ["TASK_STATE_COMPLETED", "TASK_STATE_REJECTED"]);
}

#[tokio::test]
async fn the_server_token_guards_a_worker_like_any_other_service() {
    let worker = start_full(envelope(), answer("done"), &[], Some("good-token")).await;
    let client = reqwest::Client::new();
    let send = |token: Option<&str>| {
        let mut request = client.post(format!("{}/run", worker.url)).json(&task());
        if let Some(token) = token {
            request = request.bearer_auth(token);
        }
        request.send()
    };

    assert_eq!(send(None).await.unwrap().status(), 401);
    assert_eq!(send(Some("wrong")).await.unwrap().status(), 401);
    assert_eq!(send(Some("good-token")).await.unwrap().status(), 200);
    assert_eq!(worker.llm_calls().await, 1);
    let lines = worker.audit_lines();
    assert_eq!(lines.len(), 1, "a refused request is not a task");
    assert_eq!(lines[0]["caller"], "service");
    let health = client
        .get(format!("{}/health", worker.url))
        .send()
        .await
        .unwrap();
    assert_eq!(health.status(), 200);
}

#[tokio::test]
async fn file_tools_work_in_a_directory_of_the_task_that_is_gone_afterwards() {
    let mut envelope = envelope();
    envelope["builtin_tools"] = json!(["file"]);
    let writes = Script(Mutex::new(
        [
            tool_call(
                "write_file",
                json!({ "path": "note.txt", "content": "kumquat" }),
            ),
            answer("written"),
            tool_call("list_directory", json!({ "path": "." })),
            answer("listed"),
        ]
        .into(),
    ));
    let worker = start_replying(envelope, writes, &[]).await;
    let mut task = task();
    task["spec"]["builtin_tools"] = json!({ "tools": ["write_file", "list_directory"] });

    let first: Value = worker.post("/run", &task).await.json().await.unwrap();
    let second: Value = worker.post("/run", &task).await.json().await.unwrap();

    assert_eq!(first["output"], "written", "{first}");
    assert_eq!(second["output"], "listed", "{second}");
    let requests = worker.llm.received_requests().await.unwrap();
    let written = String::from_utf8(requests[1].body.clone()).unwrap();
    assert!(
        written.contains("note.txt") && !written.contains("rror"),
        "{written}"
    );
    let last = String::from_utf8(requests[3].body.clone()).unwrap();
    assert!(
        !last.contains("note.txt"),
        "the second task saw the first one's file: {last}"
    );
    assert_eq!(std::fs::read_dir(worker.work.path()).unwrap().count(), 0);
}

#[tokio::test]
async fn a_task_cannot_choose_the_root_of_its_file_tools() {
    let mut envelope = envelope();
    envelope["builtin_tools"] = json!(["file"]);
    let worker = start(envelope).await;
    let mut task = task();
    task["spec"]["builtin_tools"] = json!({ "tools": ["read_file"], "root": "elsewhere" });

    let response = worker.post("/run", &task).await;

    assert_eq!(response.status(), 422);
    assert_eq!(worker.llm_calls().await, 0);
}

/// Remembers the events it sees.
#[derive(Default)]
struct Events(Mutex<Vec<AgentEvent>>);

impl Feature for Events {
    fn on_event(&self, event: &AgentEvent) {
        self.0.lock().unwrap().push(event.clone());
    }
}

#[tokio::test]
async fn events_and_spans_carry_the_task_the_envelope_the_spec_hash_and_the_callers_trace() {
    use ahornblatt_otel::OtelFeature;
    use opentelemetry::global::BoxedTracer;
    use opentelemetry::trace::TracerProvider;
    use opentelemetry_sdk::trace::{InMemorySpanExporter, SdkTracerProvider};

    let exporter = InMemorySpanExporter::default();
    let provider = SdkTracerProvider::builder()
        .with_simple_exporter(exporter.clone())
        .build();
    let tracer = provider.tracer("test");
    let worker = start_loaded(envelope(), answer("done"), &[], None, move |loader| {
        loader.with_agent_features(Arc::new(move |spec: &ahornblatt_spec::AgentSpec| {
            vec![Arc::new(OtelFeature::new(
                BoxedTracer::new(Box::new(tracer.clone())),
                &spec.name,
            )) as Arc<dyn Feature>]
        }))
    })
    .await;
    let trace_id = "4bf92f3577b34da6a3ce929d0e0e4736";

    let response = reqwest::Client::new()
        .post(format!("{}/run", worker.url))
        .header("traceparent", format!("00-{trace_id}-00f067aa0ba902b7-01"))
        .json(&task())
        .send()
        .await
        .unwrap();

    let body: Value = response.json().await.unwrap();
    let task_id = body["task_id"].as_str().unwrap();
    let spans = exporter.get_finished_spans().unwrap();
    let span = spans
        .iter()
        .find(|span| span.name == "invoke_agent summarize")
        .unwrap();
    let attribute = |name: &str| {
        span.attributes
            .iter()
            .find(|kv| kv.key.as_str() == name)
            .map(|kv| kv.value.to_string())
    };
    assert_eq!(attribute("worker.task_id").as_deref(), Some(task_id));
    assert_eq!(
        attribute("worker.envelope").as_deref(),
        Some("research-worker")
    );
    let audit = worker.audit_lines();
    assert_eq!(
        attribute("worker.spec_sha256").as_deref(),
        audit[0]["spec_sha256"].as_str()
    );
    assert_eq!(span.span_context.trace_id().to_string(), trace_id);
}

#[tokio::test]
async fn the_events_of_a_run_name_the_worker_task() {
    use ahornblatt_server::worker::{Live, Origin};

    let worker = start(envelope()).await;
    let events = Arc::new(Events::default());

    let report = worker
        .worker
        .run(
            &task(),
            Origin::new("task-fixed", "test"),
            Live {
                feature: Some(events.clone()),
                frame_sink: None,
            },
        )
        .await;

    assert_eq!(report.result.unwrap(), "done");
    let starting = events
        .0
        .lock()
        .unwrap()
        .iter()
        .find_map(|event| match event {
            AgentEvent::AgentStarting { worker, .. } => worker.clone(),
            _ => None,
        })
        .expect("agent_starting names the worker task");
    assert_eq!(starting.task_id, "task-fixed");
    assert_eq!(starting.envelope, "research-worker");
    assert_eq!(
        starting.spec_sha256,
        worker.audit_lines()[0]["spec_sha256"].as_str().unwrap()
    );
}

#[tokio::test]
async fn the_files_of_the_operator_are_in_every_task_directory() {
    let mut envelope = envelope();
    envelope["builtin_tools"] = json!(["file"]);
    let replies = Script(Mutex::new(
        [
            tool_call("list_directory", json!({ "path": "." })),
            answer("listed"),
        ]
        .into(),
    ));
    let worker = start_all(envelope, replies, &[], None, |loader| loader, true).await;
    let mut task = task();
    task["spec"]["builtin_tools"] = json!({ "tools": ["list_directory"] });

    let reply: Value = worker.post("/run", &task).await.json().await.unwrap();

    assert_eq!(reply["output"], "listed", "{reply}");
    let requests = worker.llm.received_requests().await.unwrap();
    let listing = String::from_utf8(requests[1].body.clone()).unwrap();
    assert!(listing.contains("ahornblatt.lock"), "{listing}");
}

/// A pod that serves several envelopes (ADR-0142 D4, stage 3): the audit lines and the model
/// stand-in are shared.
struct Pod {
    url: String,
    llm: MockServer,
    audit: Arc<Mutex<Vec<String>>>,
    _dirs: (TestDir, TestDir),
}

async fn start_pool(envelopes: &[(&str, Value)]) -> Pod {
    let llm = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .respond_with(answer("pooled"))
        .mount(&llm)
        .await;
    let (base, work) = (TestDir::new("pool-base"), TestDir::new("pool-tasks"));
    let env = Arc::new(MapEnv::new([("OLLAMA_HOST", llm.uri().as_str())]));
    let audit: Arc<Mutex<Vec<String>>> = Arc::default();
    let workers = envelopes
        .iter()
        .map(|(name, envelope)| {
            let sink = Arc::clone(&audit);
            Worker::new(WorkerOptions {
                name: (*name).into(),
                envelope: WorkerEnvelope::parse(&envelope.to_string()).unwrap(),
                loader: AgentLoader::new(ToolBuilder::new(base.path())).with_env(env.clone()),
                env: env.clone(),
                work_dir: work.join(name),
                audit: Arc::new(move |line: &str| sink.lock().unwrap().push(line.to_owned())),
                carried: Vec::new(),
                releases: None,
            })
            .unwrap()
        })
        .collect();
    let pool = ahornblatt_server::worker::WorkerPool::new(workers).unwrap();
    let router = worker::http::pool_router(pool, "http://pool.test");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    Pod {
        url,
        llm,
        audit,
        _dirs: (base, work),
    }
}

impl Pod {
    async fn run(&self, body: &Value) -> (u16, Value) {
        let response = reqwest::Client::new()
            .post(format!("{}/run", self.url))
            .json(body)
            .send()
            .await
            .unwrap();
        (response.status().as_u16(), response.json().await.unwrap())
    }
}

fn named(envelope: &str) -> Value {
    let mut task = task();
    task["envelope"] = json!(envelope);
    task
}

#[tokio::test]
async fn a_pool_runs_a_task_in_the_envelope_it_names() {
    let pod = start_pool(&[
        ("research", json!({ "models": ["ollama:m"] })),
        ("summarizer", json!({ "models": ["ollama:other"] })),
    ])
    .await;

    let (research, body) = pod.run(&named("research")).await;
    let (summarizer, refused) = pod.run(&named("summarizer")).await;

    assert_eq!(research, 200, "{body}");
    assert_eq!(body["output"], "pooled");
    // The spec is inside one envelope and outside the other: each task is bound to its own.
    assert_eq!(summarizer, 422);
    assert_eq!(refused["code"], "admit_refused");
    assert_eq!(pod.llm.received_requests().await.unwrap().len(), 1);
}

#[tokio::test]
async fn a_pool_refuses_an_unknown_or_missing_envelope_before_admit_with_an_audit_line() {
    let pod = start_pool(&[
        ("research", json!({ "models": ["ollama:m"] })),
        ("summarizer", json!({ "models": ["ollama:m"] })),
    ])
    .await;

    let (unknown_status, unknown) = pod.run(&named("billing")).await;
    let (missing_status, missing) = pod.run(&task()).await;

    assert_eq!((unknown_status, missing_status), (400, 400));
    assert_eq!(unknown["code"], "unknown_envelope");
    assert!(
        unknown["error"]
            .as_str()
            .unwrap()
            .contains("research, summarizer"),
        "{unknown}"
    );
    assert_eq!(missing["code"], "envelope_required");
    assert_eq!(pod.llm.received_requests().await.unwrap().len(), 0);
    let lines = pod.audit.lock().unwrap().clone();
    assert_eq!(lines.len(), 2);
    for line in lines {
        let line: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(line["outcome"], "refused");
        assert!(line["admit"]["violations"].as_array().unwrap().is_empty());
    }
}

#[tokio::test]
async fn a_pool_of_one_envelope_takes_tasks_without_a_name() {
    let pod = start_pool(&[("research", json!({ "models": ["ollama:m"] }))]).await;

    let (status, body) = pod.run(&task()).await;

    assert_eq!(status, 200, "{body}");
}

/// ADR-0142 stage 5: an agent calls the worker through an `agent_tools` entry with
/// `worker_spec`; the spec of its own tree is the task, the worker runs it in its envelope.
#[tokio::test]
async fn a_caller_sends_its_worker_spec_with_every_call_and_the_worker_checks_it() {
    let script = Script(Mutex::new(
        vec![
            tool_call("digest", json!({ "request": "A very long text" })),
            answer("SHORT"),
            answer("The worker says SHORT"),
        ]
        .into(),
    ));
    let worker = start_replying(envelope(), script, &[]).await;
    let dir = TestDir::new("worker-caller");
    std::fs::write(
        dir.join("digest.json"),
        json!({
            "spec_version": 1, "name": "digest", "model": { "provider": "ollama", "id": "small" },
            "system_prompt": "Summarize the text.", "strategy": { "kind": "single_run" }
        })
        .to_string(),
    )
    .unwrap();
    let root = dir.join("caller.json");
    std::fs::write(
        &root,
        json!({
            "spec_version": 1, "name": "caller", "model": { "provider": "ollama", "id": "m" },
            "strategy": { "kind": "single_run" },
            "agent_tools": { "digest": { "url": worker.url, "worker_spec": "digest.json",
                "description": "Summarises a text" } }
        })
        .to_string(),
    )
    .unwrap();
    let env = Arc::new(MapEnv::new([("OLLAMA_HOST", worker.llm.uri().as_str())]));
    let loader = AgentLoader::new(ToolBuilder::new(dir.path())).with_env(env);

    let (_, agent) = loader.load(&root, None).await.unwrap();
    let output = agent
        .run_with(
            json!("summarize this"),
            ahornblatt_interpreter::RunExtras::default(),
        )
        .await
        .unwrap();

    assert_eq!(output, json!("The worker says SHORT"));
    let lines = worker.audit_lines();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(lines[0]["outcome"], "completed");
    let requests = worker.llm.received_requests().await.unwrap();
    let worker_request: Value = serde_json::from_slice(&requests[1].body).unwrap();
    assert_eq!(worker_request["model"], "small");
    assert!(
        worker_request.to_string().contains("A very long text"),
        "{worker_request}"
    );
}

#[test]
fn an_empty_pool_is_refused() {
    assert!(ahornblatt_server::worker::WorkerPool::new(Vec::new()).is_err());
}
