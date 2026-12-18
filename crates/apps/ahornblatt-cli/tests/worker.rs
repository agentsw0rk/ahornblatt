//! `ahornblatt worker serve` (ADR-0142 stage 2, F09.13): argument handling in-process, the
//! service itself through the real binary.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use ahornblatt_cli::{Captured, Io, run};
use ahornblatt_test::TestDir;
use serde_json::{Value, json};

fn ahornblatt(args: &[&str]) -> (ExitCode, Captured) {
    let (io, captured) = Io::captured();
    let code = run(
        std::iter::once("ahornblatt").chain(args.iter().copied()),
        &io,
    );
    (code, captured)
}

fn write(dir: &Path, name: &str, content: &Value) -> String {
    let file: PathBuf = dir.join(name);
    std::fs::write(&file, content.to_string()).unwrap();
    file.display().to_string()
}

fn task() -> Value {
    json!({
        "spec": { "spec_version": 1, "name": "summarize",
                  "model": { "provider": "ollama", "id": "m" },
                  "strategy": { "kind": "single_run" } },
        "input": "hello"
    })
}

#[test]
fn a_missing_envelope_file_is_named() {
    let (code, output) = ahornblatt(&["worker", "serve", "--envelope", "/nonexistent/env.json"]);

    assert_eq!(code, ExitCode::FAILURE);
    assert!(
        output.stderr().starts_with("/nonexistent/env.json: "),
        "{}",
        output.stderr()
    );
}

#[test]
fn an_envelope_that_fails_its_checks_is_refused_with_every_problem_and_its_pointer() {
    let dir = TestDir::new("worker-cli-bad");
    let file = write(
        dir.path(),
        "bad.json",
        &json!({ "models": ["no-colon", "ollama:*"], "concurrency": 0, "max_spec_bytes": 0 }),
    );

    let (code, output) = ahornblatt(&[
        "worker",
        "serve",
        "--envelope",
        &file,
        "--addr",
        "127.0.0.1:0",
    ]);

    assert_eq!(code, ExitCode::FAILURE);
    let error = output.stderr();
    assert!(error.contains("/models/0"), "{error}");
    assert!(error.contains("/concurrency"), "{error}");
    assert!(error.contains("/max_spec_bytes"), "{error}");
    assert!(!error.contains("/models/1"), "{error}");
}

#[test]
fn an_unknown_field_of_the_envelope_is_a_format_error_with_a_pointer() {
    let dir = TestDir::new("worker-cli-unknown");
    let file = write(
        dir.path(),
        "env.json",
        &json!({ "allow": { "root": true } }),
    );

    let (code, output) = ahornblatt(&["worker", "serve", "--envelope", &file]);

    assert_eq!(code, ExitCode::FAILURE);
    assert!(
        output.stderr().contains("/allow/root"),
        "{}",
        output.stderr()
    );
}

#[test]
fn a_worker_is_not_served_to_the_outside_without_a_token() {
    let dir = TestDir::new("worker-cli-open");
    let file = write(dir.path(), "env.json", &json!({ "models": ["ollama:*"] }));

    let (code, output) = ahornblatt(&[
        "worker",
        "serve",
        "--envelope",
        &file,
        "--addr",
        "0.0.0.0:0",
    ]);

    assert_eq!(code, ExitCode::FAILURE);
    assert!(
        output.stderr().contains("is reachable from outside"),
        "{}",
        output.stderr()
    );
}

#[test]
fn tool_packages_in_the_envelope_need_their_lockfile_next_to_it() {
    let dir = TestDir::new("worker-cli-nolock");
    let file = write(
        dir.path(),
        "env.json",
        &json!({ "models": ["ollama:*"], "tool_packages": [
            { "git": "https://example.com/tools.git", "path": "fetch", "tag": "fetch-v1.0.0" } ] }),
    );

    let (code, output) = ahornblatt(&[
        "worker",
        "serve",
        "--envelope",
        &file,
        "--addr",
        "127.0.0.1:0",
    ]);

    assert_eq!(code, ExitCode::FAILURE);
    assert!(
        output
            .stderr()
            .contains("ahornblatt.lock next to the envelope"),
        "{}",
        output.stderr()
    );
}

