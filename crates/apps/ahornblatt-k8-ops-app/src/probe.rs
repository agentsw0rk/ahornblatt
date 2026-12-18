//! `delegation-probe install | remove | status` (ADR-0144): the probe of `ahornblatt delegation-probe
//! serve` of the CLI image in its own namespace, with its SPIFFE identity, an mTLS port and the
//! identity service's URL. It needs no OpenBao; the page is not on any network path (it listens on
//! the pod's loopback; `status` prints the `kubectl port-forward` command).

use std::time::Duration;

use ahornblatt_k8s::{Cluster, hash_of, kinds};
use serde_json::{Value, json};

use crate::agent::{self, AGENT_LABEL, MANAGED_BY, MANAGER};
use crate::cli::DelegationProbeCommand;
use crate::deploy;
use crate::identity::{self, COMPONENT_LABEL};
use crate::io::Io;
use crate::oidc::SPIFFE_ID_TEMPLATE;
use crate::report;
use crate::services::Services;
use crate::spire;

/// Name of the service account, Deployment, Service and ClusterSPIFFEID.
pub const NAME: &str = "delegation-probe";
/// Default namespace.
pub const DEFAULT_NAMESPACE: &str = "delegation-probe";
/// `ahornblatt.io/component` of the namespace.
pub const COMPONENT: &str = "delegation-probe";
/// The NetworkPolicy of the mTLS port.
pub const INGRESS_POLICY: &str = "ahornblatt-probe-ingress";
const MTLS_PORT: u16 = 8443;
const HEALTH_PORT: u16 = 8080;
const PAGE_PORT: u16 = 8081;
const NAMESPACE_NAME_LABEL: &str = "kubernetes.io/metadata.name";

/// `spiffe://<trust domain>/ns/<namespace>/sa/delegation-probe`.
pub fn spiffe_id(trust_domain: &str, namespace: &str) -> String {
    spire::spiffe_id(trust_domain, namespace, NAME)
}

fn pod_labels() -> Value {
    json!({"app.kubernetes.io/name": "ahornblatt", AGENT_LABEL: NAME})
}

fn object_labels() -> Value {
    json!({"app.kubernetes.io/name": "ahornblatt", AGENT_LABEL: NAME, COMPONENT_LABEL: COMPONENT,
        MANAGED_BY: MANAGER})
}

pub fn namespace_object(namespace: &str) -> Value {
    json!({"apiVersion": "v1", "kind": "Namespace", "metadata": {"name": namespace, "labels": {
        COMPONENT_LABEL: COMPONENT,
        MANAGED_BY: MANAGER,
        "pod-security.kubernetes.io/enforce": "restricted",
    }}})
}

pub fn cluster_spiffe_id_object(namespace: &str) -> Value {
    json!({"apiVersion": "spire.spiffe.io/v1alpha1", "kind": "ClusterSPIFFEID",
        "metadata": {"name": NAME, "labels": {MANAGED_BY: MANAGER}},
        "spec": {"spiffeIDTemplate": SPIFFE_ID_TEMPLATE,
            "podSelector": {"matchLabels": {AGENT_LABEL: NAME}},
            "namespaceSelector": {"matchLabels": {NAMESPACE_NAME_LABEL: namespace}}}})
}

