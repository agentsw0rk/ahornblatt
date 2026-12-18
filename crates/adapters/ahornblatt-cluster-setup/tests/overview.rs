#![cfg(feature = "testing")]

//! `overview`: the agents of a cluster, a pod's log and the undeploy, against the fake cluster.

use ahornblatt_cluster_setup::overview::{
    UndeployStep, find_agent, list, logs, plan_undeploy, undeploy,
};
use ahornblatt_k8s::testing::FakeCluster;
use serde_json::json;

const DIGEST: &str = "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn namespace(fake: &FakeCluster, name: &str, owner: Option<&str>) {
    let mut object = json!({"kind": "Namespace", "metadata": {"name": name,
        "creationTimestamp": "2026-11-20T10:00:00Z",
        "labels": {"ahornblatt.io/agent": name, "app.kubernetes.io/managed-by": "ahornblatt-k8-ops"}}});
    if let Some(owner) = owner {
        object["metadata"]["annotations"] = json!({"ahornblatt.io/owner": owner});
    }
    fake.insert(&format!("/api/v1/namespaces/{name}"), object);
}

fn deployment(fake: &FakeCluster, name: &str, image: &str) {
    fake.insert(
        &format!("/apis/apps/v1/namespaces/{name}/deployments/{name}"),
        json!({"kind": "Deployment", "metadata": {"name": name, "generation": 2,
            "creationTimestamp": "2026-11-20T10:05:00Z"},
            "spec": {"replicas": 1, "strategy": {"type": "Recreate"},
                "template": {"spec": {"containers": [{"name": "agent", "image": image}]}}},
            "status": {"observedGeneration": 2, "replicas": 1, "updatedReplicas": 1,
                "readyReplicas": 1,
                "conditions": [
                    {"type": "Available", "message": "Deployment has minimum availability.",
                     "lastUpdateTime": "2026-11-20T10:05:10Z"},
                    {"type": "Progressing", "message": "ReplicaSet has successfully progressed.",
                     "lastUpdateTime": "2026-11-20T10:05:20Z"}]}}),
    );
}

fn pod(fake: &FakeCluster, namespace: &str, name: &str, status: serde_json::Value) {
    fake.insert(
        &format!("/api/v1/namespaces/{namespace}/pods/{name}"),
        json!({"kind": "Pod", "metadata": {"name": name, "namespace": namespace,
            "creationTimestamp": "2026-11-20T10:05:01Z",
            "labels": {"app.kubernetes.io/name": "ahornblatt", "ahornblatt.io/agent": namespace}},
            "status": status}),
    );
}

fn running(restarts: u64) -> serde_json::Value {
    json!({"phase": "Running", "startTime": "2026-11-20T10:05:02Z",
        "containerStatuses": [{"ready": true, "restartCount": restarts,
            "imageID": format!("ghcr.io/acme/acme@{DIGEST}"), "state": {"running": {}}}]})
}

fn service(fake: &FakeCluster, name: &str) {
    fake.insert(
        &format!("/api/v1/namespaces/{name}/services/{name}"),
        json!({"kind": "Service", "metadata": {"name": name},
            "spec": {"ports": [{"name": "http", "port": 8080}, {"name": "mtls", "port": 8443}]}}),
    );
}

fn deployed(fake: &FakeCluster, name: &str) {
    namespace(fake, name, Some("github.com/acme/agents#acme.harness.json"));
    deployment(fake, name, &format!("ghcr.io/acme/{name}@{DIGEST}"));
    pod(fake, name, &format!("{name}-656c964f97-cnf45"), running(0));
    service(fake, name);
}

