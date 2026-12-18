//! What the setup reads from deployed workloads: whether a Deployment is rolled out, the tracing
//! and events switches of an agent's pod, and the identity service's state.

use ahornblatt_agent_deploy::names::{
    EVENTS_SWITCH, IDENTITY_URL_VARIABLE, OTEL_CONTENT_SWITCH, OTEL_ENDPOINT, OTEL_SWITCH,
};
use ahornblatt_agent_deploy::rollout::rolled_out;
use ahornblatt_k8s::{Cluster, kinds};
use serde_json::Value;

/// The namespace of the identity service (ADR-0111).
pub const IDENTITY_NAMESPACE: &str = "identity";
/// The name of its service account, Deployment, Service, ClusterSPIFFEID and OpenBao role and
/// policy.
pub const IDENTITY_NAME: &str = "ahornblatt-identity";

/// What a deployed agent exports: the endpoint and whether contents are recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tracing {
    pub endpoint: String,
    pub content: bool,
}

/// The tracing settings in the pod template of `deployment`; `None` when it is off.
pub fn tracing_of(deployment: &Value) -> Option<Tracing> {
    let container = &deployment["spec"]["template"]["spec"]["containers"][0];
    let has_flag = |flag: &str| {
        container["command"]
            .as_array()
            .is_some_and(|command| command.iter().any(|part| part == flag))
    };
    // `spec serve` takes flags, the service of an image takes the switches (ADR-0123).
    let switched = |name: &str| {
        container["env"].as_array().is_some_and(|env| {
            env.iter()
                .any(|entry| entry["name"] == name && entry["value"] == "1")
        })
    };
    if !has_flag("--otel") && !switched(OTEL_SWITCH) {
        return None;
    }
    let endpoint = container["env"]
        .as_array()?
        .iter()
        .find(|entry| entry["name"] == OTEL_ENDPOINT)?["value"]
        .as_str()?
        .to_owned();
    Some(Tracing {
        endpoint,
        content: has_flag("--otel-content") || switched(OTEL_CONTENT_SWITCH),
    })
}

/// Whether the pod template of `deployment` has the events switched on: `--events` of
/// `spec serve`, or `AHORNBLATT_EVENTS=1` of a generated service.
pub fn events_of(deployment: &Value) -> bool {
    let container = &deployment["spec"]["template"]["spec"]["containers"][0];
    container["command"]
        .as_array()
        .is_some_and(|command| command.iter().any(|part| part == "--events"))
        || container["env"].as_array().is_some_and(|env| {
            env.iter()
                .any(|entry| entry["name"] == EVENTS_SWITCH && entry["value"] == "1")
        })
}

/// `(service, namespace)` of an endpoint `http://<service>.<namespace>.svc[.…][:port][/…]`.
pub fn collector_service(endpoint: &str) -> Option<(String, String)> {
    let rest = endpoint
        .strip_prefix("http://")
        .or_else(|| endpoint.strip_prefix("https://"))?;
    let authority = rest.split('/').next()?;
    let host = authority.split(':').next()?;
    let mut parts = host.split('.');
    let (service, namespace, svc) = (parts.next()?, parts.next()?, parts.next()?);
    (svc == "svc" && !service.is_empty() && !namespace.is_empty())
        .then(|| (service.to_owned(), namespace.to_owned()))
}

/// The Deployment is rolled out and ready (for `doctor`): `(ready, image, why not)`.
pub fn readiness(deployment: &Value) -> (bool, String, String) {
    let image = deployment["spec"]["template"]["spec"]["containers"][0]["image"]
        .as_str()
        .unwrap_or("")
        .to_owned();
    let status = &deployment["status"];
    let ready = rolled_out(deployment);
    let why = format!(
        "{} of {} replica(s) ready",
        status["readyReplicas"].as_u64().unwrap_or(0),
        deployment["spec"]["replicas"].as_u64().unwrap_or(1)
    );
    (ready, image, why)
}

/// The value of the environment variable `name` of the Deployment's first container.
pub fn env_value(deployment: &Value, name: &str) -> Option<String> {
    deployment["spec"]["template"]["spec"]["containers"][0]["env"]
        .as_array()?
        .iter()
        .find(|entry| entry["name"] == name)?["value"]
        .as_str()
        .map(str::to_owned)
}

/// Whether the identity service is installed and ready: `None` if there is no Deployment, else
/// `(ready, image, why not)`.
pub async fn identity_readiness(
    cluster: &Cluster,
) -> Result<Option<(bool, String, String)>, String> {
    Ok(cluster
        .get(&kinds::DEPLOYMENT, Some(IDENTITY_NAMESPACE), IDENTITY_NAME)
        .await
        .map_err(|error| format!("Deployment {IDENTITY_NAMESPACE}/{IDENTITY_NAME}: {error}"))?
        .map(|deployment| readiness(&deployment)))
}

/// What an agent needs to use the identity service (`agent deploy --identity`, a harness's
/// `identity`): `(AHORNBLATT_IDENTITY_URL, AHORNBLATT_IDENTITY_SPIFFE_ID)` of the installed
/// service, or what to do first.
pub async fn identity_endpoint(
    cluster: &Cluster,
    settings: &crate::Settings,
) -> Result<(String, String), String> {
    let service = cluster
        .get(&kinds::SERVICE, Some(IDENTITY_NAMESPACE), IDENTITY_NAME)
        .await
        .map_err(|error| format!("Service {IDENTITY_NAMESPACE}/{IDENTITY_NAME}: {error}"))?
        .ok_or_else(|| {
            "the identity service is not installed: run `ahornblatt-k8-ops identity install` first"
                .to_owned()
        })?;
    let mtls_port = service["spec"]["ports"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|port| port["name"] == "mtls")
        .and_then(|port| port["port"].as_u64())
        .and_then(|port| u16::try_from(port).ok())
        .unwrap_or(8443);
    let trust_domain = crate::spire::trust_domain(cluster, settings).await?;
    Ok((
        format!("https://{IDENTITY_NAME}.{IDENTITY_NAMESPACE}.svc:{mtls_port}"),
        crate::spire::spiffe_id(&trust_domain, IDENTITY_NAMESPACE, IDENTITY_NAME),
    ))
}

/// The identity URL a deployed agent's pod is given, if any.
pub fn identity_url_of(deployment: &Value) -> Option<String> {
    env_value(deployment, IDENTITY_URL_VARIABLE)
}