/// One replica, restricted-PSS clean: the CSI volume of the SPIRE agent, `AHORNBLATT_IDENTITY_URL`
/// and the identity service's SPIFFE ID.
pub fn deployment_object(
    namespace: &str,
    image: &str,
    identity_url: &str,
    identity_id: &str,
) -> Value {
    let env = json!([
        {"name": "SPIFFE_ENDPOINT_SOCKET", "value": "unix:///spiffe-workload-api/agent.sock"},
        // The identity may be issued a while after the pod starts (ADR-0120).
        {"name": "SPIFFE_FETCH_TIMEOUT", "value": "2m"},
        {"name": "AHORNBLATT_IDENTITY_URL", "value": identity_url},
        {"name": "AHORNBLATT_IDENTITY_SPIFFE_ID", "value": identity_id},
    ]);
    let probe = |period: u64, failures: u64| {
        json!({"httpGet": {"path": "/health", "port": "http"},
            "periodSeconds": period, "failureThreshold": failures, "timeoutSeconds": 3})
    };
    let pod = json!({
        "serviceAccountName": NAME,
        "automountServiceAccountToken": false,
        "securityContext": {"runAsNonRoot": true, "runAsUser": 65532, "runAsGroup": 65532,
            "seccompProfile": {"type": "RuntimeDefault"}},
        "containers": [{
            "name": NAME,
            "image": image,
            "command": ["ahornblatt", "delegation-probe", "serve",
                "--mtls-port", MTLS_PORT.to_string(),
                "--health-port", HEALTH_PORT.to_string(),
                "--page-port", PAGE_PORT.to_string()],
            "ports": [{"name": "http", "containerPort": HEALTH_PORT},
                {"name": "mtls", "containerPort": MTLS_PORT}],
            "securityContext": {"allowPrivilegeEscalation": false,
                "capabilities": {"drop": ["ALL"]}},
            "env": env,
            "volumeMounts": [
                {"name": "spiffe-workload-api", "mountPath": "/spiffe-workload-api", "readOnly": true}],
            "startupProbe": probe(5, 60),
            "readinessProbe": probe(5, 3),
            "livenessProbe": probe(10, 6),
        }],
        "volumes": [
            {"name": "spiffe-workload-api", "csi": {"driver": "csi.spiffe.io", "readOnly": true}}],
    });
    let hash = hash_of(&pod);
    json!({"apiVersion": "apps/v1", "kind": "Deployment",
        "metadata": {"name": NAME, "namespace": namespace, "labels": object_labels()},
        "spec": {"replicas": 1, "strategy": {"type": "Recreate"},
            "selector": {"matchLabels": pod_labels()},
            "template": {"metadata": {"labels": pod_labels(),
                    "annotations": {"ahornblatt.io/config-hash": hash}},
                "spec": pod}}})
}

/// `https` 443 to the mTLS port (what a `fetch` grant names), `http` for `/health` only.
pub fn service_object(namespace: &str) -> Value {
    json!({"apiVersion": "v1", "kind": "Service",
        "metadata": {"name": NAME, "namespace": namespace, "labels": object_labels()},
        "spec": {"type": "ClusterIP", "selector": pod_labels(),
            "ports": [{"name": "https", "port": 443, "targetPort": "mtls"},
                {"name": "http", "port": HEALTH_PORT, "targetPort": "http"}]}})
}

/// `/health` (no data) from anywhere; the mTLS port from the namespaces of agents
/// (`ahornblatt.io/agent`) and of the studio (`ahornblatt.io/component=studio`), nothing else.
pub fn ingress_policy_object(namespace: &str) -> Value {
    json!({"apiVersion": "networking.k8s.io/v1", "kind": "NetworkPolicy",
        "metadata": {"name": INGRESS_POLICY, "namespace": namespace,
            "labels": {MANAGED_BY: MANAGER, AGENT_LABEL: NAME}},
        "spec": {"podSelector": {"matchLabels": {AGENT_LABEL: NAME}},
            "policyTypes": ["Ingress"],
            "ingress": [
                {"ports": [{"protocol": "TCP", "port": HEALTH_PORT}]},
                {"from": [
                    {"namespaceSelector": {"matchExpressions": [
                        {"key": AGENT_LABEL, "operator": "Exists"}]}},
                    {"namespaceSelector": {"matchLabels": {COMPONENT_LABEL: "studio"}}}],
                 "ports": [{"protocol": "TCP", "port": MTLS_PORT}]}]}})
}

/// Name of the policy in the identity service's namespace that admits the probe's namespace.
pub fn identity_policy_name(namespace: &str) -> String {
    format!("identity-from-{namespace}")
}

