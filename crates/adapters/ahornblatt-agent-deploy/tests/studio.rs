//! The objects of `ahornblatt-k8-ops studio deploy` (ADR-0137, stage 1): the golden render, the apply
//! against the fake cluster, the owner checks, the Secret that is never overwritten and undeploy.
//! Set `UPDATE_GOLDEN=1` to write the golden file.

use ahornblatt_agent_deploy::apply::ApplyOutcome;
use ahornblatt_agent_deploy::studio::{self, StudioSettings, TunnelSource};
use ahornblatt_agent_deploy::yaml::to_yaml;
use ahornblatt_k8s::testing::{DeploymentOutcome, FakeCluster};
use serde_json::{Value, json};

fn settings() -> StudioSettings {
    StudioSettings {
        image: "registry.example.com/team/ahornblatt-studio:0.1.2".to_owned(),
        namespace: "ahornblatt-studio".to_owned(),
        storage_size: "10Gi".to_owned(),
        storage_class: Some("local-path".to_owned()),
        replicas: 1,
        memory_limit: "8Gi".to_owned(),
        pull_secret: None,
        tunnel: vec![TunnelSource::default()],
    }
}

fn kinds_of(objects: &[Value]) -> Vec<String> {
    objects
        .iter()
        .map(|object| {
            format!(
                "{}/{}",
                object["kind"].as_str().unwrap(),
                object["metadata"]["name"].as_str().unwrap()
            )
        })
        .collect()
}

#[test]
fn the_studio_renders_the_stable_yaml_of_the_golden_file() {
    let yaml = to_yaml(&studio::render(&settings()));
    let golden = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/studio.yaml");
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(golden, &yaml).unwrap();
    }
    assert_eq!(yaml, std::fs::read_to_string(golden).unwrap());
}