/// Starts `worker serve` as a process with the model stand-in; returns the child, the lines of
/// stderr and the base URL.
fn spawn(
    envelope: &str,
    llm: &str,
    extra: &[&str],
) -> (
    std::process::Child,
    BufReader<std::process::ChildStderr>,
    String,
) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_ahornblatt"))
        .args([
            "worker",
            "serve",
            "--envelope",
            envelope,
            "--addr",
            "127.0.0.1:0",
        ])
        .args(extra)
        .env("OLLAMA_HOST", llm)
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stderr = BufReader::new(child.stderr.take().unwrap());
    let mut line = String::new();
    stderr.read_line(&mut line).unwrap();
    let base = line.trim().rsplit(' ').next().unwrap().to_owned();
    (child, stderr, base)
}

#[tokio::test(flavor = "multi_thread")]
async fn serve_runs_a_task_with_its_own_spec_and_writes_one_audit_line() {
    use wiremock::matchers::path;
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let llm = MockServer::start().await;
    Mock::given(path("/api/chat"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "message": { "role": "assistant", "content": "Hello from the worker" }, "done": true
        })))
        .mount(&llm)
        .await;
    let dir = TestDir::new("worker-cli-serve");
    // The harness-shaped file works as well; the name comes from it.
    let file = write(
        dir.path(),
        "research.worker.json",
        &json!({ "version": 1, "name": "research-worker", "mode": "worker", "replicas": 2,
                 "worker": { "models": ["ollama:*"] } }),
    );
    let work = dir.join("tasks");
    let (mut child, mut stderr, base) =
        spawn(&file, &llm.uri(), &["--work-dir", work.to_str().unwrap()]);

    let client = reqwest::Client::new();
    let answer: Value = client
        .post(format!("{base}/run"))
        .json(&task())
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let mut refused = task();
    refused["spec"]["model"] = json!({ "provider": "openai", "id": "gpt-5" });
    let refusal = client
        .post(format!("{base}/run"))
        .json(&refused)
        .send()
        .await
        .unwrap();
    let refusal_status = refusal.status();
    let card: Value = reqwest::get(format!("{base}/.well-known/agent-card.json"))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let mut first = String::new();
    stderr.read_line(&mut first).unwrap();
    let mut second = String::new();
    stderr.read_line(&mut second).unwrap();
    child.kill().unwrap();
    child.wait().unwrap();

    assert_eq!(answer["output"], "Hello from the worker", "{answer}");
    assert_eq!(refusal_status, 422);
    assert_eq!(card["name"], "research-worker");
    let first: Value = serde_json::from_str(&first).unwrap();
    assert_eq!(first["event"], "worker_task");
    assert_eq!(first["envelope"], "research-worker");
    assert_eq!(first["outcome"], "completed");
    let second: Value = serde_json::from_str(&second).unwrap();
    assert_eq!(second["admit"]["verdict"], "refused");
    assert_eq!(
        std::fs::read_dir(&work).unwrap().count(),
        0,
        "no task directory is left"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn serve_asks_for_the_token_of_the_environment() {
    let llm = wiremock::MockServer::start().await;
    let dir = TestDir::new("worker-cli-token");
    let file = write(dir.path(), "env.json", &json!({ "models": ["ollama:*"] }));
    let mut child = Command::new(env!("CARGO_BIN_EXE_ahornblatt"))
        .args([
            "worker",
            "serve",
            "--envelope",
            &file,
            "--addr",
            "127.0.0.1:0",
        ])
        .env("OLLAMA_HOST", llm.uri())
        .env("AHORNBLATT_SERVER_TOKEN", "worker-token")
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(child.stderr.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let base = line.trim().rsplit(' ').next().unwrap().to_owned();

    let without = reqwest::Client::new()
        .post(format!("{base}/run"))
        .json(&task())
        .send()
        .await
        .unwrap()
        .status();
    child.kill().unwrap();
    child.wait().unwrap();

    assert_eq!(without, 401);
}

#[tokio::test(flavor = "multi_thread")]
async fn several_envelopes_are_one_pool_and_a_task_names_its_envelope() {
    use wiremock::matchers::path;
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let llm = MockServer::start().await;
    Mock::given(path("/api/chat"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "message": { "role": "assistant", "content": "pooled" }, "done": true
        })))
        .mount(&llm)
        .await;
    let dir = TestDir::new("worker-cli-pool");
    let research = write(
        dir.path(),
        "research.harness.json",
        &json!({ "version": 1, "name": "research", "mode": "worker",
                 "worker": { "models": ["ollama:*"] } }),
    );
    let summarizer = write(
        dir.path(),
        "summarizer.json",
        &json!({ "models": ["openai:*"] }),
    );
    let (mut child, _stderr, base) = spawn(&research, &llm.uri(), &["--envelope", &summarizer]);

    let post = |envelope: Option<&str>| {
        let mut body = task();
        if let Some(envelope) = envelope {
            body["envelope"] = json!(envelope);
        }
        let url = format!("{base}/run");
        async move {
            let response = reqwest::Client::new()
                .post(url)
                .json(&body)
                .send()
                .await
                .unwrap();
            (
                response.status().as_u16(),
                response.json::<Value>().await.unwrap(),
            )
        }
    };
    let (ok, answer) = post(Some("research")).await;
    let (outside, _) = post(Some("summarizer")).await;
    let (unknown, unknown_body) = post(Some("billing")).await;
    let (unnamed, unnamed_body) = post(None).await;
    child.kill().unwrap();
    child.wait().unwrap();

    assert_eq!((ok, answer["output"].as_str()), (200, Some("pooled")));
    assert_eq!(
        outside, 422,
        "the summarizer envelope allows no ollama model"
    );
    assert_eq!(
        (unknown, unknown_body["code"].as_str()),
        (400, Some("unknown_envelope"))
    );
    assert_eq!(
        (unnamed, unnamed_body["code"].as_str()),
        (400, Some("envelope_required"))
    );
}

