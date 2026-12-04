//! Tool ABI v2 (ADR-0135): one import, `ahornblatt::http_request`, only with a network grant.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use ahornblatt_sandbox::SandboxRuntime;
use ahornblatt_tools::{
    GuestHttpRequest, GuestHttpResponse, NetworkGrant, ToolArtifact, ToolDescriptor, ToolHttp,
    ToolRuntime,
};
use futures_executor::block_on;
use futures_util::future::BoxFuture;
use serde_json::json;

fn artifact(name: &str, wat: &str) -> ToolArtifact {
    ToolArtifact {
        name: name.into(),
        bytes: wat.as_bytes().to_vec(),
        hash: "test".into(),
    }
}

fn descriptor(name: &str) -> ToolDescriptor {
    ToolDescriptor {
        name: name.into(),
        description: "Test tool".into(),
        parameters: json!({ "type": "object" }),
    }
}

/// A network that must not be reached in these tests.
struct NoNetwork;

impl ToolHttp for NoNetwork {
    fn send<'a>(
        &'a self,
        _grant: &'a NetworkGrant,
        _request: GuestHttpRequest,
        _timeout: Duration,
    ) -> BoxFuture<'a, Result<GuestHttpResponse, String>> {
        Box::pin(async { Err("unexpected request".to_owned()) })
    }
}

fn grant() -> Arc<NetworkGrant> {
    Arc::new(NetworkGrant {
        allowed_hosts: vec!["api.example".into()],
        ..NetworkGrant::default()
    })
}

fn runtime_with(names: &[&str]) -> SandboxRuntime {
    let grants: BTreeMap<String, Arc<NetworkGrant>> = names
        .iter()
        .map(|name| ((*name).to_owned(), grant()))
        .collect();
    SandboxRuntime::with_network(Default::default(), Arc::new(NoNetwork), grants).unwrap()
}

/// Imports the host function but answers without calling it.
const V2_IDLE: &str = r#"(module
  (import "ahornblatt" "http_request" (func (param i32 i32) (result i64)))
  (memory (export "memory") 1)
  (data (i32.const 1024) "{\"ok\":\"v2 idle\"}")
  (func (export "gw_alloc") (param i32) (result i32) (i32.const 2048))
  (func (export "gw_call") (param i32 i32) (result i64)
    (i64.or (i64.shl (i64.const 1024) (i64.const 32)) (i64.const 16))))"#;

const V1_PONG: &str = r#"(module
  (memory (export "memory") 1)
  (data (i32.const 1024) "{\"ok\":\"pong\"}")
  (func (export "gw_alloc") (param i32) (result i32) (i32.const 2048))
  (func (export "gw_call") (param i32 i32) (result i64)
    (i64.or (i64.shl (i64.const 1024) (i64.const 32)) (i64.const 13))))"#;

fn module_importing(import: &str) -> String {
    format!(
        r#"(module
  {import}
  (memory (export "memory") 1)
  (func (export "gw_alloc") (param i32) (result i32) (i32.const 2048))
  (func (export "gw_call") (param i32 i32) (result i64) (i64.const 0)))"#
    )
}

fn refusal(runtime: &SandboxRuntime, name: &str, wat: &str) -> String {
    runtime
        .instantiate(&artifact(name, wat), descriptor(name))
        .err()
        .expect("module was loaded")
        .to_string()
}

#[test]
fn v1_and_v2_modules_run_side_by_side_on_one_runtime() {
    let runtime = runtime_with(&["idle"]);
    let v1 = runtime
        .instantiate(&artifact("pong", V1_PONG), descriptor("pong"))
        .unwrap();
    let v2 = runtime
        .instantiate(&artifact("idle", V2_IDLE), descriptor("idle"))
        .unwrap();

    assert_eq!(block_on(v1.call_json(json!({}))).unwrap(), "pong");
    assert_eq!(block_on(v2.call_json(json!({}))).unwrap(), "v2 idle");
    assert_eq!(block_on(v1.call_json(json!({}))).unwrap(), "pong");
}

