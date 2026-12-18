//! `ahornblatt spec run --continue <run-id> --decision <text>` (ADR-0143 stage 5, F13.22),
//! tested from the outside against a model stand-in.

use ahornblatt_test::TestDir;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const UPGRADER: &str = "docs/user-guide/examples/15-definition/upgrader.json";
const ORDER: &str = r#"{ "goal": "Upgrade serde_json.", "acceptance_criteria": ["It builds."] }"#;
const DECISION: &str = "Use serde_json 1.0.200 only.";

fn workspace() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()
        .unwrap()
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// Model stand-in for `upgrader.json`: without a decision the run ends `blocked`, with the
/// decision it completes.
async fn upgrader_model() -> wiremock::MockServer {
    use wiremock::matchers::{body_string_contains, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let answer = |text: &str| {
        ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "message": { "role": "assistant", "content": text }, "done": true
        }))
    };
    let server = MockServer::start().await;
    for (needle, text) in [
        (
            "Pinned serde_json 1.0.200.",
            r#"{ "status": "completed", "summary": "Upgraded.", "criteria_met": [1], "open_issues": [] }"#,
        ),
        (DECISION, "Pinned serde_json 1.0.200."),
        (
            "Report the result of your work now",
            r#"{ "status": "blocked", "summary": "Stopped.", "open_issues": ["Which version?"],
                 "escalation": "The latest 1.x needs a new dependency. Options: pin 1.0.200 or add it." }"#,
        ),
    ] {
        Mock::given(path("/api/chat"))
            .and(body_string_contains(needle))
            .respond_with(answer(text))
            .mount(&server)
            .await;
    }
    Mock::given(path("/api/chat"))
        .respond_with(answer("working"))
        .mount(&server)
        .await;
    server
}

fn run(model: &wiremock::MockServer, spec: &str, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ahornblatt"))
        .args(["spec", "run", spec])
        .args(args)
        .current_dir(workspace())
        .env("OLLAMA_HOST", model.uri())
        .output()
        .unwrap()
}

fn runs_arg(runs: &Path) -> String {
    runs.display().to_string()
}

#[tokio::test(flavor = "multi_thread")]
async fn run_continues_a_blocked_run_with_a_decision() {
    let tmp = TestDir::new("cli");
    let runs = runs_arg(&tmp.join("runs"));
    let model = upgrader_model().await;
    let blocked = run(
        &model,
        UPGRADER,
        &[ORDER, "--run-id", "up-1", "--runs-dir", &runs],
    );
    assert!(blocked.status.success(), "{blocked:?}");
    assert!(stdout(&blocked).contains("\"blocked\""), "{blocked:?}");

    let done = run(
        &model,
        UPGRADER,
        &[
            "--continue",
            "up-1",
            "--decision",
            DECISION,
            "--runs-dir",
            &runs,
        ],
    );

    assert!(done.status.success(), "{done:?}");
    assert!(stdout(&done).contains("\"completed\""), "{done:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_that_did_not_end_blocked_cannot_be_continued() {
    let tmp = TestDir::new("cli");
    let runs = runs_arg(&tmp.join("runs"));
    let model = upgrader_model().await;
    run(
        &model,
        UPGRADER,
        &[ORDER, "--run-id", "up-1", "--runs-dir", &runs],
    );
    let args = [
        "--continue",
        "up-1",
        "--decision",
        DECISION,
        "--runs-dir",
        &runs,
    ];
    assert!(run(&model, UPGRADER, &args).status.success());

    let again = run(&model, UPGRADER, &args);

    assert!(!again.status.success(), "{again:?}");
    assert!(stderr(&again).contains("did not end blocked"), "{again:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn continuing_an_unknown_run_names_the_run_and_the_store() {
    let tmp = TestDir::new("cli");
    let runs = runs_arg(&tmp.join("runs"));
    let model = upgrader_model().await;

    let output = run(
        &model,
        UPGRADER,
        &[
            "--continue",
            "nope",
            "--decision",
            DECISION,
            "--runs-dir",
            &runs,
        ],
    );

    assert!(!output.status.success(), "{output:?}");
    assert!(stderr(&output).contains("nope"), "{output:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_spec_without_a_result_contract_cannot_be_continued() {
    let tmp = TestDir::new("cli");
    let runs = runs_arg(&tmp.join("runs"));
    let model = upgrader_model().await;

    let output = run(
        &model,
        "examples/specs/echo.json",
        &[
            "--continue",
            "x",
            "--decision",
            DECISION,
            "--runs-dir",
            &runs,
        ],
    );

    assert!(!output.status.success(), "{output:?}");
    assert!(stderr(&output).contains("definition.result"), "{output:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_blocked_run_prints_the_command_that_continues_it() {
    let tmp = TestDir::new("cli");
    let runs = runs_arg(&tmp.join("runs"));
    let model = upgrader_model().await;

    let blocked = run(
        &model,
        UPGRADER,
        &[ORDER, "--run-id", "up-1", "--runs-dir", &runs],
    );

    let hint = stderr(&blocked);
    assert!(
        hint.contains(&format!(
            "spec run {UPGRADER} --continue up-1 --decision \"<decision>\" --runs-dir {runs}"
        )),
        "{hint}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_blocked_run_without_a_store_says_how_to_get_one() {
    let model = upgrader_model().await;

    let blocked = run(&model, UPGRADER, &[ORDER]);

    assert!(blocked.status.success(), "{blocked:?}");
    assert!(stderr(&blocked).contains("--run-id"), "{blocked:?}");
}
