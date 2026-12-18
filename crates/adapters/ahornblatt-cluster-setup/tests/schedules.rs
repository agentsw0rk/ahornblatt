#![cfg(feature = "testing")]

//! `schedules`: the CronJobs of a harness, a paused agent, and what goes with an agent.

mod common;

use ahornblatt_cluster_setup::add::{AddRequest, add};
use ahornblatt_cluster_setup::schedules::{self, Wanted};
use ahornblatt_cluster_setup::{overview, remove};
use ahornblatt_k8s::kinds;
use ahornblatt_spec::Harness;
use serde_json::{Value, json};

const IMAGE: &str = "registry.example.com/ahornblatt:1.0";
const CRON_JOBS: &str = "/apis/batch/v1/namespaces/schedules/cronjobs/";

async fn agent() -> common::Env {
    let env = common::env();
    let request = AddRequest {
        agent: "alice".to_owned(),
        ..AddRequest::default()
    };
    add(&env.services, &request, &mut |_| {}).await.unwrap();
    env
}

fn harness(schedules: Value) -> Harness {
    Harness::parse(
        &json!({"version": 1, "name": "alice", "spec": "alice.json", "schedules": schedules})
            .to_string(),
    )
    .unwrap()
}

fn two() -> Harness {
    harness(json!([
        {"name": "morning", "cron": "@daily", "input": "a"},
        {"name": "off", "cron": "@hourly", "input": "b", "suspend": true}]))
}

async fn reconcile(env: &common::Env, harness: &Harness) {
    schedules::reconcile(
        &env.services.cluster,
        &env.services.settings,
        "alice",
        harness,
        Some(IMAGE),
        None,
        &mut |_| {},
    )
    .await
    .unwrap();
}

fn suspended(env: &common::Env, name: &str) -> Value {
    env.env.fake.object(&format!("{CRON_JOBS}{name}")).unwrap()["spec"]["suspend"].clone()
}

fn pause_deployment(env: &common::Env) {
    env.env.fake.insert(
        "/apis/apps/v1/namespaces/alice/deployments/alice",
        json!({"kind": "Deployment", "metadata": {"name": "alice",
            "annotations": {"ahornblatt.io/paused": "true"}}, "spec": {"replicas": 0}}),
    );
}

#[tokio::test]
async fn applying_for_a_paused_agent_writes_its_schedules_suspended() {
    let env = agent().await;
    pause_deployment(&env);

    reconcile(&env, &two()).await;

    assert_eq!(suspended(&env, "morning"), true);
    assert_eq!(suspended(&env, "off"), true);
}

#[tokio::test]
async fn applying_restores_a_suspend_changed_in_the_cluster() {
    let env = agent().await;
    reconcile(&env, &two()).await;
    env.services
        .cluster
        .patch(
            &kinds::CRON_JOB,
            Some("schedules"),
            "morning",
            &json!({"spec": {"suspend": true}}),
        )
        .await
        .unwrap();

    reconcile(&env, &two()).await;

    assert_eq!(suspended(&env, "morning"), false);
}

#[tokio::test]
async fn suspending_and_restoring_follow_the_harness_file() {
    let env = agent().await;
    reconcile(&env, &two()).await;

    schedules::suspend(&env.services.cluster, "alice")
        .await
        .unwrap();
    assert_eq!(suspended(&env, "morning"), true);
    assert_eq!(suspended(&env, "off"), true);

    // A schedule the file lists no longer stays suspended.
    let only_off = harness(json!([
        {"name": "off", "cron": "@hourly", "input": "b"}]));
    schedules::restore(&env.services.cluster, "alice", &only_off)
        .await
        .unwrap();
    assert_eq!(suspended(&env, "off"), false);
    assert_eq!(suspended(&env, "morning"), true);

    schedules::restore(&env.services.cluster, "alice", &two())
        .await
        .unwrap();
    assert_eq!(suspended(&env, "morning"), false);
    assert_eq!(suspended(&env, "off"), true);
}

async fn by_hand(env: &common::Env, name: &str) {
    let wanted = Wanted {
        name,
        agent: "alice",
        grant: None,
        cron: "@daily",
        time_zone: None,
        suspend: None,
        input: "x",
        harness: None,
    };
    schedules::write(
        &env.services.cluster,
        &env.services.settings,
        &wanted,
        IMAGE,
        None,
        &mut |_| {},
    )
    .await
    .unwrap();
}

fn exists(env: &common::Env, name: &str) -> bool {
    env.env.fake.object(&format!("{CRON_JOBS}{name}")).is_some()
}

fn callers(env: &common::Env) -> String {
    let map = env
        .env
        .fake
        .object("/api/v1/namespaces/alice/configmaps/ahornblatt-callers")
        .unwrap();
    map["data"]["callers.json"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn undeploying_an_agent_removes_its_harness_schedules_and_keeps_those_made_by_hand() {
    let env = agent().await;
    reconcile(&env, &two()).await;
    by_hand(&env, "mine").await;

    let plan = overview::plan_undeploy(&env.services.cluster, "alice", "alice", false)
        .await
        .unwrap();
    assert_eq!(plan.schedules, ["morning", "off"]);
    assert_eq!(plan.kept_schedules, ["mine"]);

    let steps = overview::execute_undeploy(&env.services.cluster, &plan, |_| {})
        .await
        .unwrap();

    assert!(!exists(&env, "morning") && !exists(&env, "off"));
    assert!(exists(&env, "mine"));
    assert!(!callers(&env).contains("/sa/morning"), "{}", callers(&env));
    assert!(callers(&env).contains("/sa/mine"), "{}", callers(&env));
    assert!(
        steps
            .iter()
            .any(|step| step.kind == "Schedule" && step.name == "morning"),
        "{steps:?}"
    );
}

#[tokio::test]
async fn removing_an_agent_removes_every_schedule_that_calls_it() {
    let env = agent().await;
    reconcile(&env, &two()).await;
    by_hand(&env, "mine").await;

    let plan = remove::plan(&env.services, "alice").await.unwrap();
    assert_eq!(plan.schedules, ["mine", "morning", "off"]);

    let steps = remove::execute(&env.services, &plan, false, |_| {})
        .await
        .unwrap();

    for name in ["mine", "morning", "off"] {
        assert!(!exists(&env, name), "{name}");
    }
    assert!(
        steps
            .iter()
            .any(|step| step.line == "schedule mine: deleted"),
        "{steps:?}"
    );
}

#[tokio::test]
async fn a_cron_job_that_is_not_what_the_entry_says_is_not_applied() {
    let env = agent().await;
    reconcile(&env, &two()).await;
    let job = env.env.fake.object(&format!("{CRON_JOBS}morning")).unwrap();
    let entry = two().schedules[0].clone();
    assert!(schedules::is_applied(&job, &entry, IMAGE, false));
    assert!(!schedules::is_applied(&job, &entry, "other:2", false));
    assert!(!schedules::is_applied(&job, &entry, IMAGE, true));
    for change in [
        json!({"cron": "@weekly"}),
        json!({"input": "b"}),
        json!({"time_zone": "UTC"}),
        json!({"suspend": true}),
        json!({"grant": "grt_0123456789abcdef0123456789abcdef"}),
    ] {
        let mut value = json!({"name": "morning", "cron": "@daily", "input": "a"});
        for (key, new) in change.as_object().unwrap() {
            value[key] = new.clone();
        }
        let changed = harness(json!([value])).schedules[0].clone();
        assert!(
            !schedules::is_applied(&job, &changed, IMAGE, false),
            "{change}"
        );
    }
}
