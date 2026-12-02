//! The secrets of an agent (`ahornblatt-k8-ops secret set | list | get | delete` and the studio's
//! Secrets section, ADR-0120 decision 5, ADR-0131): the values at `<kv>/agents/<agent>/<key>`,
//! field `value`, and what `--variable` does – the mapping `NAME = "openbao:<kv>/<path>#value"` in
//! `[credentials.variables]` of the agent's ConfigMap `ahornblatt-config`. Nothing here prints; a
//! value is only handed to OpenBao and never put into a result or an error.
//!
//! A mapping changes the ConfigMap only: the pod reads its configuration at start, so the new
//! variable takes effect with the next deploy (which sees the changed configuration and rolls the
//! pod), not at once.

use std::collections::BTreeMap;
use std::fmt;

use ahornblatt_agent_deploy::owner::check_owner;
use ahornblatt_k8s::kinds;

use crate::agent::{
    self, CONFIG_MAP, config_map_object, current_config, render_config, variables_of,
};
use crate::services::Services;

/// The field of the KV secret that holds the value.
pub const FIELD: &str = "value";

/// Who asks. The operator of the command line may touch every agent; the studio only the agents
/// that are prepared and not owned by somebody else (H12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    Operator,
    /// `owner` is the owner the studio deploys as (`<repository>#<harness path>`), if it has one.
    Studio {
        owner: Option<String>,
    },
}

/// Why a secret call failed. `Display` is the text the command line prints.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecretError {
    /// The agent name, the key, the variable or the value is not acceptable.
    Invalid(String),
    /// The secret or the agent is not there.
    NotFound(String),
    /// The agent's namespace does not exist (studio).
    NotPrepared(String),
    /// The agent belongs to another owner (studio).
    OwnedElsewhere(String),
    /// The cluster or OpenBao refused or could not be reached.
    Failed(String),
}

impl fmt::Display for SecretError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(text)
            | Self::NotFound(text)
            | Self::NotPrepared(text)
            | Self::OwnedElsewhere(text)
            | Self::Failed(text) => f.write_str(text),
        }
    }
}

impl std::error::Error for SecretError {}

impl From<SecretError> for String {
    fn from(error: SecretError) -> Self {
        error.to_string()
    }
}

fn failed(text: impl Into<String>) -> SecretError {
    SecretError::Failed(text.into())
}

/// A key: letters, digits, `-`, `_` and `.`, at most 128.
pub fn validate_key(key: &str) -> Result<(), SecretError> {
    let valid = !key.is_empty()
        && key.len() <= 128
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    if valid {
        Ok(())
    } else {
        Err(SecretError::Invalid(format!(
            "'{key}' is not a valid key: use letters, digits, '-', '_' and '.' (at most 128)"
        )))
    }
}

/// Whether `name` is one of ahornblatt's own configuration variables.
pub fn is_ahornblatt_variable(name: &str) -> bool {
    ahornblatt_config::VARIABLES
        .iter()
        .any(|known| known.name == name)
}

/// A variable `--variable` may map: any valid environment variable name except those ahornblatt
/// reads directly from the process environment (`ahornblatt_config::is_read_directly`); a spec may
/// name its own (`${MIRO_TOKEN}`, ADR-0110 addendum).
pub fn validate_variable(name: &str) -> Result<(), SecretError> {
    if !ahornblatt_config::is_variable_name(name) {
        return Err(SecretError::Invalid(format!(
            "'{name}' is not a valid variable name: use letters, digits and '_', not starting with a digit"
        )));
    }
    if ahornblatt_config::is_read_directly(name) {
        return Err(SecretError::Invalid(format!(
            "{name} is read directly from the environment and cannot come from a credential source"
        )));
    }
    Ok(())
}

/// Like [`validate_variable`] for an agent of a known harness (the studio): the name must also be
/// one of ahornblatt's variables or named by the spec tree of `harness` (`spec_variables`), else
/// the agent would refuse to start with the mapping.
pub fn validate_variable_for_spec(
    name: &str,
    harness: &str,
    spec_variables: &std::collections::BTreeSet<String>,
) -> Result<(), SecretError> {
    validate_variable(name)?;
    if is_ahornblatt_variable(name) || spec_variables.contains(name) {
        Ok(())
    } else {
        Err(SecretError::Invalid(format!(
            "{name} is used neither by ahornblatt nor by the spec of {harness}: the agent would refuse to start"
        )))
    }
}

/// `agents/<agent>/<key>` below the KV mount.
pub fn path_of(agent: &str, key: &str) -> String {
    format!("{}/{key}", agent::kv_prefix(agent))
}

/// What the configuration maps a variable to for this secret.
fn source_of(services: &Services, agent: &str, key: &str) -> String {
    format!(
        "openbao:{}/{}#{FIELD}",
        services.settings.kv_mount,
        path_of(agent, key)
    )
}

