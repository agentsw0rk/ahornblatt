//! `doctor --live`: the measured NetworkPolicy enforcement in the place of the warning.

mod common;

use ahornblatt_k8s::testing::{DeploymentOutcome, JobOutcome};
use common::{Env, env};
use serde_json::Value;

const IMAGE: &str = "registry.example/ahornblatt-agent:1";
const PROBE_NAMESPACE: &str = "/api/v1/namespaces/ahornblatt-netpol-check";

const ENFORCED: &str = "PROBE reviewer 8080 open\nPROBE reviewer 8443 closed\n";
const NOT_ENFORCED: &str = "PROBE reviewer 8080 open\nPROBE reviewer 8443 open\n";

/// `reviewer` is deployed (so it has its NetworkPolicy).
async fn deployed() -> Env {
    let env = env();
    env.prepare().await;
    assert_eq!(env.run(&["agent", "add", "reviewer"], "").await.code, 0);
    env.fake
        .set_deployment_outcome(DeploymentOutcome::Ready("listening\n".into()));
    let run = env
        .run(&["agent", "deploy", "reviewer", "--image", IMAGE], "")
        .await;
    assert_eq!(run.code, 0, "{}", run.all());
    env
}

#[tokio::test]
async fn without_live_nothing_is_probed() {
    let env = deployed().await;
    let run = env.run(&["doctor"], "").await;

    assert!(
        run.out
            .contains("does not say whether the cluster enforces"),
        "{}",
        run.out
    );
    assert!(env.fake.created_jobs().is_empty());
}

#[tokio::test]
async fn live_replaces_the_warning_by_the_measured_result_and_cleans_up() {
    let env = deployed().await;
    env.fake
        .set_job_outcome(JobOutcome::Succeeds(ENFORCED.into()));

    let run = env.run(&["doctor", "--live"], "").await;

    assert_eq!(run.code, 0, "{}", run.out);
    assert!(!run.out.contains("does not say whether"), "{}", run.out);
    assert!(
        run.out.contains("  ok    NetworkPolicy enforcement: measured: ahornblatt-mtls-callers is enforced for reviewer"),
        "{}",
        run.out
    );
    assert!(
        run.out
            .contains("        reviewer: enforced: the mTLS port 8443"),
        "{}",
        run.out
    );
    assert_eq!(env.fake.created_jobs().len(), 1);
    assert!(
        env.fake.object(PROBE_NAMESPACE).is_none(),
        "the probe namespace is deleted again"
    );
}

#[tokio::test]
async fn live_fails_the_doctor_when_the_policy_is_not_enforced() {
    let env = deployed().await;
    env.fake
        .set_job_outcome(JobOutcome::Succeeds(NOT_ENFORCED.into()));

    let run = env.run(&["doctor", "--live"], "").await;

    assert_eq!(run.code, 1);
    assert!(run.out.contains("  fail  NetworkPolicy enforcement: measured: ahornblatt-mtls-callers is NOT enforced for reviewer"), "{}", run.out);
    assert!(
        run.out
            .contains("        next: use a network plugin that enforces"),
        "{}",
        run.out
    );
}

#[tokio::test]
async fn live_json_has_the_row_with_the_agents() {
    let env = deployed().await;
    env.fake
        .set_job_outcome(JobOutcome::Succeeds(ENFORCED.into()));

    let run = env.run(&["doctor", "--live", "--json"], "").await;

    let rows: Vec<Value> = serde_json::from_str(&run.out).unwrap();
    let row = rows
        .iter()
        .find(|row| row["check"] == "NetworkPolicy enforcement")
        .unwrap();
    assert_eq!(row["status"], "ok");
    assert_eq!(row["agents"][0]["agent"], "reviewer");
    assert_eq!(row["agents"][0]["verdict"], "enforced");
}

#[tokio::test]
async fn live_without_a_deployed_agent_says_there_is_nothing_to_check() {
    let env = env();
    env.prepare().await;
    env.run(&["agent", "add", "reviewer"], "").await;

    let run = env.run(&["doctor", "--live"], "").await;

    assert!(
        run.out
            .contains("NetworkPolicy enforcement: no deployed agent has the NetworkPolicy"),
        "{}",
        run.out
    );
    assert!(env.fake.created_jobs().is_empty());
    assert!(env.fake.object(PROBE_NAMESPACE).is_none());
}

#[tokio::test]
async fn keep_and_the_probe_image_are_passed_on() {
    let env = deployed().await;
    env.fake
        .set_job_outcome(JobOutcome::Succeeds(ENFORCED.into()));

    let run = env
        .run(
            &[
                "doctor",
                "--live",
                "--keep",
                "--probe-image",
                "mirror.example/busybox:1.36",
            ],
            "",
        )
        .await;

    assert!(
        run.out.contains("kept: namespace ahornblatt-netpol-check"),
        "{}",
        run.out
    );
    assert!(env.fake.object(PROBE_NAMESPACE).is_some());
    let job = env.fake.created_jobs().pop().unwrap();
    assert_eq!(
        job["spec"]["template"]["spec"]["containers"][0]["image"],
        "mirror.example/busybox:1.36"
    );
}
