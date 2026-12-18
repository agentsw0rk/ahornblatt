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
use crate::callers::{self, Callers};
use crate::names::AGENT_LABEL;
use crate::owner::OWNER_ANNOTATION;
use crate::render::{DeployInput, DeploySettings, OtelSettings};
use crate::rights::{DOCTOR_READS, OPENBAO_PROXY, REQUIRED_RIGHTS};

/// Name of the Deployment, Service, ServiceAccount and the cluster-wide role.
pub const NAME: &str = "ahornblatt-studio";
/// The default namespace.
pub const DEFAULT_NAMESPACE: &str = "ahornblatt-studio";
/// The Secret the studio reads its tokens from (mounted at [`SECRETS_DIR`]).
pub const SECRET: &str = "ahornblatt-studio-secrets";
/// The key of the token of other A2A clients in [`SECRET`] (ADR-0147 Q34); the studio pod gets it
/// as `AHORNBLATT_STUDIO_A2A_TOKEN`, when it is set, and reads it at its start.
pub const A2A_TOKEN_KEY: &str = "a2a-token";
/// The keys of [`SECRET`] (one file each); `studio secret set` accepts only these.
pub const SECRET_KEYS: &[&str] = &[
    "github-login",
    "github-token",
    "registry-server",
    "registry-username",
    "registry-token",
    "openbao-token",
    A2A_TOKEN_KEY,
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
const SPIFFE_SOCKET: &str = "unix:///spiffe-workload-api/agent.sock";
/// The SPIFFE ID template of the `ClusterSPIFFEID`s of this tool (the same as the agents').
const SPIFFE_ID_TEMPLATE: &str =
    "spiffe://{{ .TrustDomain }}/ns/{{ .PodMeta.Namespace }}/sa/{{ .PodSpec.ServiceAccountName }}";

/// The assistant agent's name (Deployment, Service, ServiceAccount, ClusterSPIFFEID).
pub const ASSISTANT: &str = "ahornblatt-assistant";
/// The Secret of the assistant: its (never shown) server token and the model keys.
pub const ASSISTANT_SECRET: &str = "ahornblatt-assistant-secrets";
/// The key of the generated server token in [`ASSISTANT_SECRET`].
pub const ASSISTANT_TOKEN_KEY: &str = "server-token";
/// The model keys `studio secret set` stores in [`ASSISTANT_SECRET`]; the pod gets each as the
/// variable of the same name, when it is set.
pub const ASSISTANT_KEYS: &[&str] = &[
    "OPENAI_API_KEY",
    "ANTHROPIC_API_KEY",
    "GEMINI_API_KEY",
    "OPENROUTER_API_KEY",
    "MISTRAL_API_KEY",
    "GROQ_API_KEY",
];
/// The annotation of the assistant's Deployment that says its image is not the release's: the
/// studio's Deploy of the assistant workspace set it (ADR-0147 Q35), and `studio deploy` keeps it.
pub const IMAGE_SOURCE: &str = "ahornblatt.io/assistant-image-source";
/// The value of [`IMAGE_SOURCE`].
pub const FROM_WORKSPACE: &str = "workspace";
/// The name of the container in a rendered agent Deployment.
const AGENT_CONTAINER: &str = "ahornblatt";

/// The assistant's Deployment as it is in the cluster.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveAssistant {
    pub image: String,
    /// [`IMAGE_SOURCE`] says the image was deployed from the assistant workspace.
    pub own_image: bool,
}

/// The Deployment [`ASSISTANT`] of `namespace`; `None` when there is none.
pub async fn assistant_deployment(
    cluster: &Cluster,
    namespace: &str,
) -> Result<Option<LiveAssistant>, String> {
    let fail = |error: String| format!("Deployment {ASSISTANT}: {error}");
    let Some(found) = cluster
        .get(&kinds::DEPLOYMENT, Some(namespace), ASSISTANT)
        .await
        .map_err(|error| fail(error.to_string()))?
    else {
        return Ok(None);
    };
    let image = found["spec"]["template"]["spec"]["containers"]
        .as_array()
        .and_then(|all| all.iter().find(|c| c["name"] == AGENT_CONTAINER))
        .and_then(|container| container["image"].as_str())
        .ok_or_else(|| fail(format!("it has no container '{AGENT_CONTAINER}'")))?;
    Ok(Some(LiveAssistant {
        image: image.to_owned(),
        own_image: found["metadata"]["annotations"][IMAGE_SOURCE] == FROM_WORKSPACE,
    }))
}