/// Checks name and scope; the agent's namespace if it exists (the operator's calls look for it only
/// when they `need_namespace`). A studio call needs the namespace
/// (prepared) and refuses an agent of another owner.
pub(crate) async fn guard(
    services: &Services,
    scope: &Scope,
    agent: &str,
    need_namespace: bool,
) -> Result<Option<String>, SecretError> {
    agent::validate_name(agent).map_err(SecretError::Invalid)?;
    let Scope::Studio { owner } = scope else {
        return if need_namespace {
            namespace_of(services, agent).await
        } else {
            Ok(None)
        };
    };
    let found = ahornblatt_agent_deploy::gather::find_agent_namespace(&services.cluster, agent)
        .await
        .map_err(failed)?;
    let Some((namespace, current)) = found else {
        return Err(SecretError::NotPrepared(format!(
            "agent {agent} is not prepared yet: prepare the agent first (deployment setup, step 5)"
        )));
    };
    check_owner(current.as_deref(), owner.as_deref(), false)
        .map_err(|elsewhere| SecretError::OwnedElsewhere(elsewhere.message(agent, &namespace)))?;
    Ok(Some(namespace))
}

/// One secret of an agent – never its value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretRow {
    pub key: String,
    /// The configuration variable mapped to it (`list` with `with_variables`).
    pub variable: Option<String>,
    pub version: Option<u64>,
    /// When the latest version was written (RFC 3339).
    pub updated_at: Option<String>,
}

/// The secrets of an agent. `with_variables` also reads the agent's configuration to name the
/// variable each secret is mapped to (the first, alphabetically, if there are several).
pub async fn list(
    services: &Services,
    scope: &Scope,
    agent: &str,
    with_variables: bool,
) -> Result<Vec<SecretRow>, SecretError> {
    let namespace = guard(services, scope, agent, with_variables).await?;
    let settings = &services.settings;
    let bao = services.admin().map_err(failed)?;
    let mut mapped = BTreeMap::new();
    if let (true, Some(namespace)) = (with_variables, &namespace) {
        let config = current_config(&services.cluster, namespace)
            .await
            .map_err(failed)?;
        for (variable, source) in config.map(|text| variables_of(&text)).unwrap_or_default() {
            mapped.entry(source).or_insert(variable);
        }
    }
    let mut rows = Vec::new();
    for name in bao
        .kv_list(&settings.kv_mount, &agent::kv_prefix(agent))
        .await
        .map_err(|error| failed(format!("secrets of {agent}: {error}")))?
    {
        if name.ends_with('/') {
            continue;
        }
        let metadata = bao
            .kv_metadata(&settings.kv_mount, &path_of(agent, &name))
            .await
            .map_err(|error| failed(format!("secret {agent}/{name}: {error}")))?;
        rows.push(SecretRow {
            variable: mapped.get(&source_of(services, agent, &name)).cloned(),
            version: metadata.as_ref().map(|metadata| metadata.current_version),
            updated_at: metadata.and_then(|metadata| metadata.updated_time),
            key: name,
        });
    }
    Ok(rows)
}

/// A `set` that was checked and can be written: everything that can be refused is refused before
/// the value is even asked for.
#[derive(Debug, Clone)]
pub struct SetPlan {
    agent: String,
    key: String,
    variable: Option<String>,
    namespace: Option<String>,
}

/// The mapping a `set` wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mapping {
    pub variable: String,
    pub source: String,
    pub namespace: String,
    pub outcome: ahornblatt_k8s::Outcome,
}

/// What a `set` wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetResult {
    pub mount: String,
    /// `agents/<agent>/<key>` below the mount.
    pub path: String,
    pub version: u64,
    pub bytes: usize,
    pub mapping: Option<Mapping>,
}

/// Checks agent, key, variable and scope for a `set` (the studio needs a prepared agent, the
/// command line needs the agent's ConfigMap only with a variable).
pub async fn plan_set(
    services: &Services,
    scope: &Scope,
    agent: &str,
    key: &str,
    variable: Option<String>,
) -> Result<SetPlan, SecretError> {
    agent::validate_name(agent).map_err(SecretError::Invalid)?;
    validate_key(key)?;
    services.admin().map_err(failed)?;
    if let Some(name) = &variable {
        validate_variable(name)?;
    }
    let namespace = guard(services, scope, agent, variable.is_some()).await?;
    if variable.is_some() && namespace.is_none() {
        return Err(SecretError::NotFound(format!(
            "agent {agent} not found: --variable needs its ConfigMap (`ahornblatt-k8-ops agent add {agent}`)"
        )));
    }
    Ok(SetPlan {
        agent: agent.to_owned(),
        key: key.to_owned(),
        variable,
        namespace,
    })
}

