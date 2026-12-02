//! The reads of an agent deploy: what the cluster says that the objects depend on. (The files of
//! the agent tree are read by [`crate::agent_files::AgentFiles::read`], the callers by
//! [`crate::callers::read_callers`], the egress destinations by [`crate::egress::plan`].)

use ahornblatt_k8s::{Cluster, kinds};

use crate::names::{AGENT_LABEL, CONFIG_KEY, CONFIG_MAP, MANAGED_BY, MANAGER};

/// The text of the agent's `ahornblatt.toml` as it is in the cluster.
pub async fn current_config(cluster: &Cluster, namespace: &str) -> Result<Option<String>, String> {
    Ok(cluster
        .get(&kinds::CONFIG_MAP, Some(namespace), CONFIG_MAP)
        .await
        .map_err(|error| error.to_string())?
        .and_then(|object| object["data"][CONFIG_KEY].as_str().map(str::to_owned)))
}

/// The namespace of an agent created by this tool.
pub async fn find_namespace(cluster: &Cluster, agent: &str) -> Result<Option<String>, String> {
    Ok(find_agent_namespace(cluster, agent)
        .await?
        .map(|(name, _)| name))
}

/// The namespace of an agent created by this tool and its owner (ADR-0128 H12), if it has one.
pub async fn find_agent_namespace(
    cluster: &Cluster,
    agent: &str,
) -> Result<Option<(String, Option<String>)>, String> {
    let selector = format!("{AGENT_LABEL}={agent},{MANAGED_BY}={MANAGER}");
    let found = cluster
        .list(&kinds::NAMESPACE, None, Some(&selector))
        .await
        .map_err(|error| error.to_string())?;
    Ok(found.first().and_then(|namespace| {
        Some((
            namespace["metadata"]["name"].as_str()?.to_owned(),
            crate::owner::owner_of(namespace),
        ))
    }))
}