#[test]
fn an_import_other_than_http_request_is_refused() {
    let runtime = runtime_with(&["x"]);
    let wat = module_importing(r#"(import "env" "foo" (func (param i32) (result i32)))"#);
    let error = refusal(&runtime, "x", &wat);
    assert!(error.contains("tool 'x' imports env::foo"), "{error}");
    assert!(
        error.contains("a tool may import only ahornblatt::http_request"),
        "{error}"
    );
}

#[test]
fn http_request_with_the_wrong_type_is_refused() {
    let runtime = runtime_with(&["x"]);
    let wat =
        module_importing(r#"(import "ahornblatt" "http_request" (func (param i32) (result i32)))"#);
    let error = refusal(&runtime, "x", &wat);
    assert!(
        error.contains("ahornblatt::http_request has the wrong type (expected (i32, i32) -> i64)"),
        "{error}"
    );
}

#[test]
fn a_memory_import_is_refused() {
    let runtime = runtime_with(&["x"]);
    let wat = r#"(module
  (import "ahornblatt" "memory" (memory 1))
  (func (export "gw_alloc") (param i32) (result i32) (i32.const 0))
  (func (export "gw_call") (param i32 i32) (result i64) (i64.const 0)))"#;
    let error = refusal(&runtime, "x", wat);
    assert!(error.contains("imports ahornblatt::memory"), "{error}");
}

#[test]
fn a_v2_module_without_a_grant_is_refused() {
    let runtime = runtime_with(&["other"]);
    let error = refusal(&runtime, "idle", V2_IDLE);
    assert!(
        error.contains(
            "tool 'idle' calls ahornblatt::http_request but the spec grants it no network access"
        ),
        "{error}"
    );
    assert!(error.contains("self_tools.network"), "{error}");
}

#[test]
fn a_runtime_without_a_network_refuses_v2_modules() {
    let error = refusal(&SandboxRuntime::new().unwrap(), "idle", V2_IDLE);
    assert!(error.contains("grants it no network access"), "{error}");
}

#[test]
fn the_fallback_grant_serves_tools_without_a_grant_of_their_own() {
    let runtime =
        SandboxRuntime::with_network(Default::default(), Arc::new(NoNetwork), BTreeMap::new())
            .unwrap()
            .with_fallback_grant(Some(grant()));
    let tool = runtime
        .instantiate(&artifact("made", V2_IDLE), descriptor("made"))
        .unwrap();
    assert_eq!(block_on(tool.call_json(json!({}))).unwrap(), "v2 idle");
}

#[test]
fn a_grant_for_a_v1_module_is_harmless() {
    let runtime = runtime_with(&["pong"]);
    let tool = runtime
        .instantiate(&artifact("pong", V1_PONG), descriptor("pong"))
        .unwrap();
    assert_eq!(block_on(tool.call_json(json!({}))).unwrap(), "pong");
}

// --- the request/response protocol (commit 9) ---

use std::sync::Mutex;

type Responder = Box<dyn Fn(&GuestHttpRequest) -> Result<GuestHttpResponse, String> + Send + Sync>;

/// A scripted network: records what it is asked and answers with `respond`.
struct Fake {
    requests: Mutex<Vec<(GuestHttpRequest, Duration)>>,
    respond: Responder,
}

impl Fake {
    fn new(
        respond: impl Fn(&GuestHttpRequest) -> Result<GuestHttpResponse, String> + Send + Sync + 'static,
    ) -> Arc<Self> {
        Arc::new(Self {
            requests: Mutex::new(Vec::new()),
            respond: Box::new(respond),
        })
    }

    fn count(&self) -> usize {
        self.requests.lock().unwrap().len()
    }
}

impl ToolHttp for Fake {
    fn send<'a>(
        &'a self,
        _grant: &'a NetworkGrant,
        request: GuestHttpRequest,
        timeout: Duration,
    ) -> BoxFuture<'a, Result<GuestHttpResponse, String>> {
        let answer = (self.respond)(&request);
        self.requests.lock().unwrap().push((request, timeout));
        Box::pin(async move { answer })
    }
}

fn ok_response(body: &str) -> Result<GuestHttpResponse, String> {
    Ok(GuestHttpResponse {
        status: 200,
        headers: vec![("content-type".into(), "text/plain".into())],
        body: body.as_bytes().to_vec(),
        truncated: false,
    })
}

fn runtime_for(fake: &Arc<Fake>, name: &str) -> SandboxRuntime {
    let grants = BTreeMap::from([(name.to_owned(), grant())]);
    SandboxRuntime::with_network(Default::default(), fake.clone(), grants).unwrap()
}