#[tokio::test]
async fn a_deployed_agent_is_listed_with_deployment_pods_and_service() {
    let fake = FakeCluster::new();
    deployed(&fake, "acme");

    let rows = list(&fake.cluster()).await.unwrap();

    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!(
        (row.agent.as_str(), row.namespace.as_str()),
        ("acme", "acme")
    );
    assert_eq!(
        row.owner.as_deref(),
        Some("github.com/acme/agents#acme.harness.json")
    );
    assert_eq!(row.created.as_deref(), Some("2026-11-20T10:00:00Z"));
    let deployment = row.deployment.as_ref().unwrap();
    assert_eq!(deployment.image, format!("ghcr.io/acme/acme@{DIGEST}"));
    assert_eq!(deployment.digest.as_deref(), Some(DIGEST));
    assert_eq!(
        (deployment.wanted, deployment.ready, deployment.updated),
        (1, 1, 1)
    );
    assert_eq!(deployment.strategy.as_deref(), Some("Recreate"));
    assert!(deployment.rolled_out);
    assert_eq!(
        deployment.message.as_deref(),
        Some("ReplicaSet has successfully progressed.")
    );
    assert_eq!(row.pods.len(), 1);
    let pod = &row.pods[0];
    assert_eq!(pod.name, "acme-656c964f97-cnf45");
    assert_eq!(
        (pod.phase.as_str(), pod.ready, pod.restarts),
        ("Running", true, 0)
    );
    assert_eq!(pod.reason, None);
    assert_eq!(pod.started_at.as_deref(), Some("2026-11-20T10:05:02Z"));
    assert_eq!(
        row.service_ports
            .iter()
            .map(|port| (port.name.as_deref(), port.port))
            .collect::<Vec<_>>(),
        [(Some("http"), 8080), (Some("mtls"), 8443)]
    );
    assert!(row.ingress.is_none());
    assert!(!row.egress_policy);
}

fn callers_map(
    fake: &FakeCluster,
    namespace: &str,
    mapping: serde_json::Value,
    marks: Option<serde_json::Value>,
) {
    let mut object = json!({"kind": "ConfigMap", "metadata": {"name": "ahornblatt-callers",
        "namespace": namespace,
        "labels": {"app.kubernetes.io/managed-by": "ahornblatt-k8-ops"}},
        "data": {"callers.json": mapping.to_string()}});
    if let Some(marks) = marks {
        object["metadata"]["annotations"] = json!({"ahornblatt.io/granted-by": marks.to_string()});
    }
    fake.insert(
        &format!("/api/v1/namespaces/{namespace}/configmaps/ahornblatt-callers"),
        object,
    );
}

#[tokio::test]
async fn the_callers_of_an_agent_are_listed_with_their_agent_and_who_granted_them() {
    let fake = FakeCluster::new();
    deployed(&fake, "acme");
    deployed(&fake, "caller");
    callers_map(
        &fake,
        "acme",
        json!({
            "spiffe://example.org/ns/caller/sa/caller": "caller-user",
            "spiffe://example.org/ns/ops/sa/tool": "ops-user",
            "spiffe://example.org/ns/gone/sa/gone": "gone-user"}),
        Some(json!({"spiffe://example.org/ns/caller/sa/caller": "harness caller.harness.json"})),
    );

    let rows = list(&fake.cluster()).await.unwrap();

    let acme = rows.iter().find(|row| row.agent == "acme").unwrap();
    let summary: Vec<_> = acme
        .callers
        .iter()
        .map(|caller| {
            (
                caller.spiffe_id.as_str(),
                caller.user.as_str(),
                caller.agent.as_deref(),
                caller.granted_by.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            (
                "spiffe://example.org/ns/caller/sa/caller",
                "caller-user",
                Some("caller"),
                Some("caller.harness.json")
            ),
            (
                "spiffe://example.org/ns/gone/sa/gone",
                "gone-user",
                None,
                None
            ),
            (
                "spiffe://example.org/ns/ops/sa/tool",
                "ops-user",
                None,
                None
            ),
        ]
    );
    assert_eq!(acme.callers_note, None);
}

#[tokio::test]
async fn an_agent_without_a_callers_map_has_no_callers_and_no_note() {
    let fake = FakeCluster::new();
    deployed(&fake, "acme");

    let rows = list(&fake.cluster()).await.unwrap();

    assert!(rows[0].callers.is_empty());
    assert_eq!(rows[0].callers_note, None);
}

#[tokio::test]
async fn an_unreadable_callers_map_is_a_note_on_its_row_and_the_list_still_works() {
    let fake = FakeCluster::new();
    deployed(&fake, "acme");
    deployed(&fake, "other");
    fake.insert(
        "/api/v1/namespaces/acme/configmaps/ahornblatt-callers",
        json!({"kind": "ConfigMap", "metadata": {"name": "ahornblatt-callers", "namespace": "acme",
            "labels": {"app.kubernetes.io/managed-by": "ahornblatt-k8-ops"}},
            "data": {"callers.json": "[1, 2"}}),
    );
    callers_map(
        &fake,
        "other",
        json!({"spiffe://example.org/ns/x/sa/x": "x"}),
        None,
    );

    let rows = list(&fake.cluster()).await.unwrap();

    let acme = rows.iter().find(|row| row.agent == "acme").unwrap();
    assert!(acme.callers.is_empty());
    assert!(
        acme.callers_note
            .as_deref()
            .is_some_and(|note| note.contains("ahornblatt-callers") && note.contains("JSON")),
        "{:?}",
        acme.callers_note
    );
    let other = rows.iter().find(|row| row.agent == "other").unwrap();
    assert_eq!(other.callers.len(), 1);
    assert_eq!(other.callers_note, None);
}

#[tokio::test]
async fn a_callers_map_outside_an_agent_namespace_is_not_attributed_to_any_agent() {
    let fake = FakeCluster::new();
    deployed(&fake, "acme");
    callers_map(
        &fake,
        "kube-system",
        json!({"spiffe://example.org/ns/x/sa/x": "x"}),
        None,
    );
    callers_map(
        &fake,
        "acme",
        json!({"spiffe://example.org/ns/acme/sa/acme": "me"}),
        None,
    );

    let rows = list(&fake.cluster()).await.unwrap();

    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].callers.len(), 1);
    assert_eq!(rows[0].callers[0].user, "me");
}

