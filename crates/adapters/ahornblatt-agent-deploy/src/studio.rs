//! The objects of `ahornblatt-k8-ops studio deploy` (ADR-0137, stage 1): ahornblatt studio in the
//! cluster with one replica. The image is only named; nothing here knows the studio's code.
//!
//! [`render`] is pure. [`apply`] writes the objects in order, refusing a namespace that this
//! command did not make (label `ahornblatt.io/component=studio`, annotation `ahornblatt.io/owner`), and
//! never writes the Secret `ahornblatt-studio-secrets` when it exists (it holds the tokens).
//! [`undeploy`] removes what `apply` made; the volume and the Secret stay unless `purge_data`.

use std::time::{Duration, Instant};

use ahornblatt_k8s::{Cluster, Kind, kinds};
use serde_json::{Value, json};

use crate::apply::{Applied, ApplyOutcome};
use crate::owner::OWNER_ANNOTATION;
use crate::rights::{DOCTOR_READS, OPENBAO_PROXY, REQUIRED_RIGHTS};

/// Name of the Deployment, Service, ServiceAccount and the cluster-wide role.
pub const NAME: &str = "ahornblatt-studio";
/// The default namespace.
pub const DEFAULT_NAMESPACE: &str = "ahornblatt-studio";
/// The Secret the studio reads its tokens from (mounted at [`SECRETS_DIR`]).
pub const SECRET: &str = "ahornblatt-studio-secrets";
/// The keys of the Secret the studio reads (one file each); `studio secret set` accepts only these.
pub const SECRET_KEYS: &[&str] = &[
    "github-login",
    "github-token",
    "registry-server",
    "registry-username",
    "registry-token",
    "openbao-token",
];
/// Where the Secret is mounted.
pub const SECRETS_DIR: &str = "/etc/ahornblatt-studio/secrets";
/// The volume with the workspaces, the configuration and the build cache.
pub const DATA_DIR: &str = "/data";
/// The port of the studio.
pub const PORT: u16 = 8090;
/// The label that marks the namespace as the studio's.
pub const COMPONENT_LABEL: &str = "ahornblatt.io/component";
/// The owner annotation value on the studio's namespace (`ahornblatt.io/owner`).
pub const OWNER: &str = "ahornblatt-k8-ops#studio";
/// The namespace the tunnel (`cloudflared`) runs in; the only one that may reach the studio.
pub const TUNNEL_NAMESPACE: &str = "cloudflared";
/// The NetworkPolicy that admits the tunnel (and the studio's own pods) to the studio.
const INGRESS_POLICY: &str = "ahornblatt-studio-ingress";
const MANAGED_BY: &str = "app.kubernetes.io/managed-by";
const MANAGER: &str = "ahornblatt-k8-ops";
const UID: u64 = 10001;

/// A pod that may reach the studio: a namespace and, optionally, labels of the pods in it. The
/// namespace is matched by `kubernetes.io/metadata.name`; with labels, namespace and pod must both
/// match (one `from` entry of the NetworkPolicy).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TunnelSource {
    pub namespace: String,
    /// Labels the pods must carry; empty: every pod of the namespace.
    pub pod_selector: std::collections::BTreeMap<String, String>,
}

impl Default for TunnelSource {
    /// Every pod of the namespace [`TUNNEL_NAMESPACE`].
    fn default() -> Self {
        Self {
            namespace: TUNNEL_NAMESPACE.to_owned(),
            pod_selector: Default::default(),
        }
    }
}

impl TunnelSource {
    /// The label selector as `key=value,key=value`; empty without labels.
    pub fn selector_text(&self) -> String {
        self.pod_selector
            .iter()
            .map(|(key, value)| format!("{key}={value}"))
            .collect::<Vec<_>>()
            .join(",")
    }

    /// For messages: `namespace default, pods app=cloudflared` or `namespace cloudflared`.
    pub fn describe(&self) -> String {
        match self.selector_text() {
            text if text.is_empty() => format!("namespace {}", self.namespace),
            text => format!("namespace {}, pods {text}", self.namespace),
        }
    }

    fn peer(&self) -> Value {
        let mut peer = json!({"namespaceSelector": {"matchLabels": {"kubernetes.io/metadata.name": self.namespace}}});
        if !self.pod_selector.is_empty() {
            peer["podSelector"] = json!({"matchLabels": self.pod_selector});
        }
        peer
    }
}