#[test]
fn the_cluster_role_grants_every_right_the_doctor_checks_or_reads() {
    use ahornblatt_agent_deploy::rights::{DOCTOR_READS, OPENBAO_PROXY, REQUIRED_RIGHTS};
    let objects = studio::render(&settings());
    let role = objects.iter().find(|o| o["kind"] == "ClusterRole").unwrap();
    let rules = role["rules"].as_array().unwrap();
    let granted = |group: &str, resource: &str, verb: &str| {
        rules.iter().any(|rule| {
            let has =
                |key: &str, value: &str| rule[key].as_array().unwrap().iter().any(|v| v == value);
            has("apiGroups", group) && has("resources", resource) && has("verbs", verb)
        })
    };
    let mut missing = Vec::new();
    for right in REQUIRED_RIGHTS
        .iter()
        .chain(std::iter::once(&OPENBAO_PROXY))
        .chain(DOCTOR_READS)
    {
        for verb in right.verbs {
            if !granted(right.group, right.resource, verb) {
                missing.push(format!(
                    "{verb} {}/{} ({})",
                    right.group, right.resource, right.why
                ));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "the studio's ClusterRole lacks: {missing:#?}"
    );
}

/// The KUBERNETES tab shows the usage of the agents' pods (ADR-0128 H12 follow-up 2026-12-02): the
/// studio may read PodMetrics (metrics.k8s.io), and nothing else of that group – the API has no
/// write verbs anyway, so a create would only be a wrong right.
#[test]
fn the_cluster_role_reads_the_metrics_of_pods_and_never_writes_them() {
    let objects = studio::render(&settings());
    let role = objects.iter().find(|o| o["kind"] == "ClusterRole").unwrap();
    let rules: Vec<_> = role["rules"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|rule| {
            rule["apiGroups"]
                .as_array()
                .unwrap()
                .iter()
                .any(|g| g == "metrics.k8s.io")
        })
        .collect();
    assert_eq!(rules.len(), 1, "{rules:?}");
    assert_eq!(rules[0]["resources"], serde_json::json!(["pods"]));
    assert_eq!(rules[0]["verbs"], serde_json::json!(["get", "list"]));
}

/// Every apply is a server-side apply (HTTP PATCH, `Cluster::ensure`), so what the studio may
/// create it must also be allowed to patch. Subresources that are never applied are the exceptions.
#[test]
fn every_resource_the_studio_may_create_it_may_also_patch() {
    // pods/portforward is only opened (create), services/proxy only talks to OpenBao.
    const NOT_APPLIED: &[&str] = &["pods/portforward", "services/proxy"];
    let objects = studio::render(&settings());
    let role = objects.iter().find(|o| o["kind"] == "ClusterRole").unwrap();
    let mut without_patch = Vec::new();
    for rule in role["rules"].as_array().unwrap() {
        let verbs = rule["verbs"].as_array().unwrap();
        let has = |verb: &str| verbs.iter().any(|v| v == verb);
        if has("create") && !has("patch") {
            for resource in rule["resources"].as_array().unwrap() {
                let resource = resource.as_str().unwrap();
                if !NOT_APPLIED.contains(&resource) {
                    without_patch.push(resource.to_owned());
                }
            }
        }
    }
    assert!(
        without_patch.is_empty(),
        "create without patch (ensure is a server-side apply): {without_patch:?}"
    );
}

#[test]
fn the_deployment_switches_the_cluster_mode_on_with_a_value_clap_accepts_from_the_environment() {
    let objects = studio::render(&settings());
    let deployment = objects.iter().find(|o| o["kind"] == "Deployment").unwrap();
    let env = &deployment["spec"]["template"]["spec"]["containers"][0]["env"];
    let cluster = env
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["name"] == "AHORNBLATT_STUDIO_CLUSTER")
        .unwrap();
    // The studio's flag took only true/false from the environment (a pod crashed on "1").
    assert_eq!(cluster["value"], "true");
}

#[test]
fn the_objects_come_in_the_order_they_depend_on_each_other() {
    assert_eq!(
        kinds_of(&studio::render(&settings())),
        [
            "Namespace/ahornblatt-studio",
            "ServiceAccount/ahornblatt-studio",
            "ClusterRole/ahornblatt-studio",
            "ClusterRoleBinding/ahornblatt-studio",
            "Role/ahornblatt-studio-leases",
            "RoleBinding/ahornblatt-studio-leases",
            "PersistentVolumeClaim/ahornblatt-studio-data",
            "Secret/ahornblatt-studio-secrets",
            "Deployment/ahornblatt-studio",
            "Service/ahornblatt-studio",
            "NetworkPolicy/ahornblatt-studio-ingress",
        ]
    );
}

#[test]
fn the_pod_is_restricted_and_writes_only_to_the_volume_and_tmp() {
    let objects = studio::render(&settings());
    let deployment = objects.iter().find(|o| o["kind"] == "Deployment").unwrap();
    let pod = &deployment["spec"]["template"]["spec"];
    let container = &pod["containers"][0];
    assert_eq!(deployment["spec"]["strategy"]["type"], "Recreate");
    assert_eq!(pod["securityContext"]["runAsNonRoot"], true);
    assert_eq!(container["securityContext"]["readOnlyRootFilesystem"], true);
    assert_eq!(
        container["securityContext"]["allowPrivilegeEscalation"],
        false
    );
    let mounts: Vec<(&str, bool)> = container["volumeMounts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| (m["mountPath"].as_str().unwrap(), m["readOnly"] == true))
        .collect();
    assert!(mounts.contains(&("/data", false)));
    assert!(mounts.contains(&("/tmp", false)));
    assert!(mounts.contains(&("/etc/ahornblatt-studio/secrets", true)));
    let namespace = objects.iter().find(|o| o["kind"] == "Namespace").unwrap();
    assert_eq!(
        namespace["metadata"]["labels"]["pod-security.kubernetes.io/enforce"],
        "restricted"
    );
}

#[test]
fn the_network_policy_admits_the_tunnel_namespace_and_the_studio_pods_only() {
    let objects = studio::render(&settings());
    let policy = objects
        .iter()
        .find(|o| o["kind"] == "NetworkPolicy")
        .unwrap();
    let from: Vec<&Value> = policy["spec"]["ingress"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|rule| rule["from"].as_array().unwrap())
        .collect();
    assert_eq!(from.len(), 2);
    assert_eq!(
        from[0]["namespaceSelector"]["matchLabels"]["kubernetes.io/metadata.name"],
        "cloudflared"
    );
    assert!(from[1]["podSelector"]["matchLabels"].is_object());
    assert_eq!(policy["spec"]["policyTypes"], json!(["Ingress"]));
}

#[test]
fn a_tunnel_with_a_pod_selector_is_one_entry_so_that_namespace_and_pod_must_both_match() {
    let mut with_tunnel = settings();
    with_tunnel.tunnel = vec![TunnelSource {
        namespace: "default".to_owned(),
        pod_selector: [("app".to_owned(), "cloudflared".to_owned())].into(),
    }];
    let objects = studio::render(&with_tunnel);
    let policy = objects
        .iter()
        .find(|o| o["kind"] == "NetworkPolicy")
        .unwrap();
    let from = policy["spec"]["ingress"][0]["from"].as_array().unwrap();
    assert_eq!(from.len(), 2);
    assert_eq!(
        from[0],
        json!({"namespaceSelector": {"matchLabels": {"kubernetes.io/metadata.name": "default"}},
            "podSelector": {"matchLabels": {"app": "cloudflared"}}})
    );
    assert!(from[1]["podSelector"]["matchLabels"]["ahornblatt.io/component"] == "studio");
}

#[tokio::test]
async fn apply_creates_everything_marks_the_namespace_and_a_second_run_changes_nothing() {
    let fake = FakeCluster::new();
    let first = studio::apply(&fake.cluster(), &settings(), &mut |_| {})
        .await
        .unwrap();
    assert!(
        first
            .iter()
            .all(|applied| applied.outcome == ApplyOutcome::Created),
        "{first:?}"
    );
    assert_eq!(first.len(), 11);
    let namespace = fake.object("/api/v1/namespaces/ahornblatt-studio").unwrap();
    assert_eq!(
        namespace["metadata"]["annotations"]["ahornblatt.io/owner"],
        studio::OWNER
    );
    assert_eq!(
        namespace["metadata"]["labels"]["ahornblatt.io/component"],
        "studio"
    );
    let second = studio::apply(&fake.cluster(), &settings(), &mut |_| {})
        .await
        .unwrap();
    assert!(
        second
            .iter()
            .all(|applied| applied.outcome == ApplyOutcome::Unchanged),
        "{second:?}"
    );
}

#[tokio::test]
async fn an_existing_secret_with_tokens_is_never_overwritten_by_a_deploy() {
    let fake = FakeCluster::new();
    studio::apply(&fake.cluster(), &settings(), &mut |_| {})
        .await
        .unwrap();
    studio::set_secret(
        &fake.cluster(),
        "ahornblatt-studio",
        "github-token",
        "ghp_secret",
    )
    .await
    .unwrap();
    let again = studio::apply(&fake.cluster(), &settings(), &mut |_| {})
        .await
        .unwrap();
    let secret = again.iter().find(|a| a.kind == "Secret").unwrap();
    assert_eq!(secret.outcome, ApplyOutcome::Unchanged);
    let stored = fake
        .object("/api/v1/namespaces/ahornblatt-studio/secrets/ahornblatt-studio-secrets")
        .unwrap();
    assert_eq!(stored["stringData"]["github-token"], "ghp_secret");
}

#[tokio::test]
async fn set_secret_refuses_a_missing_secret_and_an_unknown_name() {
    let fake = FakeCluster::new();
    let missing = studio::set_secret(&fake.cluster(), "ahornblatt-studio", "github-token", "x")
        .await
        .unwrap_err();
    assert!(missing.contains("studio deploy"), "{missing}");
    studio::apply(&fake.cluster(), &settings(), &mut |_| {})
        .await
        .unwrap();
    let unknown = studio::set_secret(&fake.cluster(), "ahornblatt-studio", "password", "x")
        .await
        .unwrap_err();
    assert!(unknown.contains("github-token"), "{unknown}");
}

#[tokio::test]
async fn a_namespace_that_is_not_the_studios_is_refused_before_anything_is_written() {
    let fake = FakeCluster::new();
    fake.insert(
        "/api/v1/namespaces/ahornblatt-studio",
        json!({"apiVersion": "v1", "kind": "Namespace", "metadata": {"name": "ahornblatt-studio"}}),
    );
    let error = studio::apply(&fake.cluster(), &settings(), &mut |_| {})
        .await
        .unwrap_err();
    assert!(error.contains("not made by"), "{error}");
    assert!(fake.writes().is_empty(), "{:?}", fake.writes());
}

#[tokio::test]
async fn a_namespace_owned_by_someone_else_is_refused() {
    let fake = FakeCluster::new();
    fake.insert(
        "/api/v1/namespaces/ahornblatt-studio",
        json!({"apiVersion": "v1", "kind": "Namespace", "metadata": {"name": "ahornblatt-studio",
            "labels": {"ahornblatt.io/component": "studio"},
            "annotations": {"ahornblatt.io/owner": "somebody-else"}}}),
    );
    let error = studio::apply(&fake.cluster(), &settings(), &mut |_| {})
        .await
        .unwrap_err();
    assert!(error.contains("somebody-else"), "{error}");
}

#[tokio::test]
async fn undeploy_keeps_the_volume_and_the_secret_and_purge_removes_them_with_the_namespace() {
    let fake = FakeCluster::new();
    studio::apply(&fake.cluster(), &settings(), &mut |_| {})
        .await
        .unwrap();
    let steps = studio::undeploy(&fake.cluster(), "ahornblatt-studio", false)
        .await
        .unwrap();
    let names: Vec<String> = steps
        .iter()
        .map(|s| format!("{} {}", s.kind, s.name))
        .collect();
    assert!(
        names.contains(&"Deployment ahornblatt-studio".to_owned()),
        "{names:?}"
    );
    assert!(
        names.contains(&"ClusterRole ahornblatt-studio".to_owned()),
        "{names:?}"
    );
    assert!(
        fake.object("/apis/rbac.authorization.k8s.io/v1/clusterroles/ahornblatt-studio")
            .is_none()
    );
    assert!(
        fake.object("/apis/apps/v1/namespaces/ahornblatt-studio/deployments/ahornblatt-studio")
            .is_none()
    );
    assert!(
        fake.object(
            "/api/v1/namespaces/ahornblatt-studio/persistentvolumeclaims/ahornblatt-studio-data"
        )
        .is_some()
    );
    assert!(
        fake.object("/api/v1/namespaces/ahornblatt-studio/secrets/ahornblatt-studio-secrets")
            .is_some()
    );

    let purged = studio::undeploy(&fake.cluster(), "ahornblatt-studio", true)
        .await
        .unwrap();
    assert!(purged.iter().any(|s| s.kind == "Namespace"), "{purged:?}");
    assert!(
        fake.object("/api/v1/namespaces/ahornblatt-studio")
            .is_none()
    );
    assert!(
        fake.object(
            "/api/v1/namespaces/ahornblatt-studio/persistentvolumeclaims/ahornblatt-studio-data"
        )
        .is_none()
    );
}

#[tokio::test]
async fn undeploy_refuses_a_namespace_that_is_not_the_studios() {
    let fake = FakeCluster::new();
    fake.insert(
        "/api/v1/namespaces/other",
        json!({"apiVersion": "v1", "kind": "Namespace", "metadata": {"name": "other"}}),
    );
    let error = studio::undeploy(&fake.cluster(), "other", true)
        .await
        .unwrap_err();
    assert!(error.contains("not made by"), "{error}");
    assert!(fake.deleted().is_empty());
}

#[tokio::test]
async fn wait_ready_follows_the_rollout_and_reports_a_pod_that_cannot_pull_its_image() {
    let fake = FakeCluster::new();
    fake.on_proxy(|_, _, _, _| (200, "ok".to_owned()));
    fake.set_deployment_outcome(DeploymentOutcome::Ready(String::new()));
    studio::apply(&fake.cluster(), &settings(), &mut |_| {})
        .await
        .unwrap();
    let ready = studio::wait_ready(
        &fake.cluster(),
        "ahornblatt-studio",
        std::time::Duration::from_secs(5),
    )
    .await
    .unwrap();
    assert_eq!(ready, studio::Waited::Ready);

    let broken = FakeCluster::new();
    broken.set_deployment_outcome(DeploymentOutcome::ImagePullFails);
    studio::apply(&broken.cluster(), &settings(), &mut |_| {})
        .await
        .unwrap();
    let failed = studio::wait_ready(
        &broken.cluster(),
        "ahornblatt-studio",
        std::time::Duration::from_secs(5),
    )
    .await
    .unwrap();
    assert!(
        matches!(failed, studio::Waited::Failed(reason) if reason.contains("ImagePullBackOff"))
    );
}
