#![cfg(feature = "testing")]

use std::time::Duration;

use ahornblatt_cluster_setup::agent::namespace_object;
use ahornblatt_cluster_setup::doctor::{Level, Section};
use ahornblatt_cluster_setup::netpol_check::{
    CHECK_NAME, CHECK_NAMESPACE, LiveCheckResult, LiveOptions, Outcome, Target, Verdict,
    netpol_live_check, targets,
};
use ahornblatt_k8s::Cluster;
use ahornblatt_k8s::testing::{FakeCluster, JobOutcome};
use serde_json::{Value, json};

const CHECK_NS_PATH: &str = "/api/v1/namespaces/ahornblatt-netpol-check";

fn deploy_agent(fake: &FakeCluster, agent: &str, with_policy: bool) {
    fake.insert(
        &format!("/api/v1/namespaces/{agent}"),
        namespace_object(agent, agent, None),
    );
    fake.insert(
        &format!("/apis/apps/v1/namespaces/{agent}/deployments/{agent}"),
        json!({"metadata": {"name": agent}, "spec": {"template": {"spec": {"containers": [
            {"ports": [{"name": "http", "containerPort": 9090}, {"name": "mtls", "containerPort": 9443}]}
        ]}}}}),
    );
    if with_policy {
        fake.insert(
            &format!("/apis/networking.k8s.io/v1/namespaces/{agent}/networkpolicies/ahornblatt-mtls-callers"),
            json!({"metadata": {"name": "ahornblatt-mtls-callers"}, "spec": {}}),
        );
    }
}

fn options() -> LiveOptions {
    LiveOptions {
        timeout: Duration::from_millis(100),
        poll: Duration::from_millis(5),
        ..LiveOptions::default()
    }
}

fn target(agent: &str) -> Target {
    Target {
        agent: agent.to_owned(),
        namespace: agent.to_owned(),
        service: agent.to_owned(),
        http_port: 9090,
        mtls_port: 9443,
    }
}

fn fake_and_cluster() -> (FakeCluster, Cluster) {
    let fake = FakeCluster::new();
    let cluster = fake.cluster();
    (fake, cluster)
}

async fn run_with(log: &str, agents: &[&str]) -> (FakeCluster, LiveCheckResult) {
    let (fake, cluster) = fake_and_cluster();
    fake.set_job_outcome(JobOutcome::Succeeds(log.to_owned()));
    let found: Vec<Target> = agents.iter().map(|agent| target(agent)).collect();
    let result = netpol_live_check(&cluster, &found, &options()).await;
    (fake, result)
}

#[tokio::test]
async fn the_targets_are_the_deployed_agents_with_the_policy_and_their_ports() {
    let (fake, cluster) = fake_and_cluster();
    deploy_agent(&fake, "alice", true);
    deploy_agent(&fake, "bob", false);
    // Added but not deployed.
    fake.insert(
        "/api/v1/namespaces/carol",
        namespace_object("carol", "carol", None),
    );

    assert_eq!(targets(&cluster).await.unwrap(), vec![target("alice")]);
}

#[tokio::test]
async fn without_targets_nothing_is_checked_and_nothing_created() {
    let (fake, cluster) = fake_and_cluster();

    let result = netpol_live_check(&cluster, &[], &options()).await;

    assert_eq!(result.outcome, Outcome::NothingToCheck);
    assert_eq!(result.level, Level::Ok);
    assert!(
        result.message.contains("nothing to check"),
        "{}",
        result.message
    );
    assert!(fake.writes().is_empty() && fake.deleted().is_empty());
}

#[tokio::test]
async fn the_probe_namespace_is_restricted_and_neither_an_agent_nor_an_allowed_caller() {
    let (fake, cluster) = fake_and_cluster();
    fake.set_job_outcome(JobOutcome::Succeeds(String::new()));
    let result = netpol_live_check(
        &cluster,
        &[target("alice")],
        &LiveOptions {
            keep: true,
            ..options()
        },
    )
    .await;

    assert!(result.kept, "{}", result.message);
    let labels = fake.object(CHECK_NS_PATH).unwrap()["metadata"]["labels"].clone();
    assert_eq!(
        labels,
        json!({
            "app.kubernetes.io/managed-by": "ahornblatt-k8-ops",
            "ahornblatt.io/component": "netpol-check",
            "pod-security.kubernetes.io/enforce": "restricted",
        })
    );
    assert!(labels.get("ahornblatt.io/agent").is_none());
}