/// What `studio deploy` is told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StudioSettings {
    /// The image, e.g. `registry.example.com/ahornblatt-studio:0.1.2`.
    pub image: String,
    pub namespace: String,
    /// Size of the volume, e.g. `10Gi`.
    pub storage_size: String,
    /// Storage class of the volume; none: the cluster's default.
    pub storage_class: Option<String>,
    /// 0 or 1 (stage 1).
    pub replicas: u32,
    /// Memory limit of the pod (cargo builds of tools and code nodes run in it).
    pub memory_limit: String,
    /// A Secret of the namespace to pull the image with.
    pub pull_secret: Option<String>,
    /// Who may reach the studio from outside (the tunnel); empty: the default [`TunnelSource`].
    pub tunnel: Vec<TunnelSource>,
}

impl StudioSettings {
    /// The tunnel sources in effect: the given ones, or the default.
    pub fn tunnel_sources(&self) -> Vec<TunnelSource> {
        if self.tunnel.is_empty() {
            vec![TunnelSource::default()]
        } else {
            self.tunnel.clone()
        }
    }
}

fn labels() -> Value {
    json!({"app.kubernetes.io/name": NAME, COMPONENT_LABEL: "studio", MANAGED_BY: MANAGER})
}

fn pod_labels() -> Value {
    json!({"app.kubernetes.io/name": NAME, COMPONENT_LABEL: "studio"})
}

fn meta(name: &str, namespace: Option<&str>) -> Value {
    let mut meta = json!({"name": name, "labels": labels()});
    if let Some(namespace) = namespace {
        meta["namespace"] = json!(namespace);
    }
    meta
}

/// What the studio needs beyond the table of `ahornblatt-k8-ops`'s rights: the full verbs on the
/// objects of agents (Deploy/Prepare), the build Jobs, logs and the test call's port-forward, the
/// Secrets and claims of the pull-secret copy.
const EXTRA_RIGHTS: &[(&str, &str, &[&str])] = &[
    ("", "namespaces", &["patch"]),
    (
        "",
        "serviceaccounts",
        &["get", "list", "create", "patch", "delete"],
    ),
    (
        "",
        "configmaps",
        &["get", "list", "create", "patch", "delete"],
    ),
    (
        "",
        "services",
        &["get", "list", "create", "patch", "delete"],
    ),
    (
        "",
        "persistentvolumeclaims",
        &["get", "list", "create", "patch"],
    ),
    ("", "secrets", &["get", "list", "create", "patch"]),
    ("", "pods", &["get", "list"]),
    ("", "events", &["get", "list"]),
    // Usage of the agents' pods for the KUBERNETES tab (read only; the API has no write verbs).
    ("metrics.k8s.io", "pods", &["get", "list"]),
    ("", "pods/portforward", &["get", "create"]),
    (
        "apps",
        "deployments",
        &["get", "list", "create", "patch", "delete"],
    ),
    (
        "batch",
        "jobs",
        &["get", "list", "create", "patch", "delete"],
    ),
    (
        "networking.k8s.io",
        "networkpolicies",
        &["get", "list", "create", "patch", "delete"],
    ),
    (
        "networking.k8s.io",
        "ingresses",
        &["get", "list", "create", "patch", "delete"],
    ),
    (
        "spire.spiffe.io",
        "clusterspiffeids",
        &["get", "list", "create", "patch", "delete"],
    ),
];

const VERB_ORDER: &[&str] = &[
    "get", "list", "watch", "create", "update", "patch", "delete",
];

/// The rights of the studio's service account: everything the doctor checks or reads
/// ([`crate::rights`], one table for both, so the studio's own cluster check passes), plus
/// [`EXTRA_RIGHTS`]. Resources with the same group and verbs share a rule.
pub fn cluster_rules() -> Value {
    let table = REQUIRED_RIGHTS
        .iter()
        .chain(std::iter::once(&OPENBAO_PROXY))
        .chain(DOCTOR_READS)
        .map(|right| (right.group, right.resource, right.verbs));
    let extra = EXTRA_RIGHTS.iter().copied();
    // (group, resource, verbs) in order of first appearance, the verbs merged.
    let mut merged: Vec<(&str, &str, Vec<&str>)> = Vec::new();
    for (group, resource, verbs) in table.chain(extra) {
        match merged
            .iter_mut()
            .find(|(g, r, _)| *g == group && *r == resource)
        {
            Some((_, _, have)) => have.extend(
                verbs
                    .iter()
                    .filter(|v| !have.contains(v))
                    .copied()
                    .collect::<Vec<_>>(),
            ),
            None => merged.push((group, resource, verbs.to_vec())),
        }
    }
    let mut rules: Vec<(&str, Vec<&str>, Vec<&str>)> = Vec::new();
    for (group, resource, mut verbs) in merged {
        verbs.sort_by_key(|v| VERB_ORDER.iter().position(|o| o == v));
        match rules
            .iter_mut()
            .find(|(g, _, v)| *g == group && *v == verbs)
        {
            Some((_, resources, _)) => resources.push(resource),
            None => rules.push((group, vec![resource], verbs)),
        }
    }
    Value::Array(
        rules
            .into_iter()
            .map(|(group, resources, verbs)| json!({"apiGroups": [group], "resources": resources, "verbs": verbs}))
            .collect(),
    )
}