/// Sets the container image of the assistant's Deployment and its [`IMAGE_SOURCE`] mark
/// (`None` removes it); nothing else changes, and a missing Deployment is an error.
async fn patch_assistant_image(
    cluster: &Cluster,
    namespace: &str,
    image: &str,
    mark: Option<&str>,
) -> Result<(), String> {
    let patch = json!({"metadata": {"annotations": {IMAGE_SOURCE: mark}},
        "spec": {"template": {"spec": {"containers": [
            {"name": AGENT_CONTAINER, "image": image}]}}}});
    cluster
        .patch_strategic(&kinds::DEPLOYMENT, Some(namespace), ASSISTANT, &patch)
        .await
        .map_err(|error| format!("Deployment {ASSISTANT}: {error}"))
}

/// Gives the running assistant an image built from the assistant workspace.
pub async fn set_workspace_image(
    cluster: &Cluster,
    namespace: &str,
    image: &str,
) -> Result<(), String> {
    patch_assistant_image(cluster, namespace, image, Some(FROM_WORKSPACE)).await
}

/// The variable of [`ASSISTANT_KEYS`] that holds the key of `provider`: `None` for a provider without a
/// key (`ollama`, `bedrock` uses the AWS credentials of the pod), an error for a provider the
/// assistant's Secret has no key for.
pub fn model_key_of(provider: &str) -> Result<Option<&'static str>, String> {
    Ok(match provider {
        "ollama" | "bedrock" => None,
        "openai" => Some("OPENAI_API_KEY"),
        "anthropic" => Some("ANTHROPIC_API_KEY"),
        "gemini" => Some("GEMINI_API_KEY"),
        "openrouter" => Some("OPENROUTER_API_KEY"),
        "mistral" => Some("MISTRAL_API_KEY"),
        "groq" => Some("GROQ_API_KEY"),
        other => {
            return Err(format!(
                "the assistant's Secret has no key for the provider '{other}' (known: ollama, openai, anthropic, gemini, openrouter, mistral, groq)"
            ));
        }
    })
}

/// Whether the assistant's Secret holds no value for `key` (a missing Secret counts as holding none).
pub async fn model_key_missing(
    cluster: &Cluster,
    namespace: &str,
    key: &str,
) -> Result<bool, String> {
    let secret = cluster
        .get(&kinds::SECRET, Some(namespace), ASSISTANT_SECRET)
        .await
        .map_err(|error| format!("Secret {ASSISTANT_SECRET}: {error}"))?;
    Ok(secret.is_none_or(|secret| {
        ["data", "stringData"]
            .iter()
            .all(|field| secret[field][key].as_str().is_none_or(str::is_empty))
    }))
}

/// The egress of the assistant (ADR-0147 rollout follow-up): what `ahornblatt-egress` derives for the
/// model provider (the spec of the assistant template has just that model), the studio's mTLS port and the
/// collector of `--otel`, planned like `agent deploy --egress`, so DNS and nothing else besides. `None`
/// without an assistant or a provider. Only the template's own provider is covered, not the `allowed`
/// models of other providers.
pub async fn assistant_egress(
    cluster: &Cluster,
    resolver: &crate::egress::Resolver,
    settings: &StudioSettings,
) -> Result<Option<crate::egress::Plan>, String> {
    let Some(provider) = settings
        .assistant
        .as_ref()
        .and_then(|assistant| assistant.provider.as_deref())
    else {
        return Ok(None);
    };
    let ns = settings.namespace.as_str();
    let spec = ahornblatt_spec::AgentSpec::parse(
        &json!({"spec_version": 1, "name": ASSISTANT, "model": {"provider": provider, "id": "model"},
            "graph": {"nodes": [], "edges": []}})
        .to_string(),
    )
    .map_err(|error| format!("the assistant's spec: {error:?}"))?;
    let otel = settings.otel.as_ref().map(|otel| otel.endpoint.clone());
    let mut destinations = ahornblatt_egress::resolve_all(
        &ahornblatt_egress::derive_spec(
            &spec,
            "",
            &ahornblatt_egress::Options {
                credentials_toml: None,
                otel: otel.is_some(),
            },
        ),
        &|name| {
            (name == ahornblatt_egress::OTLP_ENDPOINT)
                .then(|| otel.clone())
                .flatten()
        },
    );
    destinations.push(ahornblatt_egress::Destination {
        scheme: Some("https".to_owned()),
        host: Some(format!("{NAME}.{ns}.svc")),
        port: Some(MTLS_PORT),
        any_port: false,
        purpose: "the studio's tools (MCP over mTLS)".to_owned(),
        pointer: "AHORNBLATT_STUDIO_URL".to_owned(),
        phase: ahornblatt_egress::Phase::Run,
        from_env: None,
    });
    Ok(Some(
        crate::egress::plan(
            cluster,
            resolver,
            ASSISTANT,
            ns,
            &destinations,
            &crate::egress::EgressOptions::default(),
        )
        .await,
    ))
}