#[tokio::test]
async fn the_job_has_a_pod_that_passes_the_restricted_pod_security_standard() {
    let (fake, _) = run_with(
        "PROBE alice 9090 open\nPROBE alice 9443 closed\n",
        &["alice"],
    )
    .await;

    let jobs = fake.created_jobs();
    assert_eq!(jobs.len(), 1);
    let job = &jobs[0];
    assert_eq!(job["metadata"]["namespace"], CHECK_NAMESPACE);
    assert_eq!(job["spec"]["backoffLimit"], 0);
    assert_eq!(job["spec"]["activeDeadlineSeconds"], 60);
    assert!(job["spec"]["ttlSecondsAfterFinished"].as_u64().unwrap() > 0);
    let pod = &job["spec"]["template"]["spec"];
    assert_eq!(pod["restartPolicy"], "Never");
    assert_eq!(pod["automountServiceAccountToken"], false);
    assert_eq!(pod["securityContext"]["runAsNonRoot"], true);
    assert!(pod["securityContext"]["runAsUser"].as_u64().unwrap() > 0);
    assert_eq!(
        pod["securityContext"]["seccompProfile"]["type"],
        "RuntimeDefault"
    );
    let container = &pod["containers"][0];
    assert_eq!(container["image"], "busybox:1.36");
    assert_eq!(
        container["securityContext"]["allowPrivilegeEscalation"],
        false
    );
    assert_eq!(
        container["securityContext"]["capabilities"]["drop"],
        json!(["ALL"])
    );
    assert!(pod.get("hostNetwork").is_none());
}

#[tokio::test]
async fn the_image_is_configurable() {
    let (fake, cluster) = fake_and_cluster();
    fake.set_job_outcome(JobOutcome::Succeeds(String::new()));
    netpol_live_check(
        &cluster,
        &[target("alice")],
        &LiveOptions {
            image: "registry.example/busybox:1.36".to_owned(),
            ..options()
        },
    )
    .await;

    let jobs = fake.created_jobs();
    assert_eq!(
        jobs[0]["spec"]["template"]["spec"]["containers"][0]["image"],
        "registry.example/busybox:1.36"
    );
}

#[tokio::test]
async fn the_script_probes_the_http_port_and_then_the_mtls_port_of_every_target() {
    let (fake, _) = run_with("", &["alice", "bob"]).await;

    let script =
        fake.created_jobs()[0]["spec"]["template"]["spec"]["containers"][0]["command"].clone();
    let script = script[2].as_str().unwrap();
    assert!(script.contains("nc -z -w 3"), "{script}");
    let probes: Vec<&str> = script.lines().filter(|l| l.starts_with("probe ")).collect();
    assert_eq!(
        probes,
        vec![
            "probe 'alice' 'alice' 9090",
            "probe 'alice' 'alice' 9443",
            "probe 'bob' 'bob' 9090",
            "probe 'bob' 'bob' 9443",
        ]
    );
}

#[tokio::test]
async fn a_closed_mtls_port_and_an_open_http_port_mean_enforced() {
    let (_, result) = run_with(
        "PROBE alice 9090 open\nPROBE alice 9443 closed\n",
        &["alice"],
    )
    .await;

    assert_eq!(result.outcome, Outcome::Measured);
    assert_eq!(result.level, Level::Ok);
    assert_eq!(result.targets[0].verdict, Verdict::Enforced);
    assert!(result.fix.is_none());
    let check = result.to_check();
    assert_eq!(
        (check.name.as_str(), check.section),
        (CHECK_NAME, Section::Setup)
    );
    assert_eq!(check.level, Level::Ok);
}

#[tokio::test]
async fn an_open_mtls_port_means_not_enforced_whatever_the_http_port_says() {
    let (_, result) = run_with(
        "noise\nPROBE alice 9090 open\nPROBE alice 9443 open\n",
        &["alice"],
    )
    .await;

    assert_eq!(result.level, Level::Fail);
    assert_eq!(result.targets[0].verdict, Verdict::NotEnforced);
    assert!(
        result.targets[0].message.contains("reachable"),
        "{}",
        result.targets[0].message
    );
    assert!(
        result.message.contains("NOT enforced"),
        "{}",
        result.message
    );
    assert!(result.fix.is_some());
}

#[tokio::test]
async fn two_closed_ports_or_no_lines_are_inconclusive_and_name_the_network() {
    for log in ["PROBE alice 9090 closed\nPROBE alice 9443 closed\n", ""] {
        let (_, result) = run_with(log, &["alice"]).await;

        assert_eq!(result.level, Level::Warn, "{log}");
        assert_eq!(result.targets[0].verdict, Verdict::Inconclusive);
        assert!(
            result.targets[0].message.contains("no network or DNS"),
            "{}",
            result.targets[0].message
        );
    }
}