/// The objects in the order they are applied.
pub fn render(settings: &StudioSettings) -> Vec<Value> {
    let ns = settings.namespace.as_str();
    let subject = json!([{"kind": "ServiceAccount", "name": NAME, "namespace": ns}]);
    let mut namespace =
        json!({"apiVersion": "v1", "kind": "Namespace", "metadata": meta(ns, None)});
    namespace["metadata"]["labels"]["pod-security.kubernetes.io/enforce"] = json!("restricted");
    namespace["metadata"]["annotations"] = json!({OWNER_ANNOTATION: OWNER});
    let mut account =
        json!({"apiVersion": "v1", "kind": "ServiceAccount", "metadata": meta(NAME, Some(ns))});
    if let Some(secret) = &settings.pull_secret {
        account["imagePullSecrets"] = json!([{ "name": secret }]);
    }
    let mut claim_spec = json!({"accessModes": ["ReadWriteOnce"],
        "resources": {"requests": {"storage": settings.storage_size}}});
    if let Some(class) = &settings.storage_class {
        claim_spec["storageClassName"] = json!(class);
    }
    vec![
        namespace,
        account,
        json!({"apiVersion": "rbac.authorization.k8s.io/v1", "kind": "ClusterRole",
            "metadata": meta(NAME, None), "rules": cluster_rules()}),
        json!({"apiVersion": "rbac.authorization.k8s.io/v1", "kind": "ClusterRoleBinding",
            "metadata": meta(NAME, None), "subjects": subject,
            "roleRef": {"apiGroup": "rbac.authorization.k8s.io", "kind": "ClusterRole", "name": NAME}}),
        // Stage 2: one Lease per workspace in the studio's own namespace.
        json!({"apiVersion": "rbac.authorization.k8s.io/v1", "kind": "Role",
            "metadata": meta("ahornblatt-studio-leases", Some(ns)),
            "rules": [{"apiGroups": ["coordination.k8s.io"], "resources": ["leases"],
                "verbs": ["get", "list", "watch", "create", "update", "patch", "delete"]}]}),
        json!({"apiVersion": "rbac.authorization.k8s.io/v1", "kind": "RoleBinding",
            "metadata": meta("ahornblatt-studio-leases", Some(ns)), "subjects": subject,
            "roleRef": {"apiGroup": "rbac.authorization.k8s.io", "kind": "Role", "name": "ahornblatt-studio-leases"}}),
        json!({"apiVersion": "v1", "kind": "PersistentVolumeClaim",
            "metadata": meta("ahornblatt-studio-data", Some(ns)), "spec": claim_spec}),
        json!({"apiVersion": "v1", "kind": "Secret", "type": "Opaque",
            "metadata": meta(SECRET, Some(ns))}),
        deployment(settings),
        json!({"apiVersion": "v1", "kind": "Service", "metadata": meta(NAME, Some(ns)),
            "spec": {"type": "ClusterIP", "selector": pod_labels(),
                "ports": [{"name": "http", "port": 80, "targetPort": "http"}]}}),
        json!({"apiVersion": "networking.k8s.io/v1", "kind": "NetworkPolicy",
            "metadata": meta(INGRESS_POLICY, Some(ns)),
            "spec": {"podSelector": {"matchLabels": pod_labels()}, "policyTypes": ["Ingress"],
                "ingress": [{
                    "from": settings.tunnel_sources().iter().map(TunnelSource::peer)
                        // Stage 2: the instances forward requests to each other.
                        .chain([json!({"podSelector": {"matchLabels": pod_labels()}})])
                        .collect::<Vec<_>>(),
                    "ports": [{"protocol": "TCP", "port": PORT}]}]}}),
    ]
}