#[test]
fn a_name_for_several_envelopes_and_a_pool_file_are_refused() {
    let dir = TestDir::new("worker-cli-pool-bad");
    let one = write(dir.path(), "a.json", &json!({ "models": ["ollama:*"] }));
    let two = write(dir.path(), "b.json", &json!({ "models": ["ollama:*"] }));
    let pool = write(
        dir.path(),
        "p.harness.json",
        &json!({ "version": 1, "name": "shared", "mode": "worker",
                 "pool": { "envelopes": ["a"] } }),
    );

    let (code, output) = ahornblatt(&[
        "worker",
        "serve",
        "--envelope",
        &one,
        "--envelope",
        &two,
        "--name",
        "x",
    ]);
    assert_eq!(code, ExitCode::FAILURE);
    assert!(
        output.stderr().contains("--name names one envelope"),
        "{}",
        output.stderr()
    );

    let (code, output) = ahornblatt(&["worker", "serve", "--envelope", &pool]);
    assert_eq!(code, ExitCode::FAILURE);
    assert!(
        output.stderr().contains("a pool is served by naming"),
        "{}",
        output.stderr()
    );
}

#[test]
fn package_catalogs_need_the_trusted_keys_next_to_the_envelope_and_a_known_signer() {
    let dir = TestDir::new("worker-cli-nokeys");
    let file = write(
        dir.path(),
        "env.json",
        &json!({ "models": ["ollama:*"], "package_catalogs": [
            { "git": "https://example.com/catalog", "signers": ["owner-tags"] } ] }),
    );
    let args = [
        "worker",
        "serve",
        "--envelope",
        &file,
        "--addr",
        "127.0.0.1:0",
    ];

    let (code, output) = ahornblatt(&args);

    assert_eq!(code, ExitCode::FAILURE);
    assert!(
        output.stderr().contains("allowed_signers"),
        "{}",
        output.stderr()
    );

    std::fs::write(dir.join("allowed_signers"), "owner-tags not-a-key\n").unwrap();
    let (code, output) = ahornblatt(&args);
    assert_eq!(code, ExitCode::FAILURE);
    assert!(
        output.stderr().contains("allowed_signers: line 1"),
        "{}",
        output.stderr()
    );
}

