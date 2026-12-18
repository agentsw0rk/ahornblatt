//! The objects of `ahornblatt-k8-ops studio deploy` (ADR-0137, stage 1): the golden render, the apply
//! against the fake cluster, the owner checks, the Secret that is never overwritten and undeploy.
//! Set `UPDATE_GOLDEN=1` to write the golden file.

use ahornblatt_agent_deploy::apply::ApplyOutcome;
use ahornblatt_agent_deploy::studio::{self, AssistantSettings, StudioSettings, TunnelSource};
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
        identity: None,
        assistant: None,
        otel: None,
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
fn the_cluster_role_lets_the_studio_read_runtime_classes_for_a_workers_sandbox_class() {
    let objects = studio::render(&settings());
    let role = objects.iter().find(|o| o["kind"] == "ClusterRole").unwrap();
    let granted = role["rules"].as_array().unwrap().iter().any(|rule| {
        let has = |key: &str, value: &str| rule[key].as_array().unwrap().iter().any(|v| v == value);
        has("apiGroups", "node.k8s.io") && has("resources", "runtimeclasses") && has("verbs", "get")
    });
    assert!(granted, "{role}");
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
fn the_studio_pod_has_a_workload_identity_for_its_service_account() {
    let objects = studio::render(&settings());
    let id = objects
        .iter()
        .find(|o| o["kind"] == "ClusterSPIFFEID")
        .unwrap();
    // The template yields spiffe://<td>/ns/<studio ns>/sa/ahornblatt-studio (ADR-0144 D9).
    assert_eq!(
        id["spec"]["spiffeIDTemplate"],
        "spiffe://{{ .TrustDomain }}/ns/{{ .PodMeta.Namespace }}/sa/{{ .PodSpec.ServiceAccountName }}"
    );
    assert_eq!(
        id["spec"]["namespaceSelector"]["matchLabels"]["kubernetes.io/metadata.name"],
        "ahornblatt-studio"
    );
    assert_eq!(
        id["spec"]["podSelector"]["matchLabels"]["app.kubernetes.io/name"],
        "ahornblatt-studio"
    );
    let deployment = objects.iter().find(|o| o["kind"] == "Deployment").unwrap();
    let pod = &deployment["spec"]["template"]["spec"];
    assert!(
        pod["volumes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["csi"]["driver"] == "csi.spiffe.io")
    );
    let env = pod["containers"][0]["env"].as_array().unwrap();
    let value = |name: &str| {
        env.iter()
            .find(|e| e["name"] == name)
            .map(|e| e["value"].clone())
    };
    assert_eq!(
        value("SPIFFE_ENDPOINT_SOCKET"),
        Some("unix:///spiffe-workload-api/agent.sock".into())
    );
    assert_eq!(value("SPIFFE_FETCH_TIMEOUT"), Some("2m".into()));
    assert_eq!(value("AHORNBLATT_IDENTITY_URL"), None);
}

#[test]
fn with_an_identity_service_the_pod_knows_its_url_and_spiffe_id() {
    let mut with = settings();
    with.identity = Some(studio::StudioIdentity {
        url: "https://ahornblatt-identity.identity.svc:8443".to_owned(),
        spiffe_id: "spiffe://agentswork.de/ns/identity/sa/ahornblatt-identity".to_owned(),
    });
    let objects = studio::render(&with);
    let deployment = objects.iter().find(|o| o["kind"] == "Deployment").unwrap();
    let env = deployment["spec"]["template"]["spec"]["containers"][0]["env"]
        .as_array()
        .unwrap();
    let value = |name: &str| {
        env.iter()
            .find(|e| e["name"] == name)
            .map(|e| e["value"].clone())
    };
    assert_eq!(
        value("AHORNBLATT_IDENTITY_URL"),
        Some("https://ahornblatt-identity.identity.svc:8443".into())
    );
    assert_eq!(
        value("AHORNBLATT_IDENTITY_SPIFFE_ID"),
        Some("spiffe://agentswork.de/ns/identity/sa/ahornblatt-identity".into())
    );
}

#[test]
fn the_objects_come_in_the_order_they_depend_on_each_other() {
    assert_eq!(
        kinds_of(&studio::render(&settings())),
        [
            "Namespace/ahornblatt-studio",
            "ServiceAccount/ahornblatt-studio",
            "ClusterSPIFFEID/ahornblatt-studio",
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
    assert_eq!(first.len(), 12);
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
        names.contains(&"ClusterSPIFFEID ahornblatt-studio".to_owned()),
        "{names:?}"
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

const STUDIO_ID: &str = "spiffe://agentswork.de/ns/ahornblatt-studio/sa/ahornblatt-studio";
const ASSISTANT_ID: &str = "spiffe://agentswork.de/ns/ahornblatt-studio/sa/ahornblatt-assistant";

fn with_assistant() -> StudioSettings {
    StudioSettings {
        assistant: Some(AssistantSettings {
            image: "registry.example.com/team/ahornblatt-assistant:0.1.2".to_owned(),
            trust_domain: "agentswork.de".to_owned(),
            server_token: "never-rendered".to_owned(),
            provider: None,
            egress_policy: None,
            replace_own_image: false,
        }),
        ..settings()
    }
}

fn find<'a>(objects: &'a [Value], kind: &str, name: &str) -> &'a Value {
    objects
        .iter()
        .find(|o| o["kind"] == kind && o["metadata"]["name"] == name)
        .unwrap_or_else(|| panic!("no {kind}/{name} in {:?}", kinds_of(objects)))
}

fn env_of<'a>(deployment: &'a Value, name: &str) -> Option<&'a Value> {
    deployment["spec"]["template"]["spec"]["containers"][0]["env"]
        .as_array()?
        .iter()
        .find(|e| e["name"] == name)
}

#[test]
fn the_studio_with_an_assistant_renders_the_stable_yaml_of_the_golden_file() {
    let yaml = to_yaml(&studio::render(&with_assistant()));
    assert!(
        !yaml.contains("never-rendered"),
        "the token is never rendered"
    );
    let golden = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/golden/studio-assistant.yaml"
    );
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(golden, &yaml).unwrap();
    }
    assert_eq!(yaml, std::fs::read_to_string(golden).unwrap());
}