fn deployment(settings: &StudioSettings) -> Value {
    let ns = settings.namespace.as_str();
    let probe = |period: u64, failures: u64| {
        json!({"httpGet": {"path": "/health", "port": "http"},
            "periodSeconds": period, "failureThreshold": failures, "timeoutSeconds": 3})
    };
    let env = [
        ("AHORNBLATT_STUDIO_CLUSTER", "true"),
        ("HOME", "/data/home"),
        ("CARGO_HOME", "/data/cache/cargo"),
        ("CARGO_TARGET_DIR", "/data/cache/target"),
        ("TMPDIR", "/tmp"),
    ]
    .map(|(name, value)| json!({"name": name, "value": value}));
    let mut pod = json!({
        "serviceAccountName": NAME,
        "automountServiceAccountToken": true,
        "terminationGracePeriodSeconds": 30,
        "securityContext": {"runAsNonRoot": true, "runAsUser": UID, "runAsGroup": UID,
            "fsGroup": UID, "seccompProfile": {"type": "RuntimeDefault"}},
        "containers": [{
            "name": "studio",
            "image": settings.image,
            "command": ["ahornblatt-studio"],
            "args": ["serve"],
            "ports": [{"name": "http", "containerPort": PORT}],
            "env": env,
            "securityContext": {"allowPrivilegeEscalation": false, "readOnlyRootFilesystem": true,
                "capabilities": {"drop": ["ALL"]}},
            "resources": {"requests": {"cpu": "500m", "memory": "1Gi"},
                "limits": {"memory": settings.memory_limit}},
            "volumeMounts": [
                {"name": "data", "mountPath": DATA_DIR},
                {"name": "tmp", "mountPath": "/tmp"},
                // The whole directory, never one file by subPath: only a directory follows an
                // update of the Secret.
                {"name": "secrets", "mountPath": SECRETS_DIR, "readOnly": true},
            ],
            "startupProbe": probe(5, 60),
            "readinessProbe": probe(5, 3),
            "livenessProbe": probe(10, 6),
        }],
        "volumes": [
            {"name": "data", "persistentVolumeClaim": {"claimName": "ahornblatt-studio-data"}},
            {"name": "tmp", "emptyDir": {}},
            {"name": "secrets", "secret": {"secretName": SECRET, "optional": true}},
        ],
    });
    if let Some(secret) = &settings.pull_secret {
        pod["imagePullSecrets"] = json!([{ "name": secret }]);
    }
    json!({"apiVersion": "apps/v1", "kind": "Deployment", "metadata": meta(NAME, Some(ns)),
        "spec": {
            "replicas": settings.replicas,
            // The volume is ReadWriteOnce: the old pod goes first (stage 2 needs a shared volume).
            "strategy": {"type": "Recreate"},
            "selector": {"matchLabels": pod_labels()},
            "template": {"metadata": {"labels": pod_labels()}, "spec": pod}}})
}

fn kind_of(kind: &str) -> Result<Kind, String> {
    Ok(match kind {
        "Namespace" => kinds::NAMESPACE,
        "ServiceAccount" => kinds::SERVICE_ACCOUNT,
        "ClusterRole" => kinds::CLUSTER_ROLE,
        "ClusterRoleBinding" => kinds::CLUSTER_ROLE_BINDING,
        "Role" => kinds::ROLE,
        "RoleBinding" => kinds::ROLE_BINDING,
        "PersistentVolumeClaim" => kinds::PERSISTENT_VOLUME_CLAIM,
        "Secret" => kinds::SECRET,
        "Deployment" => kinds::DEPLOYMENT,
        "Service" => kinds::SERVICE,
        "NetworkPolicy" => kinds::NETWORK_POLICY,
        other => return Err(format!("cannot apply an object of kind {other}")),
    })
}