#[tokio::test]
async fn the_digest_comes_from_the_pod_when_the_image_is_a_tag() {
    let fake = FakeCluster::new();
    deployed(&fake, "acme");
    deployment(&fake, "acme", "ghcr.io/acme/acme:latest");

    let rows = list(&fake.cluster()).await.unwrap();

    let deployment = rows[0].deployment.as_ref().unwrap();
    assert_eq!(deployment.image, "ghcr.io/acme/acme:latest");
    assert_eq!(deployment.digest.as_deref(), Some(DIGEST));
}

#[tokio::test]
async fn an_agent_without_a_deployment_is_listed_without_one() {
    let fake = FakeCluster::new();
    namespace(&fake, "idle", None);

    let rows = list(&fake.cluster()).await.unwrap();

    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].owner, None);
    assert!(rows[0].deployment.is_none());
    assert!(rows[0].pods.is_empty());
    assert!(rows[0].service_ports.is_empty());
}

#[tokio::test]
async fn a_crashing_pod_names_its_reason_and_restarts() {
    let fake = FakeCluster::new();
    deployed(&fake, "acme");
    pod(
        &fake,
        "acme",
        "acme-656c964f97-cnf45",
        json!({"phase": "Running", "containerStatuses": [{"ready": false, "restartCount": 7,
            "state": {"waiting": {"reason": "CrashLoopBackOff"}}}]}),
    );
    pod(
        &fake,
        "acme",
        "acme-old",
        json!({"phase": "Failed", "containerStatuses": [{"ready": false, "restartCount": 0,
            "state": {"terminated": {"reason": "OOMKilled"}}}]}),
    );

    let rows = list(&fake.cluster()).await.unwrap();

    let pods = &rows[0].pods;
    let crashing = pods
        .iter()
        .find(|pod| pod.name == "acme-656c964f97-cnf45")
        .unwrap();
    assert_eq!(crashing.reason.as_deref(), Some("CrashLoopBackOff"));
    assert_eq!((crashing.ready, crashing.restarts), (false, 7));
    let killed = pods.iter().find(|pod| pod.name == "acme-old").unwrap();
    assert_eq!(killed.reason.as_deref(), Some("OOMKilled"));
}

#[tokio::test]
async fn an_ingress_with_tls_and_the_egress_policy_are_listed() {
    let fake = FakeCluster::new();
    deployed(&fake, "acme");
    fake.insert(
        "/apis/networking.k8s.io/v1/namespaces/acme/ingresses/acme",
        json!({"kind": "Ingress", "metadata": {"name": "acme"},
            "spec": {"rules": [{"host": "acme.example.com"}],
                "tls": [{"hosts": ["acme.example.com"], "secretName": "acme-tls"}]}}),
    );
    fake.insert(
        "/apis/networking.k8s.io/v1/namespaces/acme/networkpolicies/ahornblatt-egress",
        json!({"kind": "NetworkPolicy", "metadata": {"name": "ahornblatt-egress"}}),
    );

    let rows = list(&fake.cluster()).await.unwrap();

    let ingress = rows[0].ingress.as_ref().unwrap();
    assert_eq!(ingress.hosts, ["acme.example.com"]);
    assert!(ingress.tls);
    assert!(rows[0].egress_policy);
}

