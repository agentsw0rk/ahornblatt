//! Where the studio's test call of an agent goes (F14.37, ADR-0136 stage 3): the newest ready pod
//! of the agent, the HTTP port of its pod and the server token (read from OpenBao for this call;
//! it is in [`Endpoint::token`] and nowhere else – `Debug` hides it). The studio forwards that
//! port through the Kubernetes API (`ahornblatt_k8s::Cluster::port_forward`) and calls the agent
//! with the token, because the API server's service proxy strips the `Authorization` header.

use std::fmt;

use ahornblatt_agent_deploy::rollout::{pod_info, pods};

use crate::callers::ports_of;
use crate::secrets::{self, Scope, SecretError};
use crate::server_token;
use crate::services::Services;

/// Why there is nowhere to call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EndpointError {
    /// The agent, its owner or its token (see [`SecretError`]).
    Secret(SecretError),
    /// No pod of the agent is ready.
    NoReadyPod(String),
}

impl fmt::Display for EndpointError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Secret(error) => error.fmt(f),
            Self::NoReadyPod(text) => f.write_str(text),
        }
    }
}

impl std::error::Error for EndpointError {}

impl From<SecretError> for EndpointError {
    fn from(error: SecretError) -> Self {
        Self::Secret(error)
    }
}

/// A pod and port to call, and the token to call it with.
#[derive(Clone, PartialEq, Eq)]
pub struct Endpoint {
    pub namespace: String,
    pub pod: String,
    /// The HTTP port of the pod.
    pub port: u16,
    token: String,
}

impl Endpoint {
    /// The server token. Only for the `Authorization` header of the call.
    pub fn token(&self) -> &str {
        &self.token
    }
}

impl fmt::Debug for Endpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Endpoint")
            .field("namespace", &self.namespace)
            .field("pod", &self.pod)
            .field("port", &self.port)
            .field("token", &"<hidden>")
            .finish()
    }
}

/// The pod, port and token for a call to `agent`. The owner rules and the OpenBao token are those
/// of the secrets; a token mapped to another source is not read (`SecretError::Invalid`).
pub async fn endpoint(
    services: &Services,
    scope: &Scope,
    agent: &str,
) -> Result<Endpoint, EndpointError> {
    let mut found = endpoint_without_token(services, scope, agent).await?;
    found.token = server_token::reveal(services, scope, agent).await?;
    Ok(found)
}

/// The same without reading the server token (it stays empty): for a call that carries the
/// bearer token of a signed-in person, so OpenBao is not touched.
pub async fn endpoint_without_token(
    services: &Services,
    scope: &Scope,
    agent: &str,
) -> Result<Endpoint, EndpointError> {
    let namespace = secrets::guard(services, scope, agent, true)
        .await?
        .ok_or_else(|| {
            SecretError::NotFound(format!(
                "agent {agent} not found (`ahornblatt-k8-ops agent add {agent}`)"
            ))
        })?;
    let found = pods(&services.cluster, &namespace, agent)
        .await
        .map_err(SecretError::Failed)?;
    let pod = found
        .iter()
        .map(pod_info)
        .rfind(|pod| pod.ready && pod.phase == "Running")
        .ok_or_else(|| {
            EndpointError::NoReadyPod(format!(
                "agent {agent} has no ready pod: deploy it and wait until it is ready"
            ))
        })?;
    let (port, _) = ports_of(&services.cluster, &namespace, agent).await;
    Ok(Endpoint {
        namespace,
        pod: pod.name,
        port,
        token: String::new(),
    })
}