/// The tunnel sources of the NetworkPolicy `ahornblatt-studio-ingress` that is already in the
/// namespace: every `from` entry that selects a namespace by `kubernetes.io/metadata.name` (with
/// its pod labels, if any); the studio pods' own entry is not one. `None`: no policy, or no such
/// entry. `studio deploy` reuses them, so a deploy without tunnel options does not reset a tunnel
/// that was set up with them.
pub async fn existing_tunnel(
    cluster: &Cluster,
    namespace: &str,
) -> Result<Option<Vec<TunnelSource>>, String> {
    let policy = cluster
        .get(&kinds::NETWORK_POLICY, Some(namespace), INGRESS_POLICY)
        .await
        .map_err(|error| format!("NetworkPolicy {INGRESS_POLICY}: {error}"))?;
    let sources: Vec<TunnelSource> = policy
        .iter()
        .flat_map(|policy| policy["spec"]["ingress"].as_array().into_iter().flatten())
        .flat_map(|rule| rule["from"].as_array().into_iter().flatten())
        .filter_map(|peer| {
            let namespace =
                peer["namespaceSelector"]["matchLabels"]["kubernetes.io/metadata.name"].as_str()?;
            let pod_selector = peer["podSelector"]["matchLabels"]
                .as_object()
                .into_iter()
                .flatten()
                .filter_map(|(key, value)| Some((key.clone(), value.as_str()?.to_owned())))
                .collect();
            Some(TunnelSource {
                namespace: namespace.to_owned(),
                pod_selector,
            })
        })
        .collect();
    Ok(Some(sources).filter(|sources| !sources.is_empty()))
}

/// Refuses a namespace that exists but is not the studio's or belongs to another owner.
pub async fn check_namespace(cluster: &Cluster, namespace: &str) -> Result<(), String> {
    let Some(existing) = cluster
        .get(&kinds::NAMESPACE, None, namespace)
        .await
        .map_err(|error| format!("Namespace {namespace}: {error}"))?
    else {
        return Ok(());
    };
    if existing["metadata"]["labels"][COMPONENT_LABEL] != "studio" {
        return Err(format!(
            "namespace {namespace} exists and was not made by `ahornblatt-k8-ops studio deploy` (it lacks the label {COMPONENT_LABEL}=studio); choose another --namespace"
        ));
    }
    match existing["metadata"]["annotations"][OWNER_ANNOTATION].as_str() {
        Some(owner) if owner != OWNER => Err(format!(
            "namespace {namespace} belongs to {owner} (annotation {OWNER_ANNOTATION}), not to {OWNER}"
        )),
        _ => Ok(()),
    }
}

/// Applies [`render`] in order. `on_applied` hears of each object right after it was done.
pub async fn apply(
    cluster: &Cluster,
    settings: &StudioSettings,
    on_applied: &mut impl FnMut(&Applied),
) -> Result<Vec<Applied>, String> {
    let ns = settings.namespace.as_str();
    check_namespace(cluster, ns).await?;
    let mut done = Vec::new();
    for object in render(settings) {
        let kind_name = object["kind"].as_str().unwrap_or("");
        let name = object["metadata"]["name"].as_str().unwrap_or("");
        let kind = kind_of(kind_name)?;
        let scope = kind.namespaced.then_some(ns);
        let fail = |error: ahornblatt_k8s::K8sError| format!("{kind_name} {name}: {error}");
        let outcome = if kind_name == "Secret"
            && cluster
                .get(&kind, scope, name)
                .await
                .map_err(fail)?
                .is_some()
        {
            // The tokens in it are not ours to replace.
            ApplyOutcome::Unchanged
        } else {
            cluster
                .ensure(&kind, scope, &object)
                .await
                .map_err(fail)?
                .into()
        };
        let applied = Applied {
            kind: kind_name.to_owned(),
            name: name.to_owned(),
            outcome,
        };
        on_applied(&applied);
        done.push(applied);
    }
    Ok(done)
}

/// Puts one value into the Secret (a merge patch of `stringData`: the other keys stay). The Secret
/// must exist (`studio deploy` makes it) and `key` must be one of [`SECRET_KEYS`].
pub async fn set_secret(
    cluster: &Cluster,
    namespace: &str,
    key: &str,
    value: &str,
) -> Result<(), String> {
    if !SECRET_KEYS.contains(&key) {
        return Err(format!(
            "unknown secret '{key}' (known: {})",
            SECRET_KEYS.join(", ")
        ));
    }
    check_namespace(cluster, namespace).await?;
    let missing = || {
        format!(
            "Secret {namespace}/{SECRET} not found: run `ahornblatt-k8-ops studio deploy` first"
        )
    };
    if cluster
        .get(&kinds::SECRET, Some(namespace), SECRET)
        .await
        .map_err(|error| error.to_string())?
        .is_none()
    {
        return Err(missing());
    }
    cluster
        .patch(
            &kinds::SECRET,
            Some(namespace),
            SECRET,
            &json!({"stringData": {key: value}}),
        )
        .await
        .map_err(|error| format!("Secret {SECRET}: {error}"))
}