/// The mTLS port of the studio (`/mcp`, for the assistant) and of the assistant (A2A, for the studio).
pub const MTLS_PORT: u16 = 8443;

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
    /// The identity service the studio exchanges people's tokens at (`--identity`, ADR-0144 D9).
    pub identity: Option<StudioIdentity>,
    /// The assistant agent next to the studio (ADR-0147 D9); none: the studio has no assistant.
    pub assistant: Option<AssistantSettings>,
    /// Traces of the studio and its assistant (`studio deploy --otel`): the studio exports its API spans
    /// and the assistant its agent spans to this collector (ADR-0145 D4).
    pub otel: Option<OtelSettings>,
}

/// The assistant agent as `studio deploy` makes it: in the studio's namespace, so one set of
/// policies, one owner and one `undeploy` cover both, and the studio's pod selector is all a
/// NetworkPolicy needs to say "only the studio".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssistantSettings {
    /// The assistant image of the studio's version (`scripts/build-studio-image.sh local --assistant`).
    pub image: String,
    /// The cluster's trust domain: the callers and the studio's variables name SPIFFE IDs.
    pub trust_domain: String,
    /// The token of the assistant's plain port: written into the Secret only when it is missing,
    /// never rendered, never shown; nobody is meant to know it (the port is closed to everyone
    /// but needs a token to start).
    pub server_token: String,
    /// The model provider of the assistant image (`--assistant-provider`), e.g. `anthropic`; none:
    /// unknown, so its key is not checked.
    pub provider: Option<String>,
    /// The NetworkPolicy `ahornblatt-egress` of the assistant ([`assistant_egress`]); none: no
    /// egress restriction (provider unknown).
    pub egress_policy: Option<Value>,
    /// Replace an image deployed from the assistant workspace ([`IMAGE_SOURCE`]) by `image`
    /// (`--replace-assistant`); without it [`apply`] keeps such an image.
    pub replace_own_image: bool,
}

impl AssistantSettings {
    fn id_of(&self, namespace: &str, account: &str) -> String {
        format!("spiffe://{}/ns/{namespace}/sa/{account}", self.trust_domain)
    }

    /// The studio's SPIFFE ID: the only caller of the assistant.
    pub fn studio_id(&self, namespace: &str) -> String {
        self.id_of(namespace, NAME)
    }

    /// The assistant's SPIFFE ID: the only caller the studio admits on `/mcp`.
    pub fn assistant_id(&self, namespace: &str) -> String {
        self.id_of(namespace, ASSISTANT)
    }
}

/// The identity service as the pod is told: `AHORNBLATT_IDENTITY_URL` and `_SPIFFE_ID`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StudioIdentity {
    pub url: String,
    pub spiffe_id: String,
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
    // The schedules of a harness (ADR-0148).
    (
        "batch",
        "cronjobs",
        &["get", "list", "create", "patch", "delete"],
    ),
    // The sandbox class of a worker harness (ADR-0142): Deploy checks that the RuntimeClass exists.
    ("node.k8s.io", "runtimeclasses", &["get"]),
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
    let mut objects = vec![
        namespace,
        account,
        // `spiffe://<trust domain>/ns/<namespace>/sa/ahornblatt-studio` (ADR-0144 D9).
        json!({"apiVersion": "spire.spiffe.io/v1alpha1", "kind": "ClusterSPIFFEID",
            "metadata": meta(NAME, None),
            "spec": {"spiffeIDTemplate": SPIFFE_ID_TEMPLATE,
                "podSelector": {"matchLabels": pod_labels()},
                "namespaceSelector": {"matchLabels": {"kubernetes.io/metadata.name": ns}}}}),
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
                "ports": service_ports(settings)}}),
        json!({"apiVersion": "networking.k8s.io/v1", "kind": "NetworkPolicy",
            "metadata": meta(INGRESS_POLICY, Some(ns)),
            "spec": {"podSelector": {"matchLabels": pod_labels()}, "policyTypes": ["Ingress"],
                "ingress": studio_ingress(settings)}}),
    ];
    if let Some(assistant) = &settings.assistant {
        objects.extend(assistant_objects(settings, assistant));
    }
    objects
}

