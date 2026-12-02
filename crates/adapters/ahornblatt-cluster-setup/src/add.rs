//! `agent add`: the namespace, service account, ClusterSPIFFEID, server token, configuration and
//! the OpenBao policy and role of one agent (ADR-0120, ADR-0131 stage 2). Idempotent: running it
//! again changes nothing. Every object written is reported as a [`Step`] to a callback, so the CLI
//! prints the lines and the studio streams them; the lines are exactly what `ahornblatt-k8-ops` prints.

use ahornblatt_agent_deploy::config::{TOKEN_FIELD, TOKEN_KEY, TokenMapping};
use ahornblatt_agent_deploy::names::TOKEN_VARIABLE;
use ahornblatt_agent_deploy::owner::{OwnerAction, check_owner, owner_of};
use ahornblatt_k8s::{Cluster, kinds};
use ahornblatt_openbao::{jwt_role, kv_read_policy};
use serde_json::json;

use crate::agent::{
    AGENT_LABEL, CLUSTER_SPIFFE_ID, CONFIG_MAP, MANAGED_BY, MANAGER, cluster_spiffe_id_object,
    config_map_object, current_config, find_namespace, kv_prefix, namespace_object, render_config,
    role_name, service_account_object, token_mapping, validate_name, variables_of,
};
use crate::services::Services;
use crate::spire;

/// What happened to one object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Created,
    Updated,
    Unchanged,
    /// Left as it was on purpose (an existing server token, a token mapped elsewhere).
    Kept,
    /// A note, not an object (the trust domain, a change of the owner).
    Info,
}

impl Outcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Outcome::Created => "created",
            Outcome::Updated => "updated",
            Outcome::Unchanged => "unchanged",
            Outcome::Kept => "kept",
            Outcome::Info => "info",
        }
    }
}

impl From<ahornblatt_k8s::Outcome> for Outcome {
    fn from(outcome: ahornblatt_k8s::Outcome) -> Self {
        match outcome {
            ahornblatt_k8s::Outcome::Created => Outcome::Created,
            ahornblatt_k8s::Outcome::Updated => Outcome::Updated,
            ahornblatt_k8s::Outcome::Unchanged => Outcome::Unchanged,
        }
    }
}

impl From<ahornblatt_openbao::Outcome> for Outcome {
    fn from(outcome: ahornblatt_openbao::Outcome) -> Self {
        match outcome {
            ahornblatt_openbao::Outcome::Created => Outcome::Created,
            ahornblatt_openbao::Outcome::Updated => Outcome::Updated,
            ahornblatt_openbao::Outcome::Unchanged => Outcome::Unchanged,
        }
    }
}

/// One thing `add` did: `kind` is `trust_domain`, `namespace`, `owner`, `pull_secret`,
/// `service_account`, `cluster_spiffe_id`, `server_token`, `config_map`, `openbao_policy` or
/// `openbao_role`; `line` is the CLI's line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub kind: &'static str,
    pub name: String,
    pub outcome: Outcome,
    pub line: String,
}

/// What to add.
#[derive(Debug, Clone, Default)]
pub struct AddRequest {
    pub agent: String,
    /// Default: the agent's name.
    pub namespace: Option<String>,
    /// `NAMESPACE/NAME` of an image pull secret to copy into the agent's namespace.
    pub pull_secret: Option<String>,
    /// `<project repository>#<harness path>` (ADR-0128 H12).
    pub owner: Option<String>,
    /// Take the agent over from another owner.
    pub adopt: bool,
}

/// The OpenBao writes of an agent: its read policy and its JWT role (pure).
pub struct OpenBaoWrites {
    pub role: String,
    pub policy: String,
    pub policy_summary: String,
    pub jwt_role_body: serde_json::Value,
}

pub fn openbao_writes(
    settings: &crate::settings::Settings,
    agent: &str,
    subject: &str,
) -> OpenBaoWrites {
    let role = role_name(agent);
    OpenBaoWrites {
        policy: kv_read_policy(&settings.kv_mount, &kv_prefix(agent)),
        policy_summary: format!("reads {}/data/{}/*", settings.kv_mount, kv_prefix(agent)),
        jwt_role_body: jwt_role(&settings.audience, subject, &role),
        role,
    }
}