/// Removes what [`apply` ] made; with `purge_data` also the volume and the Secret, by deleting the
/// namespace. Each step is reported only if the object existed.
pub async fn undeploy(
    cluster: &Cluster,
    namespace: &str,
    purge_data: bool,
) -> Result<Vec<Applied>, String> {
    let Some(_) = cluster
        .get(&kinds::NAMESPACE, None, namespace)
        .await
        .map_err(|error| format!("Namespace {namespace}: {error}"))?
    else {
        return Ok(Vec::new());
    };
    check_namespace(cluster, namespace).await?;
    let mut steps: Vec<(&str, Kind, Option<&str>, &str)> = vec![
        (
            "NetworkPolicy",
            kinds::NETWORK_POLICY,
            Some(namespace),
            "ahornblatt-studio-ingress",
        ),
        ("Service", kinds::SERVICE, Some(namespace), NAME),
        ("Deployment", kinds::DEPLOYMENT, Some(namespace), NAME),
        (
            "RoleBinding",
            kinds::ROLE_BINDING,
            Some(namespace),
            "ahornblatt-studio-leases",
        ),
        (
            "Role",
            kinds::ROLE,
            Some(namespace),
            "ahornblatt-studio-leases",
        ),
        (
            "ClusterRoleBinding",
            kinds::CLUSTER_ROLE_BINDING,
            None,
            NAME,
        ),
        ("ClusterRole", kinds::CLUSTER_ROLE, None, NAME),
        (
            "ServiceAccount",
            kinds::SERVICE_ACCOUNT,
            Some(namespace),
            NAME,
        ),
    ];
    if purge_data {
        steps.push(("Namespace", kinds::NAMESPACE, None, namespace));
    }
    let mut done = Vec::new();
    for (kind_name, kind, scope, name) in steps {
        if cluster
            .delete(&kind, scope, name)
            .await
            .map_err(|error| format!("{kind_name} {name}: {error}"))?
        {
            done.push(Applied {
                kind: kind_name.to_owned(),
                name: name.to_owned(),
                outcome: ApplyOutcome::Deleted,
            });
        }
    }
    Ok(done)
}

/// How [`wait_ready`] ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Waited {
    Ready,
    /// A fatal waiting reason of the pod, or no answer in time: why.
    Failed(String),
}

const FATAL: &[&str] = &[
    "ImagePullBackOff",
    "ErrImagePull",
    "InvalidImageName",
    "CrashLoopBackOff",
    "CreateContainerConfigError",
    "CreateContainerError",
];

/// Waits for the Deployment to be rolled out and `/health` to answer through the API server's
/// service proxy.
pub async fn wait_ready(
    cluster: &Cluster,
    namespace: &str,
    timeout: Duration,
) -> Result<Waited, String> {
    let started = Instant::now();
    let health = format!("/api/v1/namespaces/{namespace}/services/http:{NAME}:80/proxy/health");
    let selector = format!("app.kubernetes.io/name={NAME}");
    let mut state = "no pod yet".to_owned();
    loop {
        let deployment = cluster
            .get(&kinds::DEPLOYMENT, Some(namespace), NAME)
            .await
            .map_err(|error| format!("Deployment {NAME}: {error}"))?
            .ok_or_else(|| format!("Deployment {NAME} disappeared"))?;
        let pods = cluster
            .list(&kinds::POD, Some(namespace), Some(&selector))
            .await
            .map_err(|error| error.to_string())?;
        if let Some(info) = pods.last().map(crate::rollout::pod_info) {
            if let Some(reason) = info.waiting.as_deref().filter(|r| FATAL.contains(r)) {
                return Ok(Waited::Failed(format!(
                    "pod {}: {reason} ({} restart(s))",
                    info.name, info.restarts
                )));
            }
            state = format!(
                "pod {}: {}, {}ready",
                info.name,
                info.phase,
                if info.ready { "" } else { "not " }
            );
        }
        if crate::rollout::rolled_out(&deployment) {
            match cluster.raw("GET", &health, &[], None).await {
                Ok((200, _)) => return Ok(Waited::Ready),
                Ok((status, _)) => state = format!("/health answers HTTP {status}"),
                Err(error) => state = format!("/health is not reachable: {error}"),
            }
        }
        if started.elapsed() >= timeout {
            return Ok(Waited::Failed(format!(
                "not ready after {} s ({state})",
                timeout.as_secs()
            )));
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}
