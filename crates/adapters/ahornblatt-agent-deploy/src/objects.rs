//! The objects of an agent deploy, each built from plain values: no reads, no writes.

use ahornblatt_k8s::hash_of;
use serde_json::{Value, json};

use crate::agent_files::{AGENT_MAP, DATA_DIR, Writable};
use crate::callers::{CALLERS_DIR, CALLERS_KEY, CALLERS_MAP};
use crate::names::*;
use crate::render::DeploySettings;
use crate::users::{USERS_DIR, USERS_KEY, USERS_MAP};
use crate::worker::{WORK_DIR, WORK_SIZE_LIMIT, WORKER_MAP, WORKER_VOLUME, WorkerDeploy};

/// The agent's service account; `pull_secret` names an image pull Secret of the namespace.
pub fn service_account_object(agent: &str, namespace: &str, pull_secret: Option<&str>) -> Value {
    let mut account = json!({"apiVersion": "v1", "kind": "ServiceAccount",
        "metadata": {"name": agent, "namespace": namespace, "labels": {MANAGED_BY: MANAGER}}});
    if let Some(secret) = pull_secret {
        account["imagePullSecrets"] = json!([{ "name": secret }]);
    }
    account
}

/// The ConfigMap `ahornblatt-config` with the agent's `ahornblatt.toml`.
pub fn config_map_object(namespace: &str, config: &str) -> Value {
    json!({"apiVersion": "v1", "kind": "ConfigMap",
        "metadata": {"name": CONFIG_MAP, "namespace": namespace, "labels": {MANAGED_BY: MANAGER}},
        "data": {CONFIG_KEY: config}})
}

/// What the pod is made of.
pub(crate) struct Plan<'a> {
    pub agent: &'a str,
    pub namespace: &'a str,
    pub settings: &'a DeploySettings,
    pub command: Option<Vec<String>>,
    pub env: Vec<(String, String)>,
    pub mounts: Vec<Value>,
    /// The writable folders of the spec tree: directories of the data volume.
    pub writable: Vec<Writable>,
    /// The command takes flags (a tree or a worker): no `SERVER_PORT`, no switches by variable.
    pub has_agent_map: bool,
    /// The envelopes of a worker harness (ADR-0142).
    pub worker: Option<&'a WorkerDeploy>,
    /// `(AHORNBLATT_IDENTITY_URL, AHORNBLATT_IDENTITY_SPIFFE_ID)` with `--identity`.
    pub identity: Option<(String, String)>,
}

/// Default CPU request of the agent container. Measured on an idle agent pod (2026-11-21, owner's
/// cluster): about 0.2 millicores CPU and 4 MiB memory; the defaults leave generous headroom.
pub const DEFAULT_CPU_REQUEST: &str = "50m";
/// Default memory request (idle agent: about 4 MiB, see [`DEFAULT_CPU_REQUEST`]).
pub const DEFAULT_MEMORY_REQUEST: &str = "64Mi";
/// Default memory limit, used only when no memory is given. There is no default CPU limit.
pub const DEFAULT_MEMORY_LIMIT: &str = "256Mi";

/// The `resources` of the container. A given `cpu`/`memory` becomes request **and** limit; a
/// missing `cpu` gets the request [`DEFAULT_CPU_REQUEST`] and no limit, a missing `memory` the
/// request [`DEFAULT_MEMORY_REQUEST`] and the limit [`DEFAULT_MEMORY_LIMIT`].
fn resources_block(cpu: Option<&str>, memory: Option<&str>) -> Value {
    let mut requests = serde_json::Map::new();
    let mut limits = serde_json::Map::new();
    match cpu {
        Some(cpu) => {
            requests.insert("cpu".to_owned(), json!(cpu));
            limits.insert("cpu".to_owned(), json!(cpu));
        }
        None => {
            requests.insert("cpu".to_owned(), json!(DEFAULT_CPU_REQUEST));
        }
    }
    match memory {
        Some(memory) => {
            requests.insert("memory".to_owned(), json!(memory));
            limits.insert("memory".to_owned(), json!(memory));
        }
        None => {
            requests.insert("memory".to_owned(), json!(DEFAULT_MEMORY_REQUEST));
            limits.insert("memory".to_owned(), json!(DEFAULT_MEMORY_LIMIT));
        }
    }
    json!({"requests": requests, "limits": limits})
}