/// `ahornblatt-identity-ingress` admits the identity service's mTLS port only from namespaces
/// with `ahornblatt.io/agent`; the probe's namespace must not carry it (it would look like an
/// agent), so the policy of its own, in the identity namespace, names the probe's namespace.
pub fn identity_ingress_policy_object(namespace: &str, identity_mtls_port: u16) -> Value {
    json!({"apiVersion": "networking.k8s.io/v1", "kind": "NetworkPolicy",
        "metadata": {"name": identity_policy_name(namespace), "namespace": identity::NAMESPACE,
            "labels": {MANAGED_BY: MANAGER}},
        "spec": {"podSelector": {"matchLabels": {AGENT_LABEL: identity::NAME}},
            "policyTypes": ["Ingress"],
            "ingress": [{"from": [{"namespaceSelector": {
                    "matchLabels": {NAMESPACE_NAME_LABEL: namespace}}}],
                "ports": [{"protocol": "TCP", "port": identity_mtls_port}]}]}})
}

/// The port of `https://host:port`.
fn url_port(url: &str) -> Option<u16> {
    url.rsplit(':').next()?.trim_end_matches('/').parse().ok()
}

pub fn port_forward(namespace: &str) -> String {
    format!("kubectl port-forward -n {namespace} deploy/{NAME} {PAGE_PORT}")
}

pub async fn run(
    services: &Services,
    io: &mut Io<'_>,
    command: DelegationProbeCommand,
) -> Result<i32, String> {
    match command {
        DelegationProbeCommand::Install {
            image,
            namespace,
            pull_secret,
            timeout,
        } => install(services, io, &image, &namespace, pull_secret, timeout).await,
        DelegationProbeCommand::Remove { namespace } => {
            remove(services, io, &namespace).await.map(|()| 0)
        }
        DelegationProbeCommand::Status { namespace, json } => {
            status(services, io, &namespace, json).await.map(|()| 0)
        }
    }
}

/// The namespace if it is the probe's (`None`: it does not exist); a foreign one is an error.
async fn own_namespace(cluster: &Cluster, namespace: &str) -> Result<Option<Value>, String> {
    let existing = cluster
        .get(&kinds::NAMESPACE, None, namespace)
        .await
        .map_err(|error| error.to_string())?;
    if let Some(existing) = &existing
        && existing["metadata"]["labels"][COMPONENT_LABEL].as_str() != Some(COMPONENT)
    {
        return Err(format!(
            "namespace {namespace} exists and was not made by `delegation-probe install` (label {COMPONENT_LABEL}={COMPONENT}); use another --namespace or remove it first"
        ));
    }
    Ok(existing)
}

