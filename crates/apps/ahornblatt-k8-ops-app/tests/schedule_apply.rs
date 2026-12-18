//! `schedule apply --harness` (ADR-0148, F14.73) against a fake Kubernetes API server: the
//! CronJobs of a harness are made to match its `schedules`.

mod common;

use ahornblatt_k8s::testing::DeploymentOutcome;
use ahornblatt_test::TestDir;
use common::{Env, env};
use serde_json::{Value, json};

const IMAGE: &str = "registry.example.com/ahornblatt:1.0";
const CRON_JOBS: &str = "/apis/batch/v1/namespaces/schedules/cronjobs/";
const CALLERS: &str = "/api/v1/namespaces/coordinator/configmaps/ahornblatt-callers";
const COORDINATOR: &str = "spiffe://agentswork.de/ns/coordinator/sa/coordinator";
const MORNING: &str = "spiffe://agentswork.de/ns/schedules/sa/morning";

async fn prepared() -> Env {
    let env = env();
    env.prepare().await;
    let run = env.run(&["agent", "add", "coordinator"], "").await;
    assert_eq!(run.code, 0, "{}", run.all());
    env
}

/// The harness file of `coordinator` with these schedules.
fn harness(dir: &TestDir, schedules: Value) -> String {
    let file = dir.join("coordinator.harness.json");
    let harness = json!({"version": 1, "name": "coordinator", "spec": "coordinator.json",
        "schedules": schedules});
    std::fs::write(&file, harness.to_string()).unwrap();
    file.display().to_string()
}

async fn apply(env: &Env, file: &str) -> common::Run {
    env.run(
        &["schedule", "apply", "--harness", file, "--image", IMAGE],
        "",
    )
    .await
}

fn cron_job(env: &Env, name: &str) -> Option<Value> {
    env.fake.object(&format!("{CRON_JOBS}{name}"))
}

fn command(job: &Value) -> Value {
    job["spec"]["jobTemplate"]["spec"]["template"]["spec"]["containers"][0]["command"].clone()
}

fn callers(env: &Env) -> Value {
    let map = env.fake.object(CALLERS).unwrap();
    serde_json::from_str(map["data"]["callers.json"].as_str().unwrap()).unwrap()
}

async fn deploy(env: &Env, file: &str, extra: &[&str]) -> common::Run {
    let mut args = vec![
        "agent",
        "deploy",
        "--harness",
        file,
        "--image",
        "registry.example.com/agent:1.0",
    ];
    args.extend(extra);
    env.fake
        .set_deployment_outcome(DeploymentOutcome::Ready("listening\n".into()));
    env.run(&args, "").await
}

#[tokio::test]
async fn a_deploy_of_the_harness_applies_its_schedules_too() {
    let env = prepared().await;
    let dir = TestDir::new("deploy-schedules");
    let file = harness(
        &dir,
        json!([{"name": "morning", "cron": "@daily", "input": "a"}]),
    );

    let run = deploy(&env, &file, &["--schedule-image", IMAGE]).await;

    assert_eq!(run.code, 0, "{}", run.all());
    let job = cron_job(&env, "morning").expect("CronJob");
    assert_eq!(
        job["spec"]["jobTemplate"]["spec"]["template"]["spec"]["containers"][0]["image"],
        IMAGE
    );
}

#[tokio::test]
async fn a_deploy_without_the_schedule_image_is_refused_before_any_write() {
    let env = prepared().await;
    let dir = TestDir::new("deploy-no-image");
    let file = harness(
        &dir,
        json!([{"name": "morning", "cron": "@daily", "input": "a"}]),
    );

    let run = deploy(&env, &file, &[]).await;

    assert_eq!(run.code, 1, "{}", run.all());
    assert!(run.err.contains("give --schedule-image"), "{}", run.err);
    assert!(
        env.fake
            .object("/apis/apps/v1/namespaces/coordinator/deployments/coordinator")
            .is_none()
    );
}

#[tokio::test]
async fn a_deploy_removes_dropped_schedules_and_a_render_only_names_them() {
    let env = prepared().await;
    let dir = TestDir::new("deploy-render");
    let file = harness(
        &dir,
        json!([{"name": "morning", "cron": "@daily", "input": "a"}]),
    );

    let render = deploy(&env, &file, &["--render"]).await;

    assert_eq!(render.code, 0, "{}", render.all());
    assert!(!render.out.contains("CronJob"), "{}", render.out);
    assert!(render.err.contains("`schedule apply`"), "{}", render.err);
    assert!(cron_job(&env, "morning").is_none());

    assert_eq!(apply(&env, &file).await.code, 0);
    harness(&dir, json!([]));
    let run = deploy(&env, &file, &[]).await;
    assert_eq!(run.code, 0, "{}", run.all());
    assert!(cron_job(&env, "morning").is_none(), "{}", run.out);
}