/// The checkpoint store of an agent with `approval.tools`: a directory of the data volume.
pub const RUNS_DIR: &str = "/data/runs";

pub(crate) fn pod_spec(plan: &Plan) -> Value {
    let options = plan.settings;
    let mut env = vec![
        json!({"name": "SPIFFE_ENDPOINT_SOCKET", "value": "unix:///spiffe-workload-api/agent.sock"}),
        // The identity may be issued a while after the pod starts (ADR-0120).
        json!({"name": "SPIFFE_FETCH_TIMEOUT", "value": "2m"}),
        json!({"name": "AHORNBLATT_CREDENTIALS", "value": format!("/etc/ahornblatt/{CONFIG_KEY}")}),
        // Callers by SPIFFE ID (ADR-0109): the mTLS port, the map of the callers and the URL that
        // the agent card names.
        json!({"name": "AHORNBLATT_SPIFFE", "value": "1"}),
        json!({"name": "AHORNBLATT_SPIFFE_PORT", "value": options.mtls_port.to_string()}),
        json!({"name": "AHORNBLATT_SPIFFE_USERS", "value": format!("{CALLERS_DIR}/{CALLERS_KEY}")}),
        // The user tokens (F11.12): the hashes of the ConfigMap `ahornblatt-users`, watched by the service.
        json!({"name": "AHORNBLATT_USERS_FILE", "value": format!("{USERS_DIR}/{USERS_KEY}")}),
        json!({"name": "AHORNBLATT_SPIFFE_PUBLIC_URL",
            "value": format!("https://{}.{}.svc:{}", plan.agent, plan.namespace, options.mtls_port)}),
    ];
    if !plan.has_agent_map {
        // A generated service reads its port from the environment and keeps its files in /app.
        env.push(json!({"name": "SERVER_PORT", "value": options.port.to_string()}));
        if options.data_size.is_some() {
            env.push(json!({"name": "AHORNBLATT_CONVERSATIONS_DIR", "value": format!("{DATA_DIR}/conversations")}));
        }
    }
    if options.checkpoints && !plan.has_agent_map {
        // Paused runs of an agent with `approval.tools` (ADR-0149); `spec serve` has `--runs-dir`.
        env.push(json!({"name": "AHORNBLATT_RUNS_DIR", "value": RUNS_DIR}));
    }
    if let Some(otel) = &options.otel {
        // The OpenTelemetry SDK reads both from the environment (ADR-0049).
        env.push(json!({"name": OTEL_ENDPOINT, "value": otel.endpoint}));
        env.push(json!({"name": OTEL_SERVICE_NAME, "value": plan.agent}));
        if !plan.has_agent_map {
            // The service of an image has no flags (ADR-0123).
            env.push(json!({"name": OTEL_SWITCH, "value": "1"}));
            if otel.content {
                env.push(json!({"name": OTEL_CONTENT_SWITCH, "value": "1"}));
            }
        }
    }
    if let Some((url, id)) = &plan.identity {
        // Delegation (ADR-0111): people's tokens are exchanged, Txn-Tokens verified.
        env.push(json!({"name": IDENTITY_URL_VARIABLE, "value": url}));
        env.push(json!({"name": IDENTITY_SPIFFE_ID_VARIABLE, "value": id}));
    }
    if options.events && !plan.has_agent_map {
        // The service of an image has no flags.
        env.push(json!({"name": EVENTS_SWITCH, "value": "1"}));
    }
    env.extend(
        plan.env
            .iter()
            .map(|(name, value)| json!({"name": name, "value": value})),
    );
    let mut mounts = vec![
        json!({"name": "config", "mountPath": "/etc/ahornblatt", "readOnly": true}),
        json!({"name": "spiffe-workload-api", "mountPath": "/spiffe-workload-api", "readOnly": true}),
        json!({"name": "data", "mountPath": DATA_DIR}),
        // The whole directory, never one file by `subPath`: only a directory follows an update of
        // the ConfigMap, and the service reads the file again when it changes.
        json!({"name": "callers", "mountPath": CALLERS_DIR, "readOnly": true}),
        json!({"name": "users", "mountPath": USERS_DIR, "readOnly": true}),
    ];
    mounts.extend(plan.mounts.iter().cloned());
    if let Some(worker) = plan.worker {
        mounts.extend(worker.mounts.iter().cloned());
        mounts.push(json!({"name": "work", "mountPath": WORK_DIR}));
    }
    // The folders the agent writes: directories of the data volume at their place in the tree.
    mounts.extend(plan.writable.iter().map(
        |dir| json!({"name": "data", "mountPath": dir.mount_path(), "subPath": dir.sub_path()}),
    ));
    let probe = |period: u64, failures: u64| {
        json!({"httpGet": {"path": "/health", "port": "http"},
            "periodSeconds": period, "failureThreshold": failures, "timeoutSeconds": 3})
    };
    let mut container = json!({
        "name": "ahornblatt",
        "image": options.image,
        "ports": [{"name": "http", "containerPort": options.port},
            {"name": "mtls", "containerPort": options.mtls_port}],
        "securityContext": {"allowPrivilegeEscalation": false, "capabilities": {"drop": ["ALL"]}},
        "env": env,
        "volumeMounts": mounts,
        "workingDir": DATA_DIR,
        // Up to five minutes to start (the identity, the first connections), then the probes.
        "startupProbe": probe(5, 60),
        "readinessProbe": probe(5, 3),
        "livenessProbe": probe(10, 6),
    });
    if let Some(command) = &plan.command {
        container["command"] = json!(command);
    }
    container["resources"] = resources_block(options.cpu.as_deref(), options.memory.as_deref());
    // The directories exist before the agent starts, made by the agent's own user: kubelet would
    // make a missing `subPath` directory itself, owned by root and closed to the group, so that the
    // agent could not write into it. The image needs `mkdir` (the ahornblatt image has it).
    let init = (!plan.writable.is_empty()).then(|| {
        let mut command = vec!["mkdir".to_owned(), "-p".to_owned()];
        command.extend(
            plan.writable
                .iter()
                .map(|dir| format!("{DATA_DIR}/{}", dir.sub_path())),
        );
        let mut init = json!({
            "name": "data-dirs",
            "image": options.image,
            "command": command,
            "securityContext": container["securityContext"],
            "volumeMounts": [{"name": "data", "mountPath": DATA_DIR}],
        });
        init["resources"] = container["resources"].clone();
        init
    });
    let data = match &options.data_size {
        Some(_) => {
            json!({"name": "data", "persistentVolumeClaim": {"claimName": data_claim(plan.agent)}})
        }
        None => json!({"name": "data", "emptyDir": {}}),
    };
    let mut volumes = vec![
        json!({"name": "config", "configMap": {"name": CONFIG_MAP}}),
        json!({"name": "spiffe-workload-api", "csi": {"driver": "csi.spiffe.io", "readOnly": true}}),
        json!({"name": "callers", "configMap": {"name": CALLERS_MAP}}),
        json!({"name": "users", "configMap": {"name": USERS_MAP}}),
        data,
    ];
    if plan.has_agent_map && plan.worker.is_none() {
        volumes.push(json!({"name": "agent", "configMap": {"name": AGENT_MAP}}));
    }
    if plan.worker.is_some() {
        volumes.push(json!({"name": WORKER_VOLUME, "configMap": {"name": WORKER_MAP}}));
        // The task directories: gone with the pod, and the pod is evicted before it fills the node.
        volumes.push(json!({"name": "work", "emptyDir": {"sizeLimit": WORK_SIZE_LIMIT}}));
    }
    let mut pod = json!({
        "serviceAccountName": plan.agent,
        "automountServiceAccountToken": false,
        // The service keeps accepting for a few seconds after SIGTERM, then finishes the requests in
        // flight (ADR-0133); an agent run takes minutes, the default of 30 s would cut it.
        "terminationGracePeriodSeconds": TERMINATION_GRACE_SECONDS,
        // The user is numeric: runAsNonRoot cannot check the name `nonroot` (ADR-0120).
        "securityContext": {"runAsNonRoot": true, "runAsUser": 65532, "runAsGroup": 65532,
            "fsGroup": 65532, "seccompProfile": {"type": "RuntimeDefault"}},
        "containers": [container],
        "volumes": volumes,
    });
    if let Some(init) = init {
        pod["initContainers"] = json!([init]);
    }
    if let Some(class) = plan.worker.and_then(|worker| worker.runtime_class.as_ref()) {
        pod["runtimeClassName"] = json!(class);
    }
    pod
}