#[tokio::test]
async fn the_overall_result_is_the_worst_of_the_agents() {
    let (_, result) = run_with(
        "PROBE alice 9090 open\nPROBE alice 9443 closed\nPROBE bob 9090 open\nPROBE bob 9443 open\n",
        &["alice", "bob"],
    )
    .await;

    assert_eq!(result.level, Level::Fail);
    let verdicts: Vec<Verdict> = result.targets.iter().map(|t| t.verdict).collect();
    assert_eq!(verdicts, vec![Verdict::Enforced, Verdict::NotEnforced]);
    assert!(result.message.contains("bob") && !result.message.contains("alice"));
}

fn assert_cleaned_up(fake: &FakeCluster) {
    assert!(fake.object(CHECK_NS_PATH).is_none(), "namespace left");
    assert!(
        fake.paths("/apis/batch/v1/namespaces/ahornblatt-netpol-check")
            .is_empty(),
        "Job left"
    );
    let deleted = fake.deleted();
    assert!(
        deleted
            .iter()
            .any(|path| path.contains("/jobs/netpol-check-")),
        "{deleted:?}"
    );
    assert!(
        deleted.iter().any(|path| path == CHECK_NS_PATH),
        "{deleted:?}"
    );
}

#[tokio::test]
async fn the_job_and_the_namespace_are_deleted_after_a_measurement() {
    let (fake, result) = run_with(
        "PROBE alice 9090 open\nPROBE alice 9443 closed\n",
        &["alice"],
    )
    .await;

    assert!(!result.kept);
    assert_cleaned_up(&fake);
}

#[tokio::test]
async fn keep_leaves_the_job_and_the_namespace() {
    let (fake, cluster) = fake_and_cluster();
    fake.set_job_outcome(JobOutcome::Succeeds(String::new()));
    netpol_live_check(
        &cluster,
        &[target("alice")],
        &LiveOptions {
            keep: true,
            ..options()
        },
    )
    .await;

    assert!(fake.deleted().is_empty());
    assert!(fake.object(CHECK_NS_PATH).is_some());
}

#[tokio::test]
async fn a_failed_job_is_reported_and_cleaned_up() {
    let (fake, cluster) = fake_and_cluster();
    fake.set_job_outcome(JobOutcome::Fails("sh: nc: not found".to_owned()));

    let result = netpol_live_check(&cluster, &[target("alice")], &options()).await;

    assert_eq!(result.outcome, Outcome::Failed);
    assert_eq!(result.level, Level::Warn);
    assert!(
        result.message.contains("nc: not found"),
        "{}",
        result.message
    );
    assert_cleaned_up(&fake);
}

#[tokio::test]
async fn a_job_that_does_not_finish_times_out_and_is_cleaned_up() {
    let (fake, cluster) = fake_and_cluster();
    fake.set_job_outcome(JobOutcome::Never);

    let result = netpol_live_check(&cluster, &[target("alice")], &options()).await;

    assert_eq!(result.outcome, Outcome::TimedOut);
    assert_eq!(result.level, Level::Warn);
    assert_cleaned_up(&fake);
}

#[tokio::test]
async fn a_namespace_of_that_name_that_is_not_ours_is_refused_and_not_touched() {
    let (fake, cluster) = fake_and_cluster();
    let foreign: Value = json!({"kind": "Namespace", "metadata": {"name": CHECK_NAMESPACE, "labels": {"team": "x"}}});
    fake.insert(CHECK_NS_PATH, foreign.clone());
    fake.set_job_outcome(JobOutcome::Succeeds(String::new()));

    let result = netpol_live_check(&cluster, &[target("alice")], &options()).await;

    assert_eq!(result.outcome, Outcome::Refused);
    assert_eq!(result.level, Level::Warn);
    assert!(
        result.message.contains("not the live check's"),
        "{}",
        result.message
    );
    assert_eq!(fake.object(CHECK_NS_PATH), Some(foreign));
    assert!(fake.writes().is_empty() && fake.deleted().is_empty());
    assert!(fake.created_jobs().is_empty());
}

#[tokio::test]
async fn a_leftover_probe_namespace_of_ours_is_reused_and_removed() {
    let (fake, cluster) = fake_and_cluster();
    fake.insert(
        CHECK_NS_PATH,
        ahornblatt_cluster_setup::netpol_check::namespace_object(),
    );
    fake.set_job_outcome(JobOutcome::Succeeds(
        "PROBE alice 9090 open\nPROBE alice 9443 closed\n".to_owned(),
    ));

    let result = netpol_live_check(&cluster, &[target("alice")], &options()).await;

    assert_eq!(result.level, Level::Ok, "{}", result.message);
    assert_cleaned_up(&fake);
}