#[test]
fn without_an_assistant_nothing_of_it_is_rendered() {
    let objects = studio::render(&settings());
    assert!(kinds_of(&objects).iter().all(|k| !k.contains("assistant")));
    let deployment = find(&objects, "Deployment", "ahornblatt-studio");
    assert!(env_of(deployment, "AHORNBLATT_STUDIO_ASSISTANT_SPIFFE_ID").is_none());
}

#[test]
fn the_studio_is_told_the_assistant_and_serves_the_mtls_port() {
    let objects = studio::render(&with_assistant());
    let studio = find(&objects, "Deployment", "ahornblatt-studio");
    assert_eq!(
        env_of(studio, "AHORNBLATT_STUDIO_ASSISTANT_SPIFFE_ID").unwrap()["value"],
        ASSISTANT_ID
    );
    assert_eq!(
        env_of(studio, "AHORNBLATT_STUDIO_ASSISTANT_URL").unwrap()["value"],
        "https://ahornblatt-assistant.ahornblatt-studio.svc:8443"
    );
    assert!(env_of(studio, "AHORNBLATT_STUDIO_ASSISTANT_TOKEN").is_none());
    let ports = &studio["spec"]["template"]["spec"]["containers"][0]["ports"];
    assert_eq!(ports[1], json!({"name": "mtls", "containerPort": 8443}));
    let service = find(&objects, "Service", "ahornblatt-studio");
    assert_eq!(
        service["spec"]["ports"][1],
        json!({"name": "mtls", "port": 8443, "targetPort": "mtls"})
    );
}

#[test]
fn only_the_assistants_pods_reach_the_studios_mtls_port() {
    let objects = studio::render(&with_assistant());
    let policy = find(&objects, "NetworkPolicy", "ahornblatt-studio-ingress");
    let rules = policy["spec"]["ingress"].as_array().unwrap();
    assert_eq!(rules.len(), 2, "{rules:?}");
    assert_eq!(
        rules[0]["ports"],
        json!([{"protocol": "TCP", "port": 8090}])
    );
    assert_eq!(
        rules[1],
        json!({"from": [{"podSelector": {"matchLabels": {"ahornblatt.io/agent": "ahornblatt-assistant"}}}],
            "ports": [{"protocol": "TCP", "port": 8443}]})
    );
}