async fn install(
    services: &Services,
    io: &mut Io<'_>,
    image: &str,
    namespace: &str,
    pull_secret: Option<String>,
    timeout: u64,
) -> Result<i32, String> {
    let cluster = &services.cluster;
    if image.trim().is_empty() {
        return Err("--image must not be empty".to_owned());
    }
    own_namespace(cluster, namespace).await?;
    let (identity_url, identity_id) = identity::for_agents(services).await?;
    let trust_domain = spire::trust_domain(cluster, &services.settings).await?;
    let subject = spiffe_id(&trust_domain, namespace);
    io.line(&format!(
        "delegation probe: trust domain {trust_domain}; identity {subject}; identity service {identity_url}; image {image}"
    ));

    let outcome = cluster
        .ensure(&kinds::NAMESPACE, None, &namespace_object(namespace))
        .await
        .map_err(|error| format!("namespace {namespace}: {error}"))?;
    io.line(&format!(
        "namespace {namespace} (restricted Pod Security Standard): {}",
        report::k8s(outcome)
    ));
    let pull_name = match &pull_secret {
        Some(reference) => Some(agent::copy_pull_secret(cluster, io, reference, namespace).await?),
        None => None,
    };
    let account = agent::service_account_object(NAME, namespace, pull_name.as_deref());
    let outcome = cluster
        .ensure(&kinds::SERVICE_ACCOUNT, Some(namespace), &account)
        .await
        .map_err(|error| format!("service account {NAME}: {error}"))?;
    io.line(&format!(
        "service account {namespace}/{NAME}: {}",
        report::k8s(outcome)
    ));
    let outcome = cluster
        .ensure(
            &kinds::CLUSTER_SPIFFE_ID,
            None,
            &cluster_spiffe_id_object(namespace),
        )
        .await
        .map_err(|error| format!("ClusterSPIFFEID {NAME}: {error}"))?;
    io.line(&format!("ClusterSPIFFEID {NAME}: {}", report::k8s(outcome)));
    let outcome = cluster
        .ensure(
            &kinds::DEPLOYMENT,
            Some(namespace),
            &deployment_object(namespace, image, &identity_url, &identity_id),
        )
        .await
        .map_err(|error| format!("Deployment {NAME}: {error}"))?;
    io.line(&format!(
        "Deployment {namespace}/{NAME}: {}",
        report::k8s(outcome)
    ));
    let outcome = cluster
        .ensure(&kinds::SERVICE, Some(namespace), &service_object(namespace))
        .await
        .map_err(|error| format!("Service {NAME}: {error}"))?;
    io.line(&format!(
        "Service {namespace}/{NAME} (https 443, http {HEALTH_PORT} for /health): {}",
        report::k8s(outcome)
    ));
    identity::ensure_policy_object(
        cluster,
        io,
        namespace,
        &ingress_policy_object(namespace),
        "mTLS port from the agents' and the studio's namespaces",
    )
    .await?;

    identity::ensure_policy_object(
        cluster,
        io,
        identity::NAMESPACE,
        &identity_ingress_policy_object(
            namespace,
            url_port(&identity_url).unwrap_or(identity::DEFAULT_MTLS_PORT),
        ),
        &format!("the identity service's mTLS port from namespace {namespace}"),
    )
    .await?;

    io.line(&format!(
        "waiting for the rollout and /health (at most {timeout} s)"
    ));
    match deploy::wait_ready(
        cluster,
        namespace,
        NAME,
        HEALTH_PORT,
        Duration::from_secs(timeout),
    )
    .await?
    {
        deploy::Waited::Ready => {
            io.line("delegation probe: ready, /health answers ok");
            io.line(&format!(
                "for a package tool's grant: allowed_hosts [\"{NAME}.{namespace}.svc\"], auth spiffe id {subject}"
            ));
            io.line(&format!(
                "the page: {} , then http://localhost:{PAGE_PORT}",
                port_forward(namespace)
            ));
            Ok(0)
        }
        deploy::Waited::Failed(reason) => {
            deploy::report_failure_with(
                cluster,
                io,
                namespace,
                NAME,
                &reason,
                &format!(
                    "next: `ahornblatt-k8-ops delegation-probe status`, `kubectl -n {namespace} logs deploy/{NAME}`"
                ),
            )
            .await;
            Ok(1)
        }
    }
}

/// Deletes the namespace (only one with the probe's labels) and the ClusterSPIFFEID.
async fn remove(services: &Services, io: &mut Io<'_>, namespace: &str) -> Result<(), String> {
    let cluster = &services.cluster;
    if own_namespace(cluster, namespace).await?.is_some() {
        cluster
            .delete(&kinds::NAMESPACE, None, namespace)
            .await
            .map_err(|error| format!("namespace {namespace}: {error}"))?;
        io.line(&format!("namespace {namespace}: deleted"));
    } else {
        io.line(&format!("namespace {namespace}: not there"));
    }
    let policy = identity_policy_name(namespace);
    if cluster
        .get(&kinds::NETWORK_POLICY, Some(identity::NAMESPACE), &policy)
        .await
        .map_err(|error| error.to_string())?
        .is_some_and(|policy| policy["metadata"]["labels"][MANAGED_BY].as_str() == Some(MANAGER))
    {
        cluster
            .delete(&kinds::NETWORK_POLICY, Some(identity::NAMESPACE), &policy)
            .await
            .map_err(|error| format!("NetworkPolicy {policy}: {error}"))?;
        io.line(&format!(
            "NetworkPolicy {}/{policy}: deleted",
            identity::NAMESPACE
        ));
    }
    if cluster
        .get(&kinds::CLUSTER_SPIFFE_ID, None, NAME)
        .await
        .map_err(|error| error.to_string())?
        .is_some()
    {
        cluster
            .delete(&kinds::CLUSTER_SPIFFE_ID, None, NAME)
            .await
            .map_err(|error| format!("ClusterSPIFFEID {NAME}: {error}"))?;
        io.line(&format!("ClusterSPIFFEID {NAME}: deleted"));
    }
    Ok(())
}

