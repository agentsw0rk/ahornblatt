//! The names and objects of an agent's cluster side (ADR-0120): namespace, ClusterSPIFFEID, the
//! configuration with the server token's mapping. The writes are in [`crate::add`].

use std::collections::BTreeMap;

use ahornblatt_agent_deploy::config::TokenMapping;
use ahornblatt_agent_deploy::owner::OWNER_ANNOTATION;
use ahornblatt_k8s::{Cluster, kinds};
use serde_json::{Value, json};

use crate::settings::Settings;
use crate::spire::SPIFFE_ID_TEMPLATE;

pub use ahornblatt_agent_deploy::config::{kv_prefix, role_name, variables_of};
pub use ahornblatt_agent_deploy::gather::{current_config, find_namespace};
pub use ahornblatt_agent_deploy::names::{
    AGENT_LABEL, CONFIG_KEY, CONFIG_MAP, MANAGED_BY, MANAGER,
};
pub use ahornblatt_agent_deploy::objects::{config_map_object, service_account_object};

/// The one `ClusterSPIFFEID` for all agent namespaces.
pub const CLUSTER_SPIFFE_ID: &str = "ahornblatt-agents";

/// A DNS-1123 label.
pub fn validate_name(name: &str) -> Result<(), String> {
    let valid = !name.is_empty()
        && name.len() <= 63
        && name.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
        && name.ends_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if valid {
        Ok(())
    } else {
        Err(format!(
            "'{name}' is not a valid agent name: use lowercase letters, digits and '-' (at most 63, a DNS-1123 label)"
        ))
    }
}

/// The agents' namespaces: `(agent, namespace)`.
pub async fn agents(cluster: &Cluster) -> Result<Vec<(String, String)>, String> {
    let selector = format!("{AGENT_LABEL},{MANAGED_BY}={MANAGER}");
    let found = cluster
        .list(&kinds::NAMESPACE, None, Some(&selector))
        .await
        .map_err(|error| error.to_string())?;
    let mut agents: Vec<(String, String)> = found
        .iter()
        // A namespace that is being deleted belongs to an agent that was removed.
        .filter(|namespace| namespace["metadata"].get("deletionTimestamp").is_none())
        .filter_map(|namespace| {
            Some((
                namespace["metadata"]["labels"][AGENT_LABEL]
                    .as_str()?
                    .to_owned(),
                namespace["metadata"]["name"].as_str()?.to_owned(),
            ))
        })
        .collect();
    agents.sort();
    Ok(agents)
}

/// The agent's namespace; `owner` is its `ahornblatt.io/owner` annotation (ADR-0128 H12).
pub fn namespace_object(agent: &str, namespace: &str, owner: Option<&str>) -> Value {
    let mut object = json!({"apiVersion": "v1", "kind": "Namespace", "metadata": {"name": namespace, "labels": {
        AGENT_LABEL: agent,
        MANAGED_BY: MANAGER,
        "pod-security.kubernetes.io/enforce": "restricted",
    }}});
    if let Some(owner) = owner {
        object["metadata"]["annotations"] = json!({OWNER_ANNOTATION: owner});
    }
    object
}

pub fn cluster_spiffe_id_object() -> Value {
    json!({"apiVersion": "spire.spiffe.io/v1alpha1", "kind": "ClusterSPIFFEID",
        "metadata": {"name": CLUSTER_SPIFFE_ID, "labels": {MANAGED_BY: MANAGER}},
        "spec": {"spiffeIDTemplate": SPIFFE_ID_TEMPLATE,
            "namespaceSelector": {"matchExpressions": [
                {"key": AGENT_LABEL, "operator": "Exists"}]}}})
}

/// The agent's `ahornblatt.toml` (ADR-0110) with this tool's OpenBao settings.
pub fn render_config(
    settings: &Settings,
    agent: &str,
    variables: &BTreeMap<String, String>,
) -> String {
    ahornblatt_agent_deploy::config::render_config(&settings.openbao(), agent, variables)
}

/// What the configuration says about the server token (shared with the studio).
pub fn token_mapping(settings: &Settings, agent: &str, config: &str) -> TokenMapping {
    ahornblatt_agent_deploy::config::token_mapping(&settings.openbao(), agent, config)
}