#[test]
fn the_assistants_only_caller_is_the_studio_and_only_the_studio_reaches_its_mtls_port() {
    let objects = studio::render(&with_assistant());
    let callers = find(&objects, "ConfigMap", "ahornblatt-callers");
    let mapping: Value =
        serde_json::from_str(callers["data"]["callers.json"].as_str().unwrap()).unwrap();
    assert_eq!(mapping, json!({ STUDIO_ID: "studio" }));
    let policy = find(&objects, "NetworkPolicy", "ahornblatt-mtls-callers");
    assert_eq!(
        policy["spec"]["ingress"],
        json!([{"from": [{"podSelector": {"matchLabels": {
            "app.kubernetes.io/name": "ahornblatt-studio", "ahornblatt.io/component": "studio"}}}],
            "ports": [{"protocol": "TCP", "port": 8443}]}]),
        "the plain port is closed"
    );
}

#[test]
fn the_assistant_pod_has_its_identity_the_studio_address_and_its_keys_from_the_secret() {
    let objects = studio::render(&with_assistant());
    let pod = find(&objects, "Deployment", "ahornblatt-assistant");
    assert_eq!(env_of(pod, "AHORNBLATT_SPIFFE").unwrap()["value"], "1");
    assert_eq!(
        env_of(pod, "AHORNBLATT_STUDIO_URL").unwrap()["value"],
        "https://ahornblatt-studio.ahornblatt-studio.svc:8443/mcp"
    );
    let token = &env_of(pod, "AHORNBLATT_SERVER_TOKEN").unwrap()["valueFrom"]["secretKeyRef"];
    assert_eq!(
        *token,
        json!({"name": "ahornblatt-assistant-secrets", "key": "server-token", "optional": false})
    );
    for key in studio::ASSISTANT_KEYS {
        let source = &env_of(pod, key).unwrap()["valueFrom"]["secretKeyRef"];
        assert_eq!(source["optional"], true, "{key}");
    }
    assert_eq!(
        pod["spec"]["template"]["spec"]["serviceAccountName"],
        "ahornblatt-assistant"
    );
    let id = find(&objects, "ClusterSPIFFEID", "ahornblatt-assistant");
    assert_eq!(
        id["spec"]["podSelector"]["matchLabels"],
        json!({"ahornblatt.io/agent": "ahornblatt-assistant"})
    );
}

#[tokio::test]
async fn apply_writes_the_token_once_and_undeploy_removes_the_assistant_but_keeps_its_secret() {
    let fake = FakeCluster::new();
    fake.set_deployment_outcome(DeploymentOutcome::Ready(String::new()));
    let cluster = fake.cluster();
    studio::apply(&cluster, &with_assistant(), &mut |_| {})
        .await
        .unwrap();
    let secret = fake
        .object("/api/v1/namespaces/ahornblatt-studio/secrets/ahornblatt-assistant-secrets")
        .expect("the assistant's Secret");
    let token = |secret: &Value| {
        secret["stringData"]["server-token"]
            .as_str()
            .or(secret["data"]["server-token"].as_str())
            .map(str::to_owned)
    };
    assert!(token(&secret).is_some(), "{secret}");
    // A second deploy with another token leaves the Secret alone.
    let mut again = with_assistant();
    again.assistant.as_mut().unwrap().server_token = "other".to_owned();
    studio::apply(&cluster, &again, &mut |_| {}).await.unwrap();
    let after = fake
        .object("/api/v1/namespaces/ahornblatt-studio/secrets/ahornblatt-assistant-secrets")
        .unwrap();
    assert_eq!(token(&after), token(&secret));
    let steps = studio::undeploy(&cluster, "ahornblatt-studio", false)
        .await
        .unwrap();
    let removed: Vec<String> = steps
        .iter()
        .map(|s| format!("{}/{}", s.kind, s.name))
        .collect();
    for gone in [
        "Deployment/ahornblatt-assistant",
        "Service/ahornblatt-assistant",
        "ClusterSPIFFEID/ahornblatt-assistant",
        "ConfigMap/ahornblatt-callers",
        "NetworkPolicy/ahornblatt-mtls-callers",
    ] {
        assert!(removed.iter().any(|r| r == gone), "{gone} in {removed:?}");
    }
    assert!(
        fake.object("/api/v1/namespaces/ahornblatt-studio/secrets/ahornblatt-assistant-secrets")
            .is_some()
    );
}