#[tokio::test]
async fn a_schedule_without_a_grant_calls_the_agent_as_itself() {
    let env = prepared().await;
    let dir = TestDir::new("apply-no-grant");
    let file = harness(
        &dir,
        json!([{"name": "morning", "cron": "0 6 * * *", "time_zone": "Europe/Berlin",
            "input": "Report."}]),
    );

    let run = apply(&env, &file).await;

    assert_eq!(run.code, 0, "{}", run.all());
    let job = cron_job(&env, "morning").expect("CronJob");
    assert_eq!(job["spec"]["schedule"], "0 6 * * *");
    assert_eq!(job["spec"]["timeZone"], "Europe/Berlin");
    assert_eq!(job["spec"]["suspend"], false);
    assert_eq!(
        job["metadata"]["labels"]["ahornblatt.io/harness"],
        "coordinator"
    );
    assert!(job["metadata"]["annotations"]["ahornblatt.io/grant"].is_null());
    assert_eq!(
        command(&job),
        json!([
            "ahornblatt",
            "call",
            "https://coordinator.coordinator.svc:8443/run",
            "--spiffe-id",
            COORDINATOR,
            "--input",
            "Report."
        ])
    );
    assert_eq!(callers(&env)[MORNING], "schedule-morning");
    assert!(!run.out.contains("identity"), "{}", run.out);
}

const GRANT: &str = "grt_0123456789abcdef0123456789abcdef";

#[tokio::test]
async fn applying_again_changes_only_what_the_file_changed() {
    let env = prepared().await;
    let dir = TestDir::new("apply-update");
    let file = harness(
        &dir,
        json!([{"name": "morning", "cron": "0 6 * * *", "input": "Report."}]),
    );
    apply(&env, &file).await;
    let again = apply(&env, &file).await;
    assert!(!again.out.contains(": created"), "{}", again.out);
    assert!(!again.out.contains(": updated"), "{}", again.out);

    harness(
        &dir,
        json!([{"name": "morning", "cron": "0 7 * * *", "input": "Report.", "grant": GRANT,
            "suspend": true}]),
    );
    let run = apply(&env, &file).await;

    assert_eq!(run.code, 0, "{}", run.all());
    let job = cron_job(&env, "morning").unwrap();
    assert_eq!(job["spec"]["schedule"], "0 7 * * *");
    assert_eq!(job["spec"]["suspend"], true);
    assert_eq!(job["metadata"]["annotations"]["ahornblatt.io/grant"], GRANT);
    assert!(command(&job).as_array().unwrap().contains(&json!(GRANT)));
    assert!(run.out.contains("identity"), "{}", run.out);
}

#[tokio::test]
async fn a_schedule_that_left_the_file_is_removed_and_a_hand_made_one_stays() {
    let env = prepared().await;
    let dir = TestDir::new("apply-remove");
    let by_hand = env
        .run(
            &[
                "schedule",
                "add",
                "by-hand",
                "--agent",
                "coordinator",
                "--grant",
                GRANT,
                "--cron",
                "@daily",
                "--input",
                "x",
                "--image",
                IMAGE,
            ],
            "",
        )
        .await;
    assert_eq!(by_hand.code, 0, "{}", by_hand.all());
    let file = harness(
        &dir,
        json!([{"name": "morning", "cron": "@daily", "input": "a"},
            {"name": "evening", "cron": "@daily", "input": "b"}]),
    );
    apply(&env, &file).await;

    harness(
        &dir,
        json!([{"name": "evening", "cron": "@daily", "input": "b"}]),
    );
    let run = apply(&env, &file).await;

    assert_eq!(run.code, 0, "{}", run.all());
    assert!(cron_job(&env, "morning").is_none(), "{}", run.out);
    assert!(cron_job(&env, "evening").is_some());
    assert!(cron_job(&env, "by-hand").is_some());
    assert!(callers(&env)[MORNING].is_null());
    assert!(
        env.fake
            .object("/apis/spire.spiffe.io/v1alpha1/clusterspiffeids/ahornblatt-schedule-morning")
            .is_none()
    );
}