fn service_ports(settings: &StudioSettings) -> Value {
    let mut ports = vec![json!({"name": "http", "port": 80, "targetPort": "http"})];
    if settings.assistant.is_some() {
        ports.push(json!({"name": "mtls", "port": MTLS_PORT, "targetPort": "mtls"}));
    }
    json!(ports)
}

/// The tunnel and the studio's own pods reach the HTTP port; with an assistant its pods also reach
/// the mTLS port (and nothing else does).
fn studio_ingress(settings: &StudioSettings) -> Value {
    let mut rules = vec![json!({
        "from": settings.tunnel_sources().iter().map(TunnelSource::peer)
            // Stage 2: the instances forward requests to each other.
            .chain([json!({"podSelector": {"matchLabels": pod_labels()}})])
            .collect::<Vec<_>>(),
        "ports": [{"protocol": "TCP", "port": PORT}]})];
    if settings.assistant.is_some() {
        rules.push(json!({
            "from": [{"podSelector": {"matchLabels": {AGENT_LABEL: ASSISTANT}}}],
            "ports": [{"protocol": "TCP", "port": MTLS_PORT}]}));
    }
    json!(rules)
}

/// The assistant's objects (ADR-0147 D9): the objects of an agent deploy (`render`), with the
/// callers set to exactly the studio and the policy closed to everything but the studio's pods on
/// the mTLS port, plus what `agent add` makes for an agent (ServiceAccount, ClusterSPIFFEID) and
/// its Secret. The model keys and the token come from the Secret as optional variables.
fn assistant_objects(settings: &StudioSettings, assistant: &AssistantSettings) -> Vec<Value> {
    let ns = settings.namespace.as_str();
    let callers: Callers = [(assistant.studio_id(ns), "studio".to_owned())].into();
    let input = DeployInput {
        agent: ASSISTANT.to_owned(),
        namespace: ns.to_owned(),
        settings: DeploySettings {
            image: assistant.image.clone(),
            port: 8080,
            mtls_port: MTLS_PORT,
            replicas: settings.replicas,
            cpu: None,
            memory: Some("512Mi".to_owned()),
            data_size: None,
            host: None,
            tls_issuer: None,
            ingress_class: None,
            otel: settings.otel.clone(),
            // The events of its runs (tool calls, approvals) go to the pod log as JSON lines.
            events: true,
            checkpoints: false,
        },
        env: vec![(
            "AHORNBLATT_STUDIO_URL".to_owned(),
            format!("https://{NAME}.{ns}.svc:{MTLS_PORT}/mcp"),
        )],
        config:
            "# the model keys come from the environment (Secret ahornblatt-assistant-secrets)\n"
                .to_owned(),
        tree: None,
        identity: None,
        callers: Some(callers.clone()),
        users: None,
        pull_secret: None,
        egress_policy: assistant.egress_policy.clone(),
        worker: None,
    };
    let mut objects = crate::render::render(&input);
    // `render` leaves an existing callers map alone; here it is always exactly the studio.
    objects.insert(1, callers::callers_object(ns, &callers));
    let secret_env = |name: &str, key: &str, optional: bool| json!({"name": name, "valueFrom": {"secretKeyRef": {"name": ASSISTANT_SECRET, "key": key, "optional": optional}}});
    for object in &mut objects {
        match (object["kind"].as_str(), object["metadata"]["name"].as_str()) {
            (Some("Deployment"), _) => {
                let env = &mut object["spec"]["template"]["spec"]["containers"][0]["env"];
                env.as_array_mut().unwrap().push(secret_env(
                    "AHORNBLATT_SERVER_TOKEN",
                    ASSISTANT_TOKEN_KEY,
                    false,
                ));
                env.as_array_mut()
                    .unwrap()
                    .extend(ASSISTANT_KEYS.iter().map(|key| secret_env(key, key, true)));
            }
            (Some("NetworkPolicy"), Some(name)) if name == callers::NETWORK_POLICY => {
                // The plain port is closed: only the studio's pods, only the mTLS port.
                object["spec"]["ingress"] = json!([{
                    "from": [{"podSelector": {"matchLabels": pod_labels()}}],
                    "ports": [{"protocol": "TCP", "port": MTLS_PORT}]}]);
            }
            _ => {}
        }
    }
    let mut account =
        crate::objects::service_account_object(ASSISTANT, ns, settings.pull_secret.as_deref());
    account["metadata"]["labels"] = labels();
    let first = vec![
        account,
        json!({"apiVersion": "spire.spiffe.io/v1alpha1", "kind": "ClusterSPIFFEID",
            "metadata": meta(ASSISTANT, None),
            "spec": {"spiffeIDTemplate": SPIFFE_ID_TEMPLATE,
                "podSelector": {"matchLabels": {AGENT_LABEL: ASSISTANT}},
                "namespaceSelector": {"matchLabels": {"kubernetes.io/metadata.name": ns}}}}),
        json!({"apiVersion": "v1", "kind": "Secret", "type": "Opaque",
            "metadata": meta(ASSISTANT_SECRET, Some(ns))}),
    ];
    first.into_iter().chain(objects).collect()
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
        // The studio's workload identity (ADR-0144 D9): the SPIRE agent's socket through the CSI
        // volume; a spec with `auth` loads in the pod and the run as a person can exchange.
        ("SPIFFE_ENDPOINT_SOCKET", SPIFFE_SOCKET),
        // The identity may be issued a while after the pod starts (ADR-0120).
        ("SPIFFE_FETCH_TIMEOUT", "2m"),
    ]
    .map(|(name, value)| json!({"name": name, "value": value}))
    .to_vec();
    let mut env = env;
    env.push(
        json!({"name": "AHORNBLATT_STUDIO_A2A_TOKEN", "valueFrom": {"secretKeyRef":
        {"name": SECRET, "key": A2A_TOKEN_KEY, "optional": true}}}),
    );
    if let Some(identity) = &settings.identity {
        env.push(json!({"name": "AHORNBLATT_IDENTITY_URL", "value": identity.url}));
        env.push(json!({"name": "AHORNBLATT_IDENTITY_SPIFFE_ID", "value": identity.spiffe_id}));
    }
    if let Some(otel) = &settings.otel {
        env.push(json!({"name": "OTEL_EXPORTER_OTLP_ENDPOINT", "value": otel.endpoint}));
        env.push(json!({"name": "OTEL_SERVICE_NAME", "value": NAME}));
    }
    if let Some(assistant) = &settings.assistant {
        env.push(json!({"name": "AHORNBLATT_STUDIO_ASSISTANT_SPIFFE_ID",
            "value": assistant.assistant_id(ns)}));
        env.push(json!({"name": "AHORNBLATT_STUDIO_ASSISTANT_URL",
            "value": format!("https://{ASSISTANT}.{ns}.svc:{MTLS_PORT}")}));
    }
    let mut ports = vec![json!({"name": "http", "containerPort": PORT})];
    if settings.assistant.is_some() {
        ports.push(json!({"name": "mtls", "containerPort": MTLS_PORT}));
    }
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
            "ports": ports,
            "env": env,
            "securityContext": {"allowPrivilegeEscalation": false, "readOnlyRootFilesystem": true,
                "capabilities": {"drop": ["ALL"]}},
            "resources": {"requests": {"cpu": "500m", "memory": "1Gi"},
                "limits": {"memory": settings.memory_limit}},
            "volumeMounts": [
                {"name": "data", "mountPath": DATA_DIR},
                {"name": "tmp", "mountPath": "/tmp"},
                {"name": "spiffe-workload-api", "mountPath": "/spiffe-workload-api", "readOnly": true},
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
            {"name": "spiffe-workload-api", "csi": {"driver": "csi.spiffe.io", "readOnly": true}},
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
        "ClusterSPIFFEID" => kinds::CLUSTER_SPIFFE_ID,
        "ConfigMap" => kinds::CONFIG_MAP,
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
        // An image from the assistant workspace stays, unless the release image is asked for.
        let own = match kind_name == "Deployment" && name == ASSISTANT {
            true => assistant_deployment(cluster, ns)
                .await?
                .filter(|live| live.own_image),
            false => None,
        };
        let replace = settings
            .assistant
            .as_ref()
            .is_some_and(|assistant| assistant.replace_own_image);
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
            let mut written = object.clone();
            if name == ASSISTANT_SECRET
                && let Some(assistant) = &settings.assistant
            {
                // Only here, only for a Secret that does not exist yet (see above).
                written["stringData"] = json!({ ASSISTANT_TOKEN_KEY: assistant.server_token });
            }
            if let Some(own) = own.as_ref().filter(|_| !replace) {
                written["spec"]["template"]["spec"]["containers"][0]["image"] = json!(own.image);
            }
            let mut outcome = cluster
                .ensure(&kind, scope, &written)
                .await
                .map_err(fail)?
                .into();
            // The apply is skipped when its own object did not change, so the live image is
            // patched by hand.
            if own.is_some() && replace {
                let image = object["spec"]["template"]["spec"]["containers"][0]["image"]
                    .as_str()
                    .unwrap_or_default();
                patch_assistant_image(cluster, ns, image, None).await?;
                outcome = ApplyOutcome::Updated;
            }
            outcome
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
/// must exist (`studio deploy` makes it) and `key` must be one of [`SECRET_KEYS`] (the studio's
/// Secret) or [`ASSISTANT_KEYS`] (the assistant's).
pub async fn set_secret(
    cluster: &Cluster,
    namespace: &str,
    key: &str,
    value: &str,
) -> Result<(), String> {
    let secret = if SECRET_KEYS.contains(&key) {
        SECRET
    } else if ASSISTANT_KEYS.contains(&key) {
        ASSISTANT_SECRET
    } else {
        return Err(format!(
            "unknown secret '{key}' (known: {}; for the assistant: {})",
            SECRET_KEYS.join(", "),
            ASSISTANT_KEYS.join(", ")
        ));
    };
    check_namespace(cluster, namespace).await?;
    let missing = || {
        format!(
            "Secret {namespace}/{secret} not found: run `ahornblatt-k8-ops studio deploy` first{}",
            if secret == ASSISTANT_SECRET {
                " (without --no-assistant)"
            } else {
                ""
            }
        )
    };
    if cluster
        .get(&kinds::SECRET, Some(namespace), secret)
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
            secret,
            &json!({"stringData": {key: value}}),
        )
        .await
        .map_err(|error| format!("Secret {secret}: {error}"))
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
        // The assistant first (it is optional: each step is reported only if the object existed).
        (
            "NetworkPolicy",
            kinds::NETWORK_POLICY,
            Some(namespace),
            callers::NETWORK_POLICY,
        ),
        (
            "NetworkPolicy",
            kinds::NETWORK_POLICY,
            Some(namespace),
            crate::egress::EGRESS_POLICY,
        ),
        ("Service", kinds::SERVICE, Some(namespace), ASSISTANT),
        ("Deployment", kinds::DEPLOYMENT, Some(namespace), ASSISTANT),
        (
            "ConfigMap",
            kinds::CONFIG_MAP,
            Some(namespace),
            crate::names::CONFIG_MAP,
        ),
        (
            "ConfigMap",
            kinds::CONFIG_MAP,
            Some(namespace),
            callers::CALLERS_MAP,
        ),
        (
            "ConfigMap",
            kinds::CONFIG_MAP,
            Some(namespace),
            crate::users::USERS_MAP,
        ),
        ("ClusterSPIFFEID", kinds::CLUSTER_SPIFFE_ID, None, ASSISTANT),
        (
            "ServiceAccount",
            kinds::SERVICE_ACCOUNT,
            Some(namespace),
            ASSISTANT,
        ),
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
        ("ClusterSPIFFEID", kinds::CLUSTER_SPIFFE_ID, None, NAME),
        (
            "ServiceAccount",
            kinds::SERVICE_ACCOUNT,
            Some(namespace),
            NAME,
        ),
    ];
    // Its Secret (the token and the model keys) stays with the studio's, unless --purge-data.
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
