//! The objects of an agent deploy, each built from plain values: no reads, no writes.

use grauwolf_k8s::hash_of;
use serde_json::{Value, json};

use crate::agent_files::{AGENT_MAP, DATA_DIR, Writable};
use crate::callers::{CALLERS_DIR, CALLERS_KEY, CALLERS_MAP};
use crate::names::*;
use crate::render::DeploySettings;

/// The agent's service account; `pull_secret` names an image pull Secret of the namespace.
pub fn service_account_object(agent: &str, namespace: &str, pull_secret: Option<&str>) -> Value {
    let mut account = json!({"apiVersion": "v1", "kind": "ServiceAccount",
        "metadata": {"name": agent, "namespace": namespace, "labels": {MANAGED_BY: MANAGER}}});
    if let Some(secret) = pull_secret {
        account["imagePullSecrets"] = json!([{ "name": secret }]);
    }
    account
}

/// The ConfigMap `grauwolf-config` with the agent's `grauwolf.toml`.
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
    pub has_agent_map: bool,
    /// `(GRAUWOLF_IDENTITY_URL, GRAUWOLF_IDENTITY_SPIFFE_ID)` with `--identity`.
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

pub(crate) fn pod_spec(plan: &Plan) -> Value {
    let options = plan.settings;
    let mut env = vec![
        json!({"name": "SPIFFE_ENDPOINT_SOCKET", "value": "unix:///spiffe-workload-api/agent.sock"}),
        // The identity may be issued a while after the pod starts (ADR-0120).
        json!({"name": "SPIFFE_FETCH_TIMEOUT", "value": "2m"}),
        json!({"name": "GRAUWOLF_CREDENTIALS", "value": format!("/etc/grauwolf/{CONFIG_KEY}")}),
        // Callers by SPIFFE ID (ADR-0109): the mTLS port, the map of the callers and the URL that
        // the agent card names.
        json!({"name": "GRAUWOLF_SPIFFE", "value": "1"}),
        json!({"name": "GRAUWOLF_SPIFFE_PORT", "value": options.mtls_port.to_string()}),
        json!({"name": "GRAUWOLF_SPIFFE_USERS", "value": format!("{CALLERS_DIR}/{CALLERS_KEY}")}),
        json!({"name": "GRAUWOLF_SPIFFE_PUBLIC_URL",
            "value": format!("https://{}.{}.svc:{}", plan.agent, plan.namespace, options.mtls_port)}),
    ];
    if !plan.has_agent_map {
        // A generated service reads its port from the environment and keeps its files in /app.
        env.push(json!({"name": "SERVER_PORT", "value": options.port.to_string()}));
        if options.data_size.is_some() {
            env.push(json!({"name": "GRAUWOLF_CONVERSATIONS_DIR", "value": format!("{DATA_DIR}/conversations")}));
        }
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
        json!({"name": "config", "mountPath": "/etc/grauwolf", "readOnly": true}),
        json!({"name": "spiffe-workload-api", "mountPath": "/spiffe-workload-api", "readOnly": true}),
        json!({"name": "data", "mountPath": DATA_DIR}),
        // The whole directory, never one file by `subPath`: only a directory follows an update of
        // the ConfigMap, and the service reads the file again when it changes.
        json!({"name": "callers", "mountPath": CALLERS_DIR, "readOnly": true}),
    ];
    mounts.extend(plan.mounts.iter().cloned());
    // The folders the agent writes: directories of the data volume at their place in the tree.
    mounts.extend(plan.writable.iter().map(
        |dir| json!({"name": "data", "mountPath": dir.mount_path(), "subPath": dir.sub_path()}),
    ));
    let probe = |period: u64, failures: u64| {
        json!({"httpGet": {"path": "/health", "port": "http"},
            "periodSeconds": period, "failureThreshold": failures, "timeoutSeconds": 3})
    };
    let mut container = json!({
        "name": "grauwolf",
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
    // agent could not write into it. The image needs `mkdir` (the grauwolf image has it).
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
        data,
    ];
    if plan.has_agent_map {
        volumes.push(json!({"name": "agent", "configMap": {"name": AGENT_MAP}}));
    }
    let mut pod = json!({
        "serviceAccountName": plan.agent,
        "automountServiceAccountToken": false,
        // The user is numeric: runAsNonRoot cannot check the name `nonroot` (ADR-0120).
        "securityContext": {"runAsNonRoot": true, "runAsUser": 65532, "runAsGroup": 65532,
            "fsGroup": 65532, "seccompProfile": {"type": "RuntimeDefault"}},
        "containers": [container],
        "volumes": volumes,
    });
    if let Some(init) = init {
        pod["initContainers"] = json!([init]);
    }
    pod
}

pub(crate) fn deployment_object(plan: &Plan, config: &str, agent_map: Option<&Value>) -> Value {
    let pod = pod_spec(plan);
    // Everything the pod reads without the Deployment changing: a new hash restarts it. Not the
    // callers (`grauwolf-callers`): the service reads that file again by itself.
    let hash = hash_of(&json!({"pod": pod, "config": config, "agent": agent_map}));
    json!({"apiVersion": "apps/v1", "kind": "Deployment",
    "metadata": {"name": plan.agent, "namespace": plan.namespace,
        "labels": object_labels(plan.agent)},
    "spec": {
        "replicas": plan.settings.replicas,
        // One replica and a volume that only one pod can use: the old pod goes first.
        "strategy": strategy_of(plan.settings.replicas),
        "selector": {"matchLabels": pod_labels(plan.agent)},
        "template": {
            "metadata": {"labels": pod_labels(plan.agent),
                "annotations": {"grauwolf.io/config-hash": hash}},
            "spec": pod,
        }}})
}

/// `Recreate` for one pod (its volume can be used by one pod only), `RollingUpdate` for more.
pub(crate) fn strategy_of(replicas: u32) -> Value {
    if replicas > 1 {
        json!({"type": "RollingUpdate"})
    } else {
        json!({"type": "Recreate"})
    }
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