#[tokio::test]
async fn only_entries_need_an_image_and_an_empty_list_removes_all() {
    let env = prepared().await;
    let dir = TestDir::new("apply-image");
    let file = harness(
        &dir,
        json!([{"name": "morning", "cron": "@daily", "input": "a"}]),
    );

    let run = env
        .run(&["schedule", "apply", "--harness", &file], "")
        .await;

    assert_eq!(run.code, 1, "{}", run.all());
    assert!(run.err.contains("give --image"), "{}", run.err);
    assert!(env.fake.object("/api/v1/namespaces/schedules").is_none());

    apply(&env, &file).await;
    harness(&dir, json!([]));
    let run = env
        .run(&["schedule", "apply", "--harness", &file], "")
        .await;

    assert_eq!(run.code, 0, "{}", run.all());
    assert!(cron_job(&env, "morning").is_none(), "{}", run.out);
}

#[tokio::test]
async fn an_unknown_time_zone_or_agent_is_refused_before_any_write() {
    let env = prepared().await;
    let dir = TestDir::new("apply-refused");
    let file = harness(
        &dir,
        json!([{"name": "morning", "cron": "@daily", "input": "a",
            "time_zone": "Europe/Berln"}]),
    );

    let run = apply(&env, &file).await;

    assert_eq!(run.code, 1, "{}", run.all());
    assert!(
        run.err
            .contains("/schedules/0/time_zone: 'Europe/Berln' is not a time zone"),
        "{}",
        run.err
    );
    let absent = dir.join("absent.harness.json");
    std::fs::write(
        &absent,
        json!({"version": 1, "name": "absent", "spec": "absent.json",
            "schedules": [{"name": "morning", "cron": "@daily", "input": "a"}]})
        .to_string(),
    )
    .unwrap();
    let run = apply(&env, absent.to_str().unwrap()).await;
    assert_eq!(run.code, 1, "{}", run.all());
    assert!(run.err.contains("agent absent not found"), "{}", run.err);
    assert!(env.fake.object("/api/v1/namespaces/schedules").is_none());
}

#[tokio::test]
async fn the_agent_of_another_project_gets_no_schedules() {
    let env = env();
    env.prepare().await;
    let owner = "github.com/acme/other#coordinator.harness.json";
    let run = env
        .run(&["agent", "add", "coordinator", "--owner", owner], "")
        .await;
    assert_eq!(run.code, 0, "{}", run.all());
    let dir = TestDir::new("apply-owner");
    let file = harness(
        &dir,
        json!([{"name": "morning", "cron": "@daily", "input": "a"}]),
    );

    let run = apply(&env, &file).await;

    assert_eq!(run.code, 1, "{}", run.all());
    assert!(
        run.err
            .contains(&format!("agent coordinator belongs to {owner}")),
        "{}",
        run.err
    );
    assert!(env.fake.object("/api/v1/namespaces/schedules").is_none());
}

#[tokio::test]
async fn the_input_reaches_the_agent_as_written() {
    let env = prepared().await;
    let dir = TestDir::new("apply-input");
    let file = harness(
        &dir,
        json!([{"name": "morning", "cron": "@daily", "input": "- cost of $(SPIFFE_FETCH_TIMEOUT) in $"}]),
    );

    let run = apply(&env, &file).await;

    assert_eq!(run.code, 0, "{}", run.all());
    // Kubernetes expands `$(NAME)` and reads `$$` as `$`; the CLI would read a leading `-` as a flag.
    assert_eq!(
        command(&cron_job(&env, "morning").unwrap())
            .as_array()
            .unwrap()
            .last(),
        Some(&json!("--input=- cost of $$(SPIFFE_FETCH_TIMEOUT) in $$"))
    );
}