pub(crate) fn deployment_object(plan: &Plan, config: &str, agent_map: Option<&Value>) -> Value {
    let pod = pod_spec(plan);
    // Everything the pod reads without the Deployment changing: a new hash restarts it. Not the
    // callers (`ahornblatt-callers`): the service reads that file again by itself.
    let hash = hash_of(&json!({"pod": pod, "config": config, "agent": agent_map}));
    json!({"apiVersion": "apps/v1", "kind": "Deployment",
    "metadata": {"name": plan.agent, "namespace": plan.namespace,
        "labels": object_labels(plan.agent)},
    "spec": {
        "replicas": plan.settings.replicas,
        // A volume that only one pod can use: the old pod goes first (ADR-0133 addendum).
        "strategy": strategy_of(plan.settings.data_size.is_some()),
        "selector": {"matchLabels": pod_labels(plan.agent)},
        "template": {
            "metadata": {"labels": pod_labels(plan.agent),
                "annotations": {"ahornblatt.io/config-hash": hash}},
            "spec": pod,
        }}})
}

/// Time a stopping pod has to finish its requests before kubelet kills it.
const TERMINATION_GRACE_SECONDS: u64 = 120;

/// `Recreate` when a data volume (a ReadWriteOnce claim) is mounted: two pods could not share it
/// on several nodes. Otherwise `RollingUpdate` that starts the new pod first and removes the old
/// one only when the new one is Ready (`maxSurge` 1, `maxUnavailable` 0), so A2A callers always
/// meet a serving pod (ADR-0133 addendum).
pub(crate) fn strategy_of(has_data_volume: bool) -> Value {
    if has_data_volume {
        json!({"type": "Recreate"})
    } else {
        json!({"type": "RollingUpdate", "rollingUpdate": {"maxSurge": 1, "maxUnavailable": 0}})
    }
}