impl SetPlan {
    /// Stores the value (a new version) and, with a variable, maps it in the agent's
    /// configuration. An empty value is refused.
    pub async fn write(&self, services: &Services, value: &str) -> Result<SetResult, SecretError> {
        if value.is_empty() {
            return Err(SecretError::Invalid("the value is empty".to_owned()));
        }
        let (agent, key) = (&self.agent, &self.key);
        let settings = &services.settings;
        let bao = services.admin().map_err(failed)?;
        let path = path_of(agent, key);
        let version = bao
            .kv_put_field(&settings.kv_mount, &path, FIELD, value)
            .await
            .map_err(|error| failed(format!("secret {agent}/{key}: {error}")))?;
        let mut result = SetResult {
            mount: settings.kv_mount.clone(),
            path,
            version,
            bytes: value.len(),
            mapping: None,
        };
        if let (Some(variable), Some(namespace)) = (&self.variable, &self.namespace) {
            let cluster = &services.cluster;
            let mut variables = current_config(cluster, namespace)
                .await
                .map_err(failed)?
                .map(|text| variables_of(&text))
                .unwrap_or_default();
            let source = source_of(services, agent, key);
            variables.insert(variable.clone(), source.clone());
            let outcome = write_variables(services, agent, namespace, &variables).await?;
            result.mapping = Some(Mapping {
                variable: variable.clone(),
                source,
                namespace: namespace.clone(),
                outcome,
            });
        }
        Ok(result)
    }
}

async fn write_variables(
    services: &Services,
    agent: &str,
    namespace: &str,
    variables: &BTreeMap<String, String>,
) -> Result<ahornblatt_k8s::Outcome, SecretError> {
    let config = config_map_object(
        namespace,
        &render_config(&services.settings, agent, variables),
    );
    services
        .cluster
        .ensure(&kinds::CONFIG_MAP, Some(namespace), &config)
        .await
        .map_err(|error| failed(format!("ConfigMap {namespace}/{CONFIG_MAP}: {error}")))
}

/// The value of a secret (`secret get --reveal`; the studio never calls this).
pub async fn read_value(
    services: &Services,
    agent: &str,
    key: &str,
) -> Result<String, SecretError> {
    agent::validate_name(agent).map_err(SecretError::Invalid)?;
    validate_key(key)?;
    let settings = &services.settings;
    let bao = services.admin().map_err(failed)?;
    let path = path_of(agent, key);
    if bao
        .kv_current_version(&settings.kv_mount, &path)
        .await
        .map_err(|error| failed(format!("secret {agent}/{key}: {error}")))?
        .is_none()
    {
        return Err(SecretError::NotFound(format!(
            "secret {agent}/{key} not found"
        )));
    }
    bao.kv_read_field(&settings.kv_mount, &path, FIELD)
        .await
        .map_err(|error| failed(format!("secret {agent}/{key}: {error}")))
}

/// What a `delete` removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteResult {
    pub mount: String,
    pub path: String,
    /// The variables whose mapping to this secret was removed from the configuration.
    pub unmapped: Vec<String>,
}

/// Removes the secret with all its versions. With `unmap` the variables mapped to it are removed
/// from the agent's configuration too (the studio does; the command line leaves the
/// configuration alone).
pub async fn delete(
    services: &Services,
    scope: &Scope,
    agent: &str,
    key: &str,
    unmap: bool,
) -> Result<DeleteResult, SecretError> {
    let namespace = guard(services, scope, agent, unmap).await?;
    validate_key(key)?;
    let settings = &services.settings;
    let bao = services.admin().map_err(failed)?;
    let path = path_of(agent, key);
    if bao
        .kv_current_version(&settings.kv_mount, &path)
        .await
        .map_err(|error| failed(format!("secret {agent}/{key}: {error}")))?
        .is_none()
    {
        return Err(SecretError::NotFound(format!(
            "secret {agent}/{key} not found"
        )));
    }
    bao.kv_delete_all(&settings.kv_mount, &path)
        .await
        .map_err(|error| failed(format!("secret {agent}/{key}: {error}")))?;
    let mut unmapped = Vec::new();
    if let (true, Some(namespace)) = (unmap, namespace) {
        let source = source_of(services, agent, key);
        let mut variables = current_config(&services.cluster, &namespace)
            .await
            .map_err(failed)?
            .map(|text| variables_of(&text))
            .unwrap_or_default();
        variables.retain(|variable, mapped| {
            let ours = *mapped == source;
            if ours {
                unmapped.push(variable.clone());
            }
            !ours
        });
        if !unmapped.is_empty() {
            write_variables(services, agent, &namespace, &variables).await?;
        }
    }
    Ok(DeleteResult {
        mount: settings.kv_mount.clone(),
        path,
        unmapped,
    })
}

async fn namespace_of(services: &Services, agent: &str) -> Result<Option<String>, SecretError> {
    agent::find_namespace(&services.cluster, agent)
        .await
        .map_err(failed)
}