#[test]
fn only_the_studio_pod_gets_the_a2a_token_and_only_if_the_secret_has_it() {
    let objects = studio::render(&with_assistant());
    let studio_pod = find(&objects, "Deployment", "ahornblatt-studio");
    assert_eq!(
        env_of(studio_pod, "AHORNBLATT_STUDIO_A2A_TOKEN").expect("the variable")["valueFrom"]["secretKeyRef"],
        json!({"name": "ahornblatt-studio-secrets", "key": "a2a-token", "optional": true})
    );
    let assistant = find(&objects, "Deployment", "ahornblatt-assistant").to_string();
    assert!(
        !assistant.contains("A2A") && !assistant.contains("a2a"),
        "{assistant}"
    );
    assert!(
        !assistant.contains("ahornblatt-studio-secrets"),
        "{assistant}"
    );
}

#[tokio::test]
async fn the_a2a_token_goes_into_the_studios_secret_not_the_assistants() {
    let fake = FakeCluster::new();
    let cluster = fake.cluster();
    studio::apply(&cluster, &with_assistant(), &mut |_| {})
        .await
        .unwrap();
    studio::set_secret(&cluster, "ahornblatt-studio", "a2a-token", "a2a-value")
        .await
        .unwrap();
    let secret = |name: &str| {
        fake.object(&format!(
            "/api/v1/namespaces/ahornblatt-studio/secrets/{name}"
        ))
        .unwrap()
    };
    assert_eq!(
        secret("ahornblatt-studio-secrets")["stringData"]["a2a-token"],
        "a2a-value"
    );
    assert!(
        !secret("ahornblatt-assistant-secrets")
            .to_string()
            .contains("a2a-value")
    );
}

#[tokio::test]
async fn model_keys_go_into_the_assistants_secret_and_other_names_are_refused() {
    let fake = FakeCluster::new();
    let cluster = fake.cluster();
    studio::apply(&cluster, &with_assistant(), &mut |_| {})
        .await
        .unwrap();
    studio::set_secret(&cluster, "ahornblatt-studio", "OPENAI_API_KEY", "sk-test")
        .await
        .unwrap();
    let secret = fake
        .object("/api/v1/namespaces/ahornblatt-studio/secrets/ahornblatt-assistant-secrets")
        .unwrap();
    assert!(secret.to_string().contains("OPENAI_API_KEY"), "{secret}");
    let error = studio::set_secret(&cluster, "ahornblatt-studio", "OPENAI_KEY", "x")
        .await
        .unwrap_err();
    assert!(error.contains("OPENAI_API_KEY"), "{error}");
}

#[test]
fn the_assistant_writes_its_events_and_traces_only_with_otel_and_the_studio_exports_to_the_same_collector()
 {
    let off = studio::render(&with_assistant());
    let pod = find(&off, "Deployment", "ahornblatt-assistant");
    assert_eq!(env_of(pod, "AHORNBLATT_EVENTS").unwrap()["value"], "1");
    assert!(env_of(pod, "OTEL_EXPORTER_OTLP_ENDPOINT").is_none());
    assert!(
        env_of(
            find(&off, "Deployment", "ahornblatt-studio"),
            "OTEL_EXPORTER_OTLP_ENDPOINT"
        )
        .is_none()
    );

    let on = studio::render(&StudioSettings {
        otel: Some(ahornblatt_agent_deploy::OtelSettings {
            endpoint: "http://lgtm.lgtm.svc:4318".to_owned(),
            content: false,
        }),
        ..with_assistant()
    });
    for (name, service) in [
        ("ahornblatt-assistant", "ahornblatt-assistant"),
        ("ahornblatt-studio", "ahornblatt-studio"),
    ] {
        let pod = find(&on, "Deployment", name);
        assert_eq!(
            env_of(pod, "OTEL_EXPORTER_OTLP_ENDPOINT").unwrap()["value"],
            "http://lgtm.lgtm.svc:4318",
            "{name}"
        );
        assert_eq!(env_of(pod, "OTEL_SERVICE_NAME").unwrap()["value"], service);
    }
    // The content of prompts is never switched on by the deploy.
    assert!(
        env_of(
            find(&on, "Deployment", "ahornblatt-assistant"),
            "AHORNBLATT_OTEL_CONTENT"
        )
        .is_none()
    );
}