/// The line about the namespace's owner.
pub fn owner_line(namespace: &str, action: &OwnerAction) -> String {
    match action {
        OwnerAction::Keep => format!("namespace {namespace}: owner unchanged"),
        OwnerAction::Set(owner) => format!("namespace {namespace}: owner {owner}"),
        OwnerAction::Replace { from, to } => {
            format!("namespace {namespace}: owner {to} (taken over from {from})")
        }
    }
}

/// A random token of 32 bytes, hex encoded.
pub(crate) fn random_token() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes)
        .map_err(|error| format!("cannot get random bytes for the server token: {error}"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Creates the server token in OpenBao if there is none (kept if present; its value is never
/// reported). Nothing is written when `AHORNBLATT_SERVER_TOKEN` is mapped to something else.
async fn ensure_token_secret(
    services: &Services,
    on_step: &mut impl FnMut(Step),
    agent: &str,
    mapping: &TokenMapping,
) -> Result<(), String> {
    let settings = &services.settings;
    if let Some(other) = &mapping.other {
        on_step(Step {
            kind: "server_token",
            name: agent.to_owned(),
            outcome: Outcome::Kept,
            line: format!(
                "server token: {TOKEN_VARIABLE} is mapped to {other} in the configuration, kept as it is"
            ),
        });
        return Ok(());
    }
    let bao = services.admin()?;
    let path = mapping.path.as_str();
    let exists = bao
        .kv_current_version(&settings.kv_mount, path)
        .await
        .map_err(|error| format!("server token of {agent}: {error}"))?
        .is_some();
    let (outcome, line) = if exists {
        (
            Outcome::Kept,
            format!("server token {}/{path}: kept", settings.kv_mount),
        )
    } else {
        bao.kv_put_field(&settings.kv_mount, path, TOKEN_FIELD, &random_token()?)
            .await
            .map_err(|error| format!("server token of {agent}: {error}"))?;
        (
            Outcome::Created,
            format!(
                "server token {}/{path}: created (read it with `ahornblatt-k8-ops secret get {agent} {TOKEN_KEY} --reveal`)",
                settings.kv_mount
            ),
        )
    };
    on_step(Step {
        kind: "server_token",
        name: format!("{}/{path}", settings.kv_mount),
        outcome,
        line,
    });
    Ok(())
}

/// Maps `AHORNBLATT_SERVER_TOKEN` to the server token and creates the token if there is none; the
/// secret comes first, so that the configuration never points at a secret that is missing.
/// Returns the text of the configuration.
pub async fn ensure_token(
    services: &Services,
    on_step: &mut impl FnMut(Step),
    agent: &str,
    namespace: &str,
    config: &str,
) -> Result<String, String> {
    let mapping = token_mapping(&services.settings, agent, config);
    ensure_token_secret(services, on_step, agent, &mapping).await?;
    if !mapping.adds_mapping(config) {
        return Ok(config.to_owned());
    }
    let text = mapping.config;
    let outcome = services
        .cluster
        .ensure(
            &kinds::CONFIG_MAP,
            Some(namespace),
            &config_map_object(namespace, &text),
        )
        .await
        .map_err(|error| format!("ConfigMap {namespace}/{CONFIG_MAP}: {error}"))?;
    let outcome = Outcome::from(outcome);
    on_step(Step {
        kind: "config_map",
        name: format!("{namespace}/{CONFIG_MAP}"),
        outcome,
        line: format!(
            "ConfigMap {namespace}/{CONFIG_MAP} ({TOKEN_VARIABLE} -> the server token): {}",
            outcome.as_str()
        ),
    });
    Ok(text)
}

/// Adds the agent: reads and checks first, then writes, reporting every object to `on_step`.
pub async fn add(
    services: &Services,
    request: &AddRequest,
    on_step: &mut impl FnMut(Step),
) -> Result<(), String> {
    let agent = request.agent.as_str();
    validate_name(agent)?;
    let namespace = request
        .namespace
        .clone()
        .unwrap_or_else(|| agent.to_owned());
    validate_name(&namespace)?;
    let settings = &services.settings;
    let cluster = &services.cluster;
    let bao = services.admin()?;

    let trust_domain = spire::trust_domain(cluster, settings).await?;
    let subject = spire::spiffe_id(&trust_domain, &namespace, agent);
    on_step(Step {
        kind: "trust_domain",
        name: trust_domain.clone(),
        outcome: Outcome::Info,
        line: format!("trust domain {trust_domain}; identity {subject}"),
    });

    // Refuse before changing anything.
    match bao
        .auth_methods()
        .await
        .map_err(|error| error.to_string())?
        .get(settings.jwt_mount.as_str())
    {
        Some(kind) if kind == "jwt" => {}
        _ => {
            return Err(format!(
                "the JWT auth method {}/ is not enabled in OpenBao: run `ahornblatt-k8-ops openbao setup` first",
                settings.jwt_mount
            ));
        }
    }
    let existing = cluster
        .get(&kinds::NAMESPACE, None, &namespace)
        .await
        .map_err(|error| error.to_string())?;
    if let Some(existing) = &existing
        && existing["metadata"]["labels"][AGENT_LABEL].as_str() != Some(agent)
    {
        return Err(format!(
            "namespace {namespace} exists and does not belong to agent {agent} (label {AGENT_LABEL}); choose another with --namespace"
        ));
    }
    if let Some(other) = find_namespace(cluster, agent).await?
        && other != namespace
    {
        return Err(format!("agent {agent} already lives in namespace {other}"));
    }
    let current_owner = existing.as_ref().and_then(owner_of);
    let action = check_owner(
        current_owner.as_deref(),
        request.owner.as_deref(),
        request.adopt,
    )
    .map_err(|refused| refused.message(agent, &namespace))?;

    let outcome = cluster
        .ensure(
            &kinds::NAMESPACE,
            None,
            &namespace_object(
                agent,
                &namespace,
                action.resulting(current_owner.as_deref()).as_deref(),
            ),
        )
        .await
        .map_err(|error| format!("namespace {namespace}: {error}"))?;
    let outcome = Outcome::from(outcome);
    on_step(Step {
        kind: "namespace",
        name: namespace.clone(),
        outcome,
        line: format!("namespace {namespace}: {}", outcome.as_str()),
    });
    if action != OwnerAction::Keep {
        on_step(Step {
            kind: "owner",
            name: namespace.clone(),
            outcome: Outcome::Info,
            line: owner_line(&namespace, &action),
        });
    }

    let pull_name = match &request.pull_secret {
        Some(reference) => Some(copy_pull_secret(cluster, on_step, reference, &namespace).await?),
        None => None,
    };

    let account = service_account_object(agent, &namespace, pull_name.as_deref());
    let outcome = cluster
        .ensure(&kinds::SERVICE_ACCOUNT, Some(&namespace), &account)
        .await
        .map_err(|error| format!("service account {agent}: {error}"))?;
    let outcome = Outcome::from(outcome);
    on_step(Step {
        kind: "service_account",
        name: format!("{namespace}/{agent}"),
        outcome,
        line: format!("service account {namespace}/{agent}: {}", outcome.as_str()),
    });

    let outcome = cluster
        .ensure(&kinds::CLUSTER_SPIFFE_ID, None, &cluster_spiffe_id_object())
        .await
        .map_err(|error| format!("ClusterSPIFFEID {CLUSTER_SPIFFE_ID}: {error}"))?;
    let outcome = Outcome::from(outcome);
    on_step(Step {
        kind: "cluster_spiffe_id",
        name: CLUSTER_SPIFFE_ID.to_owned(),
        outcome,
        line: format!("ClusterSPIFFEID {CLUSTER_SPIFFE_ID}: {}", outcome.as_str()),
    });

    // Keep the variables that `secret set --variable` mapped.
    let variables = current_config(cluster, &namespace)
        .await?
        .map(|text| variables_of(&text))
        .unwrap_or_default();
    // The server token comes first, so that the configuration never maps a secret that is
    // missing; the studio's Deploy needs the mapping (ADR-0128 H11).
    let text = render_config(settings, agent, &variables);
    let mapping = token_mapping(settings, agent, &text);
    ensure_token_secret(services, on_step, agent, &mapping).await?;
    let config = config_map_object(&namespace, &mapping.config);
    let outcome = cluster
        .ensure(&kinds::CONFIG_MAP, Some(&namespace), &config)
        .await
        .map_err(|error| format!("ConfigMap {CONFIG_MAP}: {error}"))?;
    let outcome = Outcome::from(outcome);
    on_step(Step {
        kind: "config_map",
        name: format!("{namespace}/{CONFIG_MAP}"),
        outcome,
        line: format!("ConfigMap {namespace}/{CONFIG_MAP}: {}", outcome.as_str()),
    });

    let writes = openbao_writes(settings, agent, &subject);
    let role = writes.role.as_str();
    let outcome = bao
        .ensure_policy(role, &writes.policy)
        .await
        .map_err(|error| format!("OpenBao policy {role}: {error}"))?;
    let outcome = Outcome::from(outcome);
    on_step(Step {
        kind: "openbao_policy",
        name: role.to_owned(),
        outcome,
        line: format!(
            "OpenBao policy {role} ({}): {}",
            writes.policy_summary,
            outcome.as_str()
        ),
    });
    let outcome = bao
        .ensure_jwt_role(&settings.jwt_mount, role, &writes.jwt_role_body)
        .await
        .map_err(|error| format!("OpenBao role {role}: {error}"))?;
    let outcome = Outcome::from(outcome);
    on_step(Step {
        kind: "openbao_role",
        name: role.to_owned(),
        outcome,
        line: format!(
            "OpenBao role auth/{}/role/{role} (subject {subject}): {}",
            settings.jwt_mount,
            outcome.as_str()
        ),
    });
    Ok(())
}

/// Copies the image pull secret `namespace/name` into `target` under the same name.
pub async fn copy_pull_secret(
    cluster: &Cluster,
    on_step: &mut impl FnMut(Step),
    reference: &str,
    target: &str,
) -> Result<String, String> {
    let (source_ns, name) = reference
        .split_once('/')
        .filter(|(namespace, name)| !namespace.is_empty() && !name.is_empty())
        .ok_or_else(|| format!("--pull-secret takes NAMESPACE/NAME, not '{reference}'"))?;
    let source = cluster
        .get(&kinds::SECRET, Some(source_ns), name)
        .await
        .map_err(|error| format!("pull secret {reference}: {error}"))?
        .ok_or_else(|| format!("pull secret {reference} not found"))?;
    // A copy that is already equal (e.g. cloned by Kyverno, which guards its labels) is left alone.
    let existing = cluster
        .get(&kinds::SECRET, Some(target), name)
        .await
        .map_err(|error| format!("pull secret {name}: {error}"))?;
    let outcome = match existing {
        Some(found) if found["type"] == source["type"] && found["data"] == source["data"] => {
            Outcome::Unchanged
        }
        _ => {
            let copy = json!({"apiVersion": "v1", "kind": "Secret",
                "metadata": {"name": name, "namespace": target, "labels": {MANAGED_BY: MANAGER}},
                "type": source["type"], "data": source["data"]});
            Outcome::from(
                cluster
                    .ensure(&kinds::SECRET, Some(target), &copy)
                    .await
                    .map_err(|error| format!("pull secret {name}: {error}"))?,
            )
        }
    };
    on_step(Step {
        kind: "pull_secret",
        name: format!("{target}/{name}"),
        outcome,
        line: format!(
            "pull secret {target}/{name} (copied from {reference}): {}",
            outcome.as_str()
        ),
    });
    Ok(name.to_owned())
}
