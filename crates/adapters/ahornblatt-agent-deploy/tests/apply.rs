//! Applying the rendered objects and waiting for the rollout, against the fake cluster.

use std::time::Duration;

use ahornblatt_agent_deploy::apply::{ApplyOutcome, apply};
use ahornblatt_agent_deploy::rollout::{Step, Waited, wait};
use ahornblatt_agent_deploy::{DeployInput, DeploySettings, render};
use ahornblatt_k8s::testing::{DeploymentOutcome, FakeCluster};
use serde_json::json;

fn input(callers: Option<ahornblatt_agent_deploy::callers::Callers>) -> DeployInput {
    DeployInput {
        agent: "reviewer".to_owned(),
        namespace: "reviewer".to_owned(),
        settings: DeploySettings {
            image: "registry.example.com/reviewer@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_owned(),
            port: 8080,
            mtls_port: 8443,
            replicas: 1,
            cpu: None,
            memory: None,
            data_size: None,
            host: None,
            tls_issuer: None,
            ingress_class: None,
            otel: None,
            events: false,
            checkpoints: false,
        },
        env: vec![],
        config: "[credentials.variables]\n".to_owned(),
        tree: None,
        identity: None,
        callers,
        users: None,
        pull_secret: None,
        egress_policy: None,
        worker: None,
    }
}

async fn run(fake: &FakeCluster, input: &DeployInput) -> Vec<(String, String, ApplyOutcome)> {
    let objects = render(input);
    apply(
        &fake.cluster(),
        "reviewer",
        "reviewer",
        &objects,
        &[],
        &mut |_| {},
    )
    .await
    .unwrap()
    .into_iter()
    .map(|applied| (applied.kind, applied.name, applied.outcome))
    .collect()
}

#[tokio::test]
async fn applies_in_order_then_reports_unchanged() {
    let fake = FakeCluster::new();
    let first = run(&fake, &input(None)).await;
    let kinds: Vec<&str> = first.iter().map(|(kind, _, _)| kind.as_str()).collect();
    assert_eq!(
        kinds,
        [
            "ConfigMap",
            "ConfigMap",
            "ConfigMap",
            "Deployment",
            "Service",
            "NetworkPolicy"
        ]
    );
    assert!(
        first
            .iter()
            .all(|(_, _, outcome)| *outcome == ApplyOutcome::Created)
    );
    let second = run(&fake, &input(None)).await;
    assert!(
        second
            .iter()
            .all(|(_, _, outcome)| *outcome == ApplyOutcome::Unchanged)
    );
}

#[tokio::test]
async fn existing_callers_are_left_alone() {
    let fake = FakeCluster::new();
    let mut callers = ahornblatt_agent_deploy::callers::Callers::new();
    callers.clear();
    let done = run(&fake, &input(Some(callers))).await;
    assert!(!done.iter().any(|(_, name, _)| name == "ahornblatt-callers"));
}

#[tokio::test]
async fn existing_users_are_left_alone() {
    let fake = FakeCluster::new();
    let mut input = input(None);
    input.users = Some(ahornblatt_agent_deploy::users::Users::new());
    let done = run(&fake, &input).await;
    assert!(!done.iter().any(|(_, name, _)| name == "ahornblatt-users"));
}

#[tokio::test]
async fn deletes_an_ingress_the_objects_no_longer_have() {
    let fake = FakeCluster::new();
    fake.insert(
        "/apis/networking.k8s.io/v1/namespaces/reviewer/ingresses/reviewer",
        json!({"kind": "Ingress", "metadata": {"name": "reviewer"}}),
    );
    let done = run(&fake, &input(None)).await;
    assert!(done.contains(&("Ingress".into(), "reviewer".into(), ApplyOutcome::Deleted)));
}

#[tokio::test]
async fn deletes_the_envelopes_of_a_worker_that_became_an_ordinary_agent() {
    let fake = FakeCluster::new();
    fake.insert(
        "/api/v1/namespaces/reviewer/configmaps/ahornblatt-worker",
        json!({"kind": "ConfigMap", "metadata": {"name": "ahornblatt-worker"}}),
    );
    let done = run(&fake, &input(None)).await;
    assert!(done.contains(&(
        "ConfigMap".into(),
        "ahornblatt-worker".into(),
        ApplyOutcome::Deleted
    )));
}

#[tokio::test]
async fn rollout_becomes_ready_and_reports_the_pod() {
    let fake = FakeCluster::new();
    fake.set_deployment_outcome(DeploymentOutcome::Ready("up\n".into()));
    fake.on_proxy(|_, _, _, _| (200, "ok".into()));
    run(&fake, &input(None)).await;
    let mut steps = Vec::new();
    let waited = wait(
        &fake.cluster(),
        "reviewer",
        "reviewer",
        8080,
        Duration::from_secs(5),
        &mut |step| steps.push(step),
    )
    .await
    .unwrap();
    assert_eq!(waited, Waited::Ready);
    let Some(Step::State(state)) = steps.last() else {
        panic!("{steps:?}")
    };
    assert_eq!((state.ready, state.wanted), (1, 1));
    assert_eq!(state.pods[0].phase, "Running");
}