/// A module whose `gw_call` sends `request` (static data) `times` times and answers with the
/// host's last answer. The host's JSON is not a tool answer string, so a successful request ends
/// as "invalid tool answer: {...}" and an `err` ends as the tool error: both carry the text.
fn caller_module(request: &str, times: u32) -> String {
    let escaped = request.replace('\\', "\\\\").replace('"', "\\\"");
    format!(
        r#"(module
  (import "ahornblatt" "http_request" (func $http (param i32 i32) (result i64)))
  (memory (export "memory") 4)
  (data (i32.const 1024) "{escaped}")
  (global $next (mut i32) (i32.const 8192))
  (func (export "gw_alloc") (param $n i32) (result i32) (local $p i32)
    (local.set $p (global.get $next))
    (global.set $next (i32.add (global.get $next) (local.get $n)))
    (local.get $p))
  (func (export "gw_call") (param i32 i32) (result i64) (local $i i32) (local $r i64)
    (loop $again
      (local.set $r (call $http (i32.const 1024) (i32.const {len})))
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br_if $again (i32.lt_u (local.get $i) (i32.const {times}))))
    (local.get $r)))"#,
        len = request.len()
    )
}

fn call(runtime: &SandboxRuntime, name: &str, wat: &str) -> Result<String, String> {
    let tool = runtime
        .instantiate(&artifact(name, wat), descriptor(name))
        .unwrap();
    block_on(tool.call_json(json!({}))).map_err(|error| {
        error
            .to_string()
            .trim_start_matches("tool failed: ")
            .to_owned()
    })
}