#[tokio::test]
async fn list_names_the_origin_and_the_hand_commands_respect_it() {
    let env = prepared().await;
    let dir = TestDir::new("apply-origin");
    let file = harness(
        &dir,
        json!([{"name": "morning", "cron": "@daily", "input": "a", "time_zone": "UTC"}]),
    );
    apply(&env, &file).await;
    let add = |name: &'static str| {
        [
            "schedule",
            "add",
            name,
            "--agent",
            "coordinator",
            "--grant",
            GRANT,
            "--cron",
            "@daily",
            "--input",
            "x",
            "--image",
            IMAGE,
        ]
    };
    assert_eq!(env.run(&add("by-hand"), "").await.code, 0);

    let list = env.run(&["schedule", "list"], "").await;

    let line = |name: &str| {
        let start = format!("{name}  ");
        let mut lines = list.out.lines();
        lines
            .find(|line| line.starts_with(&start))
            .unwrap()
            .to_owned()
    };
    assert!(
        line("morning").ends_with("  from the harness of coordinator"),
        "{}",
        list.out
    );
    assert!(line("morning").contains("grant -"), "{}", list.out);
    assert!(line("by-hand").ends_with("  made by hand"), "{}", list.out);
    let json = env.run(&["schedule", "list", "--json"], "").await;
    let json: Value = serde_json::from_str(json.out.trim()).unwrap();
    let harnesses: Vec<(&str, &Value)> = json["schedules"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| (row["name"].as_str().unwrap(), &row["harness"]))
        .collect();
    assert!(
        harnesses.contains(&("morning", &json!("coordinator"))),
        "{harnesses:?}"
    );
    assert!(
        harnesses.contains(&("by-hand", &Value::Null)),
        "{harnesses:?}"
    );

    let taken = env.run(&add("morning"), "").await;
    assert_eq!(taken.code, 1, "{}", taken.all());
    assert!(
        taken
            .err
            .contains("schedule morning belongs to the harness of agent coordinator"),
        "{}",
        taken.err
    );
    let removed = env.run(&["schedule", "remove", "morning"], "").await;
    assert_eq!(removed.code, 0, "{}", removed.all());
    assert!(removed.out.contains("creates it again"), "{}", removed.out);
}

#[tokio::test]
async fn run_now_works_for_the_longest_name_a_harness_allows() {
    let env = prepared().await;
    let dir = TestDir::new("apply-long-name");
    let name = "a".repeat(52);
    let file = harness(
        &dir,
        json!([{"name": name, "cron": "@daily", "input": "a"}]),
    );
    apply(&env, &file).await;

    let run = env.run(&["schedule", "run-now", &name], "").await;

    assert_eq!(run.code, 0, "{}", run.all());
    let jobs = env.fake.paths("/apis/batch/v1/namespaces/schedules/jobs/");
    let job = jobs.iter().find(|path| path.contains("-manual-")).unwrap();
    let job = job.rsplit('/').next().unwrap();
    assert!(job.len() <= 63, "{job} ({} characters)", job.len());
}

#[tokio::test]
async fn a_name_of_a_hand_made_schedule_or_of_another_harness_is_refused_before_any_write() {
    let env = prepared().await;
    assert_eq!(env.run(&["agent", "add", "reviewer"], "").await.code, 0);
    let dir = TestDir::new("apply-clash");
    let by_hand = env
        .run(
            &[
                "schedule",
                "add",
                "morning",
                "--agent",
                "coordinator",
                "--grant",
                GRANT,
                "--cron",
                "@daily",
                "--input",
                "x",
                "--image",
                IMAGE,
            ],
            "",
        )
        .await;
    assert_eq!(by_hand.code, 0, "{}", by_hand.all());
    let other = TestDir::new("apply-clash-other");
    let theirs = other.join("reviewer.harness.json");
    std::fs::write(
        &theirs,
        json!({"version": 1, "name": "reviewer", "spec": "reviewer.json",
            "schedules": [{"name": "weekly", "cron": "@weekly", "input": "x"}]})
        .to_string(),
    )
    .unwrap();
    let run = apply(&env, theirs.to_str().unwrap()).await;
    assert_eq!(run.code, 0, "{}", run.all());

    for (name, expected) in [
        ("morning", "was made by hand"),
        ("weekly", "belongs to the harness of agent reviewer"),
    ] {
        let file = harness(
            &dir,
            json!([{"name": "first", "cron": "@daily", "input": "a"},
                {"name": name, "cron": "@daily", "input": "b"}]),
        );

        let run = apply(&env, &file).await;

        assert_eq!(run.code, 1, "{}", run.all());
        assert!(
            run.err.contains(&format!("schedule {name} {expected}"))
                && run.err.contains("choose another name"),
            "{}",
            run.err
        );
        assert!(cron_job(&env, "first").is_none(), "{}", run.out);
    }
    let job = cron_job(&env, "morning").unwrap();
    assert_eq!(command(&job).as_array().unwrap().last(), Some(&json!("x")));
}