#[tokio::test]
async fn namespaces_without_the_agent_labels_or_being_deleted_are_not_listed() {
    let fake = FakeCluster::new();
    deployed(&fake, "acme");
    fake.insert(
        "/api/v1/namespaces/kube-system",
        json!({"kind": "Namespace", "metadata": {"name": "kube-system"}}),
    );
    fake.insert(
        "/api/v1/namespaces/other",
        json!({"kind": "Namespace", "metadata": {"name": "other",
            "labels": {"ahornblatt.io/agent": "other"}}}),
    );
    namespace(&fake, "gone", None);
    fake.insert(
        "/api/v1/namespaces/gone",
        json!({"kind": "Namespace", "metadata": {"name": "gone",
            "deletionTimestamp": "2026-11-21T00:00:00Z",
            "labels": {"ahornblatt.io/agent": "gone", "app.kubernetes.io/managed-by": "ahornblatt-k8-ops"}}}),
    );

    let rows = list(&fake.cluster()).await.unwrap();

    assert_eq!(
        rows.iter()
            .map(|row| row.agent.as_str())
            .collect::<Vec<_>>(),
        ["acme"]
    );
}

#[tokio::test]
async fn the_log_of_a_pod_is_read_with_a_tail() {
    let fake = FakeCluster::new();
    deployed(&fake, "acme");
    fake.set_log(
        "/api/v1/namespaces/acme/pods/acme-656c964f97-cnf45",
        "line one\nline two\n",
    );

    let log = logs(&fake.cluster(), "acme", "acme-656c964f97-cnf45", 500, false)
        .await
        .unwrap();

    assert_eq!(log, "line one\nline two\n");
    let missing = logs(&fake.cluster(), "acme", "no-such-pod", 500, false).await;
    assert!(missing.is_err());
}

#[tokio::test]
async fn only_a_namespace_with_the_agent_labels_is_an_agent() {
    let fake = FakeCluster::new();
    deployed(&fake, "acme");
    fake.insert(
        "/api/v1/namespaces/kube-system",
        json!({"kind": "Namespace", "metadata": {"name": "kube-system"}}),
    );

    let cluster = fake.cluster();
    assert_eq!(
        find_agent(&cluster, "acme").await.unwrap(),
        Some((
            "acme".to_owned(),
            Some("github.com/acme/agents#acme.harness.json".to_owned())
        ))
    );
    assert_eq!(find_agent(&cluster, "kube-system").await.unwrap(), None);
    assert_eq!(find_agent(&cluster, "nowhere").await.unwrap(), None);
}

fn kept_objects(fake: &FakeCluster) {
    for (path, kind) in [
        (
            "/api/v1/namespaces/acme/serviceaccounts/acme",
            "ServiceAccount",
        ),
        (
            "/api/v1/namespaces/acme/configmaps/ahornblatt-config",
            "ConfigMap",
        ),
        (
            "/api/v1/namespaces/acme/configmaps/ahornblatt-callers",
            "ConfigMap",
        ),
        (
            "/apis/networking.k8s.io/v1/namespaces/acme/networkpolicies/ahornblatt-mtls-callers",
            "NetworkPolicy",
        ),
        (
            "/api/v1/namespaces/acme/persistentvolumeclaims/acme-data",
            "PersistentVolumeClaim",
        ),
    ] {
        fake.insert(path, json!({"kind": kind, "metadata": {"name": "x"}}));
    }
}

fn removable_objects(fake: &FakeCluster) {
    fake.insert(
        "/apis/networking.k8s.io/v1/namespaces/acme/ingresses/acme",
        json!({"kind": "Ingress", "metadata": {"name": "acme"}}),
    );
    fake.insert(
        "/api/v1/namespaces/acme/configmaps/ahornblatt-agent",
        json!({"kind": "ConfigMap", "metadata": {"name": "ahornblatt-agent"}}),
    );
    fake.insert(
        "/apis/networking.k8s.io/v1/namespaces/acme/networkpolicies/ahornblatt-egress",
        json!({"kind": "NetworkPolicy", "metadata": {"name": "ahornblatt-egress"}}),
    );
}