/// Why a rollout of these objects has a gap, if it has one: the Deployment uses `Recreate`
/// because of the data volume. `agent deploy` and the studio's Deploy print it.
pub fn strategy_note(objects: &[Value]) -> Option<&'static str> {
    let deployment = objects
        .iter()
        .find(|object| object["kind"] == "Deployment")?;
    (deployment["spec"]["strategy"]["type"] == "Recreate").then_some(
        "recreate: the data volume is ReadWriteOnce, so the old pod stops before the new one starts (a short gap)",
    )
}

pub(crate) fn service_object(agent: &str, namespace: &str, port: u16, mtls_port: u16) -> Value {
    json!({"apiVersion": "v1", "kind": "Service",
        "metadata": {"name": agent, "namespace": namespace, "labels": object_labels(agent)},
        "spec": {"type": "ClusterIP", "selector": pod_labels(agent),
            "ports": [{"name": "http", "port": port, "targetPort": "http"},
                {"name": "mtls", "port": mtls_port, "targetPort": "mtls"}]}})
}

pub(crate) fn ingress_object(
    agent: &str,
    namespace: &str,
    options: &DeploySettings,
    host: &str,
) -> Value {
    let mut ingress = json!({"apiVersion": "networking.k8s.io/v1", "kind": "Ingress",
        "metadata": {"name": agent, "namespace": namespace, "labels": object_labels(agent)},
        "spec": {"rules": [{"host": host, "http": {"paths": [{
            "path": "/", "pathType": "Prefix",
            "backend": {"service": {"name": agent, "port": {"number": options.port}}}}]}}]}});
    // Without an issuer and a class the cluster's defaults apply.
    if let Some(issuer) = &options.tls_issuer {
        ingress["metadata"]["annotations"] = json!({"cert-manager.io/cluster-issuer": issuer});
        ingress["spec"]["tls"] = json!([{"hosts": [host], "secretName": format!("{agent}-tls")}]);
    }
    if let Some(class) = &options.ingress_class {
        ingress["spec"]["ingressClassName"] = json!(class);
    }
    ingress
}

pub(crate) fn claim_object(agent: &str, namespace: &str, size: &str) -> Value {
    json!({"apiVersion": "v1", "kind": "PersistentVolumeClaim",
        "metadata": {"name": data_claim(agent), "namespace": namespace,
            "labels": object_labels(agent)},
        "spec": {"accessModes": ["ReadWriteOnce"], "resources": {"requests": {"storage": size}}}})
}
