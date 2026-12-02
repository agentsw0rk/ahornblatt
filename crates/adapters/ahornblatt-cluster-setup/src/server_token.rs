//! The server token of an agent (F14.37, owner 2026-11-26): what the studio's *Copy* and *Rotate*
//! and `ahornblatt-k8-ops agent token rotate` do with `<kv>/agents/<agent>/server-token`, the secret
//! that `AHORNBLATT_SERVER_TOKEN` is mapped to.
//!
//! Nothing here prints. The value is only ever in the result of [`reveal`] (the one explicit read)
//! and never in a status, an error or a log line.
//!
//! **When an agent uses a new token:** the service reads `AHORNBLATT_SERVER_TOKEN` once, when it
//! starts. The credential refresh of ADR-0110 (every 5 minutes by default) renews the cached
//! values of the environment, but the running service keeps the token it started with, so a
//! rotated token is in use after the next restart or deploy ([`TAKES_EFFECT`]). Callers that
//! present the old token are refused from then on.

use ahornblatt_agent_deploy::config::{TOKEN_FIELD, TOKEN_KEY};
use ahornblatt_agent_deploy::names::TOKEN_VARIABLE;

use crate::agent::{current_config, token_mapping};
use crate::secrets::{self, Scope, SecretError};
use crate::services::Services;

/// What to tell about when a rotated token takes effect.
pub const TAKES_EFFECT: &str = "the agent reads its server token only when it starts: the new token is in use after the next restart or deploy (the credential refresh does not change it in a running agent); callers that use the old token are refused from then on";

/// What is known about the server token without reading it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    /// `agents/<agent>/server-token` below the KV mount.
    pub path: String,
    /// The secret exists in OpenBao.
    pub exists: bool,
    pub version: Option<u64>,
    /// When the current version was written (RFC 3339).
    pub updated_at: Option<String>,
    /// `AHORNBLATT_SERVER_TOKEN` is mapped to this other source: the token is not managed here.
    pub mapped_elsewhere: Option<String>,
}

/// What a rotation wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rotated {
    pub path: String,
    pub version: u64,
}

fn failed(error: impl std::fmt::Display) -> SecretError {
    SecretError::Failed(error.to_string())
}

/// Where the token is and whether the configuration maps the variable to it.
async fn locate(
    services: &Services,
    scope: &Scope,
    agent: &str,
) -> Result<(String, Option<String>), SecretError> {
    let namespace = secrets::guard(services, scope, agent, true).await?;
    let namespace = namespace.ok_or_else(|| {
        SecretError::NotFound(format!(
            "agent {agent} not found (`ahornblatt-k8-ops agent add {agent}`)"
        ))
    })?;
    let config = current_config(&services.cluster, &namespace)
        .await
        .map_err(failed)?
        .unwrap_or_default();
    let mapping = token_mapping(&services.settings, agent, &config);
    Ok((mapping.path, mapping.other))
}

/// Whether the token exists, its version and time – never the value.
pub async fn status(
    services: &Services,
    scope: &Scope,
    agent: &str,
) -> Result<Status, SecretError> {
    let (path, mapped_elsewhere) = locate(services, scope, agent).await?;
    let bao = services.admin().map_err(failed)?;
    let mount = &services.settings.kv_mount;
    let metadata = bao
        .kv_metadata(mount, &path)
        .await
        .map_err(|error| failed(format!("server token of {agent}: {error}")))?;
    Ok(Status {
        path,
        exists: metadata.is_some(),
        version: metadata.as_ref().map(|metadata| metadata.current_version),
        updated_at: metadata.and_then(|metadata| metadata.updated_time),
        mapped_elsewhere,
    })
}

/// The value of the server token (the studio's *Copy*, only on an explicit request). A token that
/// does not exist is `NotFound`; one mapped elsewhere is `Invalid` (this does not manage it).
pub async fn reveal(
    services: &Services,
    scope: &Scope,
    agent: &str,
) -> Result<String, SecretError> {
    let (path, other) = locate(services, scope, agent).await?;
    refuse_other(agent, other)?;
    let bao = services.admin().map_err(failed)?;
    let mount = &services.settings.kv_mount;
    if bao
        .kv_current_version(mount, &path)
        .await
        .map_err(|error| failed(format!("server token of {agent}: {error}")))?
        .is_none()
    {
        return Err(SecretError::NotFound(format!(
            "agent {agent} has no server token yet: deploy it once (`agent add` or `agent deploy` creates it)"
        )));
    }
    bao.kv_read_field(mount, &path, TOKEN_FIELD)
        .await
        .map_err(|error| failed(format!("server token of {agent}: {error}")))
}

/// Writes a new random server token as the next version. Creates the secret when there is none.
pub async fn rotate(
    services: &Services,
    scope: &Scope,
    agent: &str,
) -> Result<Rotated, SecretError> {
    let (path, other) = locate(services, scope, agent).await?;
    refuse_other(agent, other)?;
    let bao = services.admin().map_err(failed)?;
    let value = crate::add::random_token().map_err(SecretError::Failed)?;
    let version = bao
        .kv_put_field(&services.settings.kv_mount, &path, TOKEN_FIELD, &value)
        .await
        .map_err(|error| failed(format!("server token of {agent}: {error}")))?;
    Ok(Rotated { path, version })
}

fn refuse_other(agent: &str, other: Option<String>) -> Result<(), SecretError> {
    match other {
        Some(other) => Err(SecretError::Invalid(format!(
            "{TOKEN_VARIABLE} of {agent} is mapped to {other}, not to its own {TOKEN_KEY}: change that secret with `secret set`"
        ))),
        None => Ok(()),
    }
}

/// The path below the KV mount of the agent's own server token.
pub fn path_of(agent: &str) -> String {
    secrets::path_of(agent, TOKEN_KEY)
}