#[tokio::test]
async fn image_pull_back_off_fails_with_the_reason_and_the_events() {
    let fake = FakeCluster::new();
    fake.set_deployment_outcome(DeploymentOutcome::ImagePullFails);
    fake.insert(
        "/api/v1/namespaces/reviewer/events/e1",
        json!({"kind": "Event", "metadata": {"name": "e1"}, "type": "Warning", "reason": "Failed",
            "message": "Failed to pull image", "involvedObject": {"kind": "Pod", "name": "reviewer-x1"}}),
    );
    run(&fake, &input(None)).await;
    let mut steps = Vec::new();
    let waited = wait(
        &fake.cluster(),
        "reviewer",
        "reviewer",
        8080,
        Duration::from_secs(5),
        &mut |step| steps.push(step),
    )
    .await
    .unwrap();
    let Waited::Failed(reason) = waited else {
        panic!("{waited:?}")
    };
    assert!(reason.contains("ImagePullBackOff"), "{reason}");
    assert!(steps.contains(&Step::Event(
        "Warning Failed: Failed to pull image (pod reviewer-x1)".into()
    )));
}

#[tokio::test]
async fn a_pod_that_never_gets_ready_times_out() {
    let fake = FakeCluster::new();
    fake.set_deployment_outcome(DeploymentOutcome::Starting(String::new()));
    run(&fake, &input(None)).await;
    let waited = wait(
        &fake.cluster(),
        "reviewer",
        "reviewer",
        8080,
        Duration::from_millis(600),
        &mut |_| {},
    )
    .await
    .unwrap();
    assert!(matches!(waited, Waited::TimedOut(_)), "{waited:?}");
}

const DEPLOYMENT_PATH: &str = "/apis/apps/v1/namespaces/reviewer/deployments/reviewer";

fn surge_pod(name: &str, created: &str, ready: bool) -> serde_json::Value {
    json!({"kind": "Pod",
        "metadata": {"name": name, "creationTimestamp": created,
            "labels": {"app.kubernetes.io/name": "ahornblatt", "ahornblatt.io/agent": "reviewer"}},
        "status": {"phase": "Running", "containerStatuses": [{"ready": ready, "restartCount": 0,
            "state": {"running": {}}}]}})
}

fn surge_deployment(status: serde_json::Value) -> serde_json::Value {
    json!({"kind": "Deployment", "metadata": {"name": "reviewer", "generation": 2},
        "spec": {"replicas": 1}, "status": status})
}

#[tokio::test]
async fn a_rolling_update_is_ready_only_when_the_new_pod_is_ready_and_the_old_one_is_gone() {
    let fake = FakeCluster::new();
    fake.on_proxy(|_, _, _, _| (200, "ok".into()));
    fake.insert(
        "/api/v1/namespaces/reviewer/pods/reviewer-old",
        surge_pod("reviewer-old", "2026-11-24T10:00:00Z", true),
    );
    fake.insert(
        "/api/v1/namespaces/reviewer/pods/reviewer-new",
        surge_pod("reviewer-new", "2026-11-24T10:05:00Z", false),
    );
    let cluster = fake.cluster();

    // The surge: the old pod still serves (readyReplicas 1), the new one is not updated-and-ready.
    fake.insert(
        DEPLOYMENT_PATH,
        surge_deployment(
            json!({"observedGeneration": 2, "replicas": 2, "updatedReplicas": 1,
            "readyReplicas": 1, "availableReplicas": 1}),
        ),
    );
    let waited = wait(
        &cluster,
        "reviewer",
        "reviewer",
        8080,
        Duration::from_millis(400),
        &mut |_| {},
    )
    .await
    .unwrap();
    assert!(matches!(waited, Waited::TimedOut(_)), "{waited:?}");

    // The new pod is ready, the old one is not yet stopped: still rolling.
    fake.insert(
        DEPLOYMENT_PATH,
        surge_deployment(
            json!({"observedGeneration": 2, "replicas": 2, "updatedReplicas": 1,
            "readyReplicas": 2, "availableReplicas": 2}),
        ),
    );
    let waited = wait(
        &cluster,
        "reviewer",
        "reviewer",
        8080,
        Duration::from_millis(400),
        &mut |_| {},
    )
    .await
    .unwrap();
    assert!(matches!(waited, Waited::TimedOut(_)), "{waited:?}");

    // The old pod is gone.
    fake.remove("/api/v1/namespaces/reviewer/pods/reviewer-old");
    fake.insert(
        DEPLOYMENT_PATH,
        surge_deployment(
            json!({"observedGeneration": 2, "replicas": 1, "updatedReplicas": 1,
            "readyReplicas": 1, "availableReplicas": 1}),
        ),
    );
    let mut steps = Vec::new();
    let waited = wait(
        &cluster,
        "reviewer",
        "reviewer",
        8080,
        Duration::from_secs(5),
        &mut |step| steps.push(step),
    )
    .await
    .unwrap();
    assert_eq!(waited, Waited::Ready);
    let Some(Step::State(state)) = steps.last() else {
        panic!("{steps:?}")
    };
    assert_eq!((state.ready, state.wanted, state.pods.len()), (1, 1, 1));
}

#[tokio::test]
async fn a_rolling_update_waits_for_the_controller_to_see_the_new_generation() {
    let fake = FakeCluster::new();
    fake.on_proxy(|_, _, _, _| (200, "ok".into()));
    fake.insert(
        "/api/v1/namespaces/reviewer/pods/reviewer-old",
        surge_pod("reviewer-old", "2026-11-24T10:00:00Z", true),
    );
    // The old status of the old generation looks fine, but generation 2 is not observed yet.
    fake.insert(
        DEPLOYMENT_PATH,
        surge_deployment(
            json!({"observedGeneration": 1, "replicas": 1, "updatedReplicas": 1,
            "readyReplicas": 1, "availableReplicas": 1}),
        ),
    );
    let waited = wait(
        &fake.cluster(),
        "reviewer",
        "reviewer",
        8080,
        Duration::from_millis(400),
        &mut |_| {},
    )
    .await
    .unwrap();
    assert!(matches!(waited, Waited::TimedOut(_)), "{waited:?}");
}