async fn status(
    services: &Services,
    io: &mut Io<'_>,
    namespace: &str,
    json: bool,
) -> Result<(), String> {
    let cluster = &services.cluster;
    let deployment = cluster
        .get(&kinds::DEPLOYMENT, Some(namespace), NAME)
        .await
        .map_err(|error| format!("Deployment {NAME}: {error}"))?;
    let Some(deployment) = deployment else {
        if json {
            io.line(&json!({"installed": false}).to_string());
        } else {
            io.line(
                "delegation probe: not installed (`ahornblatt-k8-ops delegation-probe install --image <cli image>`)",
            );
        }
        return Ok(());
    };
    let (_, image, _) = deploy::readiness(&deployment);
    let pod = deploy::current_pod(cluster, namespace, NAME)
        .await?
        .map(|pod| deploy::pod_info(&pod));
    let ready = deploy::rolled_out(&deployment) && pod.as_ref().is_some_and(|pod| pod.ready);
    let id = spire::trust_domain(cluster, &services.settings)
        .await
        .ok()
        .map(|domain| spiffe_id(&domain, namespace));
    let forward = port_forward(namespace);
    let policy = identity_policy_name(namespace);
    let admitted = cluster
        .get(&kinds::NETWORK_POLICY, Some(identity::NAMESPACE), &policy)
        .await
        .map_err(|error| format!("NetworkPolicy {policy}: {error}"))?
        .is_some();
    if json {
        io.line(
            &json!({"installed": true, "ready": ready, "namespace": namespace, "image": image,
                "pod": pod.as_ref().map(|pod| json!({"name": pod.name, "phase": pod.phase,
                    "ready": pod.ready, "restarts": pod.restarts, "waiting_reason": pod.waiting})),
                "spiffe_id": id, "host": format!("{NAME}.{namespace}.svc"),
                "port_forward": forward, "identity_policy": admitted})
            .to_string(),
        );
        return Ok(());
    }
    io.line(&format!(
        "delegation probe (namespace {namespace}): installed, {}",
        if ready { "ready" } else { "not ready" }
    ));
    if let Some(pod) = &pod {
        io.line(&format!(
            "pod {}: {}, {}ready, {} restart(s){}",
            pod.name,
            pod.phase,
            if pod.ready { "" } else { "not " },
            pod.restarts,
            pod.waiting
                .as_ref()
                .map(|reason| format!(", waiting: {reason}"))
                .unwrap_or_default()
        ));
    }
    io.line(&format!("image {image}"));
    if let Some(id) = &id {
        io.line(&format!("SPIFFE ID {id}"));
    }
    io.line(&format!("host {NAME}.{namespace}.svc (https, /whoami)"));
    io.line(&format!(
        "NetworkPolicy {}/{policy} (the identity service admits this namespace): {}",
        identity::NAMESPACE,
        if admitted {
            "present"
        } else {
            "missing (run `delegation-probe install` again)"
        }
    ));
    io.line(&format!(
        "the page: {forward} , then http://localhost:{PAGE_PORT}"
    ));
    Ok(())
}