#[test]
fn a_catalog_host_the_tool_policy_does_not_allow_stops_the_start() {
    let dir = TestDir::new("worker-cli-policy-host");
    let file = write(
        dir.path(),
        "env.json",
        &json!({ "models": ["ollama:*"], "package_catalogs": [
            { "git": "https://example.com/catalog", "signers": ["owner-tags"] } ] }),
    );
    std::fs::write(
        dir.join("ahornblatt.toml"),
        "[tool_packages]\nallowed_git_hosts = [\"github.com/acme\"]\n",
    )
    .unwrap();

    let (code, output) = ahornblatt(&[
        "worker",
        "serve",
        "--envelope",
        &file,
        "--addr",
        "127.0.0.1:0",
    ]);

    assert_eq!(code, ExitCode::FAILURE);
    let stderr = output.stderr();
    assert!(
        stderr.contains("/package_catalogs/0/git") && stderr.contains("example.com/catalog"),
        "{stderr}"
    );
}

#[test]
fn a_policy_that_names_a_key_file_in_another_folder_cannot_travel_and_is_refused() {
    let dir = TestDir::new("worker-cli-policy-nested");
    let file = write(dir.path(), "env.json", &json!({ "models": ["ollama:*"] }));
    std::fs::create_dir_all(dir.join("keys")).unwrap();
    std::fs::write(dir.join("keys/own.pub"), "pem").unwrap();
    std::fs::write(
        dir.join("ahornblatt.toml"),
        "[tool_packages]\nrequire_signatures = true\noci_keys = [\"keys/own.pub\"]\n",
    )
    .unwrap();

    let (code, output) = ahornblatt(&[
        "worker",
        "serve",
        "--envelope",
        &file,
        "--addr",
        "127.0.0.1:0",
    ]);

    assert_eq!(code, ExitCode::FAILURE);
    assert!(
        output.stderr().contains("keys/own.pub")
            && output.stderr().contains("next to ahornblatt.toml"),
        "{}",
        output.stderr()
    );
}

#[test]
fn the_policy_next_to_the_envelope_applies_to_its_locked_tool_packages() {
    let dir = TestDir::new("worker-cli-policy-packages");
    let file = write(
        dir.path(),
        "env.json",
        &json!({ "models": ["ollama:*"], "tool_packages": [
            { "git": "https://example.com/tools.git", "path": "fetch", "tag": "fetch-v1.0.0" } ] }),
    );
    std::fs::write(
        dir.join("ahornblatt.lock"),
        "{\"lock_version\":1,\"packages\":{}}",
    )
    .unwrap();
    std::fs::write(
        dir.join("ahornblatt.toml"),
        "[tool_packages]\nallowed_git_hosts = [\"github.com/acme\"]\n",
    )
    .unwrap();

    let (code, output) = ahornblatt(&[
        "worker",
        "serve",
        "--envelope",
        &file,
        "--addr",
        "127.0.0.1:0",
    ]);

    assert_eq!(code, ExitCode::FAILURE);
    assert!(
        output
            .stderr()
            .contains("the tool packages of the envelope")
            && output.stderr().contains("example.com/tools.git"),
        "{}",
        output.stderr()
    );
}