#[tokio::test]
async fn the_key_of_a_provider_is_missing_until_the_secret_holds_a_value_for_it() {
    assert_eq!(
        studio::model_key_of("anthropic"),
        Ok(Some("ANTHROPIC_API_KEY"))
    );
    assert_eq!(studio::model_key_of("ollama"), Ok(None));
    assert!(studio::model_key_of("nonesuch").is_err());
    let fake = FakeCluster::new();
    let cluster = fake.cluster();
    studio::apply(&cluster, &with_assistant(), &mut |_| {})
        .await
        .unwrap();
    assert!(
        studio::model_key_missing(&cluster, "ahornblatt-studio", "ANTHROPIC_API_KEY")
            .await
            .unwrap()
    );
    studio::set_secret(
        &cluster,
        "ahornblatt-studio",
        "ANTHROPIC_API_KEY",
        "sk-test",
    )
    .await
    .unwrap();
    assert!(
        !studio::model_key_missing(&cluster, "ahornblatt-studio", "ANTHROPIC_API_KEY")
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn the_assistant_may_reach_dns_the_studio_and_its_providers_host_and_nothing_else() {
    let fake = FakeCluster::new();
    let cluster = fake.cluster();
    let mut settings = with_assistant();
    settings.assistant.as_mut().unwrap().provider = Some("anthropic".to_owned());
    let plan = studio::assistant_egress(
        &cluster,
        &ahornblatt_agent_deploy::egress::Resolver::default(),
        &settings,
    )
    .await
    .unwrap()
    .expect("a plan");
    let policy = &plan.policy;
    assert_eq!(policy["metadata"]["name"], "ahornblatt-egress");
    assert_eq!(
        policy["spec"]["podSelector"]["matchLabels"],
        json!({"ahornblatt.io/agent": "ahornblatt-assistant"})
    );
    assert_eq!(policy["spec"]["policyTypes"], json!(["Egress"]));
    let rules = policy["spec"]["egress"].as_array().unwrap();
    // DNS, the studio's namespace on 8443, the external provider on 443; nothing else.
    assert_eq!(rules.len(), 3, "{rules:?}");
    assert_eq!(rules[0]["ports"][0]["port"], 53);
    assert_eq!(
        rules[1],
        json!({"to": [{"namespaceSelector": {"matchLabels": {"kubernetes.io/metadata.name": "ahornblatt-studio"}}}],
            "ports": [{"protocol": "TCP", "port": 8443}]})
    );
    assert_eq!(rules[2]["to"][0]["ipBlock"]["cidr"], "0.0.0.0/0");
    assert_eq!(rules[2]["ports"], json!([{"protocol": "TCP", "port": 443}]));

    settings.assistant.as_mut().unwrap().provider = None;
    assert!(
        studio::assistant_egress(
            &cluster,
            &ahornblatt_agent_deploy::egress::Resolver::default(),
            &settings
        )
        .await
        .unwrap()
        .is_none()
    );
}

#[tokio::test]
async fn the_egress_policy_is_written_with_the_assistant_and_removed_by_undeploy() {
    let fake = FakeCluster::new();
    fake.set_deployment_outcome(DeploymentOutcome::Ready(String::new()));
    let cluster = fake.cluster();
    let mut settings = with_assistant();
    settings.assistant.as_mut().unwrap().provider = Some("anthropic".to_owned());
    let plan = studio::assistant_egress(
        &cluster,
        &ahornblatt_agent_deploy::egress::Resolver::default(),
        &settings,
    )
    .await
    .unwrap()
    .unwrap();
    settings.assistant.as_mut().unwrap().egress_policy = Some(plan.policy);
    let objects = studio::render(&settings);
    assert_eq!(
        kinds_of(&objects)
            .iter()
            .filter(|k| k.starts_with("NetworkPolicy/"))
            .count(),
        3,
        "{:?}",
        kinds_of(&objects)
    );
    studio::apply(&cluster, &settings, &mut |_| {})
        .await
        .unwrap();
    let path =
        "/apis/networking.k8s.io/v1/namespaces/ahornblatt-studio/networkpolicies/ahornblatt-egress";
    assert!(fake.object(path).is_some());
    let steps = studio::undeploy(&cluster, "ahornblatt-studio", false)
        .await
        .unwrap();
    assert!(steps.iter().any(|s| s.name == "ahornblatt-egress"));
    assert!(fake.object(path).is_none());
}

const ASSISTANT_PATH: &str =
    "/apis/apps/v1/namespaces/ahornblatt-studio/deployments/ahornblatt-assistant";
const OWN: &str = "ghcr.io/me/ahornblatt-assistant@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn assistant_image(fake: &FakeCluster) -> String {
    fake.object(ASSISTANT_PATH).unwrap()["spec"]["template"]["spec"]["containers"][0]["image"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn mark(fake: &FakeCluster) -> Value {
    fake.object(ASSISTANT_PATH).unwrap()["metadata"]["annotations"][studio::IMAGE_SOURCE].clone()
}

async fn deployed_assistant() -> FakeCluster {
    let fake = FakeCluster::new();
    fake.set_deployment_outcome(DeploymentOutcome::Ready(String::new()));
    studio::apply(&fake.cluster(), &with_assistant(), &mut |_| {})
        .await
        .unwrap();
    fake
}

#[tokio::test]
async fn an_image_from_the_workspace_changes_only_the_image_and_the_mark() {
    let fake = deployed_assistant().await;
    let before = fake.object(ASSISTANT_PATH).unwrap();

    studio::set_workspace_image(&fake.cluster(), "ahornblatt-studio", OWN)
        .await
        .unwrap();

    let after = fake.object(ASSISTANT_PATH).unwrap();
    assert_eq!(assistant_image(&fake), OWN);
    assert_eq!(mark(&fake), "workspace");
    let mut expected = before;
    expected["metadata"]["annotations"][studio::IMAGE_SOURCE] = json!("workspace");
    expected["metadata"]["generation"] = after["metadata"]["generation"].clone();
    expected["spec"]["template"]["spec"]["containers"][0]["image"] = json!(OWN);
    expected["status"] = after["status"].clone();
    assert_eq!(after, expected);
    let found = studio::assistant_deployment(&fake.cluster(), "ahornblatt-studio")
        .await
        .unwrap()
        .expect("the assistant");
    assert_eq!((found.image.as_str(), found.own_image), (OWN, true));
}

#[tokio::test]
async fn a_studio_deploy_keeps_an_own_image_whether_the_release_changed_or_not() {
    let fake = deployed_assistant().await;
    studio::set_workspace_image(&fake.cluster(), "ahornblatt-studio", OWN)
        .await
        .unwrap();

    studio::apply(&fake.cluster(), &with_assistant(), &mut |_| {})
        .await
        .unwrap();
    assert_eq!(assistant_image(&fake), OWN, "the same release");

    let mut newer = with_assistant();
    newer.assistant.as_mut().unwrap().image =
        "registry.example.com/team/ahornblatt-assistant:0.2.0".to_owned();
    studio::apply(&fake.cluster(), &newer, &mut |_| {})
        .await
        .unwrap();
    assert_eq!(assistant_image(&fake), OWN, "a newer release");
    assert_eq!(mark(&fake), "workspace");
}

#[tokio::test]
async fn replacing_an_own_image_patches_it_even_when_the_applied_object_did_not_change() {
    let fake = deployed_assistant().await;
    studio::set_workspace_image(&fake.cluster(), "ahornblatt-studio", OWN)
        .await
        .unwrap();
    let mut replace = with_assistant();
    replace.assistant.as_mut().unwrap().replace_own_image = true;

    studio::apply(&fake.cluster(), &replace, &mut |_| {})
        .await
        .unwrap();

    assert_eq!(
        assistant_image(&fake),
        "registry.example.com/team/ahornblatt-assistant:0.1.2"
    );
    assert_eq!(mark(&fake), Value::Null);
}

/// The expert mode applies the schedules of a harness (ADR-0148): CronJobs are the one kind the
/// studio did not write before. No `watch` and no `update`: the apply is a server-side apply.
#[test]
fn the_cluster_role_writes_the_cron_jobs_of_schedules() {
    let objects = studio::render(&settings());
    let role = objects.iter().find(|o| o["kind"] == "ClusterRole").unwrap();
    let rules: Vec<_> = role["rules"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|rule| {
            rule["resources"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r == "cronjobs")
        })
        .collect();
    assert_eq!(rules.len(), 1, "{rules:?}");
    assert_eq!(rules[0]["apiGroups"], serde_json::json!(["batch"]));
    assert_eq!(
        rules[0]["verbs"],
        serde_json::json!(["get", "list", "create", "patch", "delete"])
    );
}