#[tokio::test]
async fn undeploy_removes_what_deploy_made_and_keeps_the_rest() {
    let fake = FakeCluster::new();
    deployed(&fake, "acme");
    removable_objects(&fake);
    kept_objects(&fake);

    let steps = undeploy(&fake.cluster(), "acme", "acme", false)
        .await
        .unwrap();

    let deleted: Vec<String> = steps
        .iter()
        .filter(|step| step.outcome == "deleted")
        .map(|step| format!("{}/{}", step.kind, step.name))
        .collect();
    assert_eq!(
        deleted,
        [
            "Deployment/acme",
            "Service/acme",
            "Ingress/acme",
            "ConfigMap/ahornblatt-agent",
            "NetworkPolicy/ahornblatt-egress"
        ]
    );
    assert!(
        steps
            .iter()
            .all(|step| step.kind != "PersistentVolumeClaim")
    );
    for path in [
        "/api/v1/namespaces/acme/serviceaccounts/acme",
        "/api/v1/namespaces/acme/configmaps/ahornblatt-config",
        "/api/v1/namespaces/acme/configmaps/ahornblatt-callers",
        "/apis/networking.k8s.io/v1/namespaces/acme/networkpolicies/ahornblatt-mtls-callers",
        "/api/v1/namespaces/acme/persistentvolumeclaims/acme-data",
        "/api/v1/namespaces/acme",
    ] {
        assert!(fake.object(path).is_some(), "{path} must stay");
    }
    assert!(
        fake.object("/apis/apps/v1/namespaces/acme/deployments/acme")
            .is_none()
    );
}

#[tokio::test]
async fn undeploy_removes_the_envelopes_of_a_worker() {
    let fake = FakeCluster::new();
    deployed(&fake, "acme");
    fake.insert(
        "/api/v1/namespaces/acme/configmaps/ahornblatt-worker",
        json!({"kind": "ConfigMap", "metadata": {"name": "ahornblatt-worker"}}),
    );

    let steps = undeploy(&fake.cluster(), "acme", "acme", false)
        .await
        .unwrap();

    assert!(steps.iter().any(|step| step.kind == "ConfigMap"
        && step.name == "ahornblatt-worker"
        && step.outcome == "deleted"));
    assert!(
        fake.object("/api/v1/namespaces/acme/configmaps/ahornblatt-worker")
            .is_none()
    );
}

#[tokio::test]
async fn what_is_not_there_is_absent_and_a_second_undeploy_deletes_nothing() {
    let fake = FakeCluster::new();
    deployed(&fake, "acme");

    let first = undeploy(&fake.cluster(), "acme", "acme", false)
        .await
        .unwrap();
    let second = undeploy(&fake.cluster(), "acme", "acme", false)
        .await
        .unwrap();

    let outcome = |steps: &[UndeployStep], kind: &str| {
        steps.iter().find(|step| step.kind == kind).unwrap().outcome
    };
    assert_eq!(outcome(&first, "Ingress"), "absent");
    assert_eq!(outcome(&first, "Deployment"), "deleted");
    assert!(
        second.iter().all(|step| step.outcome == "absent"),
        "{second:?}"
    );
}

#[tokio::test]
async fn the_data_claim_goes_only_with_purge_data() {
    let fake = FakeCluster::new();
    deployed(&fake, "acme");
    kept_objects(&fake);
    let cluster = fake.cluster();

    let plan = plan_undeploy(&cluster, "acme", "acme", false)
        .await
        .unwrap();
    assert!(plan.kept_claim && plan.claim_exists);
    assert_eq!(plan.claim, "acme-data");

    undeploy(&cluster, "acme", "acme", true).await.unwrap();
    assert!(
        fake.object("/api/v1/namespaces/acme/persistentvolumeclaims/acme-data")
            .is_none()
    );
}

#[tokio::test]
async fn another_namespace_is_never_touched() {
    let fake = FakeCluster::new();
    deployed(&fake, "acme");
    deployed(&fake, "other");

    undeploy(&fake.cluster(), "acme", "acme", false)
        .await
        .unwrap();

    assert!(
        fake.object("/apis/apps/v1/namespaces/other/deployments/other")
            .is_some()
    );
    assert!(
        fake.deleted()
            .iter()
            .all(|path| path.contains("/namespaces/acme/"))
    );
}