#[test]
fn the_request_reaches_the_host_and_the_response_reaches_the_guest() {
    let fake = Fake::new(|_| ok_response("hello"));
    let request =
        r#"{"method":"post","url":"https://api.example/x","headers":[["A","b"]],"body":"data"}"#;
    let answer = call(&runtime_for(&fake, "t"), "t", &caller_module(request, 1)).unwrap_err();

    assert!(answer.starts_with("invalid tool answer: "), "{answer}");
    assert!(answer.contains(r#""status":200"#), "{answer}");
    assert!(answer.contains(r#""body":"hello""#), "{answer}");
    assert!(answer.contains(r#""base64":false"#), "{answer}");
    let seen = fake.requests.lock().unwrap();
    assert_eq!(seen.len(), 1);
    let (request, timeout) = &seen[0];
    assert_eq!(request.method, "POST");
    assert_eq!(request.url, "https://api.example/x");
    assert_eq!(request.headers, [("A".to_owned(), "b".to_owned())]);
    assert_eq!(request.body.as_deref(), Some("data"));
    assert_eq!(*timeout, Duration::from_secs(30));
}

#[test]
fn an_error_of_the_host_reaches_the_tool_as_its_error() {
    let fake = Fake::new(|_| Err("refused: host 'evil.example' is not granted".to_owned()));
    let error = call(
        &runtime_for(&fake, "t"),
        "t",
        &caller_module(r#"{"url":"https://evil.example/"}"#, 1),
    )
    .unwrap_err();
    assert_eq!(error, "refused: host 'evil.example' is not granted");
}

#[test]
fn a_request_that_is_not_json_is_an_error_for_the_tool_and_never_sent() {
    let fake = Fake::new(|_| ok_response("x"));
    let error = call(&runtime_for(&fake, "t"), "t", &caller_module("not json", 1)).unwrap_err();
    assert!(error.contains("not valid JSON"), "{error}");
    assert_eq!(fake.count(), 0);
}

#[test]
fn a_pointer_outside_the_memory_traps() {
    let fake = Fake::new(|_| ok_response("x"));
    let wat = r#"(module
  (import "ahornblatt" "http_request" (func $http (param i32 i32) (result i64)))
  (memory (export "memory") 1)
  (func (export "gw_alloc") (param i32) (result i32) (i32.const 2048))
  (func (export "gw_call") (param i32 i32) (result i64)
    (call $http (i32.const 65000) (i32.const 5000))))"#;
    let error = call(&runtime_for(&fake, "t"), "t", wat).unwrap_err();
    assert!(error.contains("out of bounds"), "{error}");
    assert_eq!(fake.count(), 0);
}

#[test]
fn a_request_above_two_mib_is_an_error_without_reading_it() {
    let fake = Fake::new(|_| ok_response("x"));
    let wat = r#"(module
  (import "ahornblatt" "http_request" (func $http (param i32 i32) (result i64)))
  (memory (export "memory") 1)
  (global $next (mut i32) (i32.const 8192))
  (func (export "gw_alloc") (param $n i32) (result i32) (local $p i32)
    (local.set $p (global.get $next))
    (global.set $next (i32.add (global.get $next) (local.get $n)))
    (local.get $p))
  (func (export "gw_call") (param i32 i32) (result i64)
    (call $http (i32.const 0) (i32.const 3000000))))"#;
    let error = call(&runtime_for(&fake, "t"), "t", wat).unwrap_err();
    assert!(error.contains("larger than 2 MiB"), "{error}");
    assert_eq!(fake.count(), 0);
}

#[test]
fn the_33rd_request_of_one_call_is_refused() {
    let fake = Fake::new(|_| ok_response("x"));
    let error = call(
        &runtime_for(&fake, "t"),
        "t",
        &caller_module(r#"{"url":"https://api.example/"}"#, 33),
    )
    .unwrap_err();
    assert!(
        error.contains("at most 32 requests per tool call"),
        "{error}"
    );
    assert_eq!(fake.count(), 32);
}

#[test]
fn a_new_call_starts_with_a_fresh_request_count() {
    let fake = Fake::new(|_| ok_response("x"));
    let runtime = runtime_for(&fake, "t");
    let wat = caller_module(r#"{"url":"https://api.example/"}"#, 32);
    let tool = runtime
        .instantiate(&artifact("t", &wat), descriptor("t"))
        .unwrap();
    for _ in 0..2 {
        let answer = block_on(tool.call_json(json!({}))).unwrap_err().to_string();
        assert!(answer.contains(r#""status":200"#), "{answer}");
    }
    assert_eq!(fake.count(), 64);
}

// --- time accounting and cancellation (commit 10) ---

use std::task::{Context, Poll};

fn runtime_with_time(fake: &Arc<Fake>, name: &str, time: Duration) -> SandboxRuntime {
    let grants = BTreeMap::from([(name.to_owned(), grant())]);
    SandboxRuntime::with_network(
        ahornblatt_sandbox::Limits {
            time: Some(time),
            ..Default::default()
        },
        fake.clone(),
        grants,
    )
    .unwrap()
}

/// Two requests one after the other without a loop, so the guest has no epoch check in between.
fn two_requests_module(request: &str) -> String {
    let escaped = request.replace('"', "\\\"");
    format!(
        r#"(module
  (import "ahornblatt" "http_request" (func $http (param i32 i32) (result i64)))
  (memory (export "memory") 4)
  (data (i32.const 1024) "{escaped}")
  (global $next (mut i32) (i32.const 8192))
  (func (export "gw_alloc") (param $n i32) (result i32) (local $p i32)
    (local.set $p (global.get $next))
    (global.set $next (i32.add (global.get $next) (local.get $n)))
    (local.get $p))
  (func (export "gw_call") (param i32 i32) (result i64)
    (drop (call $http (i32.const 1024) (i32.const {len})))
    (call $http (i32.const 1024) (i32.const {len}))))"#,
        len = request.len()
    )
}

#[test]
fn a_request_gets_at_most_the_time_the_tool_has_left() {
    let fake = Fake::new(|_| ok_response("x"));
    let runtime = runtime_with_time(&fake, "t", Duration::from_secs(2));
    call(
        &runtime,
        "t",
        &caller_module(r#"{"url":"https://api.example/"}"#, 1),
    )
    .unwrap_err();
    let timeout = fake.requests.lock().unwrap()[0].1;
    assert!(
        timeout <= Duration::from_secs(2) && timeout > Duration::from_millis(1000),
        "{timeout:?}"
    );
}

#[test]
fn no_request_is_sent_once_the_time_is_used_up() {
    let fake = Fake::new(|_| {
        std::thread::sleep(Duration::from_millis(150));
        ok_response("x")
    });
    let runtime = runtime_with_time(&fake, "t", Duration::from_millis(50));
    let error = call(
        &runtime,
        "t",
        &two_requests_module(r#"{"url":"https://api.example/"}"#),
    )
    .unwrap_err();
    // Either the host refuses the second request itself or the epoch trap stops the guest first;
    // in both cases nothing more is sent.
    assert!(error.contains("time limit"), "{error}");
    assert_eq!(fake.count(), 1);
}

#[test]
fn a_guest_that_runs_on_after_the_deadline_is_stopped() {
    let fake = Fake::new(|_| {
        std::thread::sleep(Duration::from_millis(150));
        ok_response("x")
    });
    let runtime = runtime_with_time(&fake, "t", Duration::from_millis(50));
    let error = call(
        &runtime,
        "t",
        &caller_module(r#"{"url":"https://api.example/"}"#, 3),
    )
    .unwrap_err();
    assert!(error.contains("ran longer than its time limit"), "{error}");
    assert_eq!(fake.count(), 1);
}

/// A network that never answers and notes when its request is dropped.
struct Never(Arc<std::sync::atomic::AtomicBool>);

struct NoteDrop(Arc<std::sync::atomic::AtomicBool>);

impl Drop for NoteDrop {
    fn drop(&mut self) {
        self.0.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

impl ToolHttp for Never {
    fn send<'a>(
        &'a self,
        _grant: &'a NetworkGrant,
        _request: GuestHttpRequest,
        _timeout: Duration,
    ) -> BoxFuture<'a, Result<GuestHttpResponse, String>> {
        let note = NoteDrop(self.0.clone());
        Box::pin(async move {
            let _note = note;
            futures_util::future::pending().await
        })
    }
}

#[test]
fn dropping_the_call_cancels_the_request_in_flight() {
    let dropped = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let grants = BTreeMap::from([("t".to_owned(), grant())]);
    let runtime =
        SandboxRuntime::with_network(Default::default(), Arc::new(Never(dropped.clone())), grants)
            .unwrap();
    let wat = caller_module(r#"{"url":"https://api.example/"}"#, 1);
    let tool = runtime
        .instantiate(&artifact("t", &wat), descriptor("t"))
        .unwrap();

    let mut call = tool.call_json(json!({}));
    let mut context = Context::from_waker(futures_util::task::noop_waker_ref());
    assert!(matches!(call.as_mut().poll(&mut context), Poll::Pending));
    assert!(!dropped.load(std::sync::atomic::Ordering::SeqCst));
    drop(call);

    assert!(dropped.load(std::sync::atomic::Ordering::SeqCst));
}

// --- masking (commit 11) ---

use ahornblatt_tools::HostHeaders;

fn secret_grant() -> Arc<NetworkGrant> {
    Arc::new(NetworkGrant {
        allowed_hosts: vec!["api.example".into()],
        headers: vec![HostHeaders {
            pattern: "api.example".into(),
            headers: vec![("Authorization".into(), "Bearer s3cr3t-token".into())],
        }],
        ..NetworkGrant::default()
    })
}

fn secret_runtime(fake: &Arc<Fake>, name: &str) -> SandboxRuntime {
    let grants = BTreeMap::from([(name.to_owned(), secret_grant())]);
    SandboxRuntime::with_network(Default::default(), fake.clone(), grants).unwrap()
}

#[test]
fn a_secret_echoed_by_the_server_never_reaches_the_guest() {
    let fake = Fake::new(|_| ok_response("you sent Bearer s3cr3t-token"));
    let answer = call(
        &secret_runtime(&fake, "t"),
        "t",
        &caller_module(r#"{"url":"https://api.example/"}"#, 1),
    )
    .unwrap_err();
    assert!(!answer.contains("s3cr3t"), "{answer}");
    assert!(answer.contains("you sent ***"), "{answer}");
}

#[test]
fn a_secret_in_an_error_of_the_host_is_masked() {
    let fake = Fake::new(|_| Err("proxy said: s3cr3t-token".to_owned()));
    let error = call(
        &secret_runtime(&fake, "t"),
        "t",
        &caller_module(r#"{"url":"https://api.example/"}"#, 1),
    )
    .unwrap_err();
    assert_eq!(error, "proxy said: ***");
}

#[test]
fn a_secret_in_the_output_of_the_tool_is_masked() {
    let fake = Fake::new(|_| ok_response("x"));
    let wat = r#"(module
  (import "ahornblatt" "http_request" (func (param i32 i32) (result i64)))
  (memory (export "memory") 1)
  (data (i32.const 1024) "{\"ok\":\"the token is s3cr3t-token\"}")
  (func (export "gw_alloc") (param i32) (result i32) (i32.const 2048))
  (func (export "gw_call") (param i32 i32) (result i64)
    (i64.or (i64.shl (i64.const 1024) (i64.const 32)) (i64.const 34))))"#;
    assert_eq!(
        call(&secret_runtime(&fake, "t"), "t", wat).unwrap(),
        "the token is ***"
    );
}

#[test]
fn a_secret_in_the_error_of_the_tool_is_masked() {
    let fake = Fake::new(|_| ok_response("x"));
    let wat = r#"(module
  (import "ahornblatt" "http_request" (func (param i32 i32) (result i64)))
  (memory (export "memory") 1)
  (data (i32.const 1024) "{\"err\":\"failed with s3cr3t-token\"}")
  (func (export "gw_alloc") (param i32) (result i32) (i32.const 2048))
  (func (export "gw_call") (param i32 i32) (result i64)
    (i64.or (i64.shl (i64.const 1024) (i64.const 32)) (i64.const 34))))"#;
    assert_eq!(
        call(&secret_runtime(&fake, "t"), "t", wat).unwrap_err(),
        "failed with ***"
    );
}
