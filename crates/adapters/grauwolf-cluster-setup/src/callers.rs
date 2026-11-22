//! The read side of `agent allow | deny | callers` (ADR-0109 Q7-Q9): who may call an agent and
//! whether its NetworkPolicy fits. The writes stay in `grauwolf-k8-ops`.

use std::collections::BTreeSet;

use grauwolf_k8s::{Cluster, kinds};
use serde_json::Value;

pub use grauwolf_agent_deploy::callers::*;

/// The ID is in the mapping, as the service reads it: exactly, or by a prefix ending in `/*`
/// (whole segments only).
pub fn is_allowed(callers: &Callers, id: &str) -> bool {
    callers.contains_key(id)
        || callers.keys().any(|key| {
            key.strip_suffix("/*").is_some_and(|prefix| {
                id.strip_prefix(prefix)
                    .is_some_and(|rest| rest.starts_with('/'))
            })
        })
}

/// `(http port, mTLS port)` of the agent's pod: from the Deployment, else the defaults.
pub async fn ports_of(cluster: &Cluster, namespace: &str, agent: &str) -> (u16, u16) {
    let deployment = cluster
        .get(&kinds::DEPLOYMENT, Some(namespace), agent)
        .await
        .ok()
        .flatten();
    let find = |name: &str, default: u16| {
        deployment
            .as_ref()
            .and_then(|deployment| {
                deployment["spec"]["template"]["spec"]["containers"][0]["ports"]
                    .as_array()?
                    .iter()
                    .find(|port| port["name"] == name)?["containerPort"]
                    .as_u64()
            })
            .and_then(|port| u16::try_from(port).ok())
            .unwrap_or(default)
    };
    (find("http", DEFAULT_PORT), find("mtls", DEFAULT_MTLS_PORT))
}

pub fn describe_namespaces(callers: &Callers) -> String {
    let namespaces = caller_namespaces(callers);
    if namespaces.is_empty() {
        "nobody".to_owned()
    } else {
        format!(
            "namespace {}",
            namespaces.into_iter().collect::<Vec<_>>().join(", ")
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicyState {
    Matches,
    Differs,
    Missing,
}

impl PolicyState {
    pub fn word(self) -> &'static str {
        match self {
            PolicyState::Matches => "matches",
            PolicyState::Differs => "differs",
            PolicyState::Missing => "missing",
        }
    }
}

/// The policy in the cluster against the one asked for (`expected`, from [`policy_object`]).
pub async fn policy_state(
    cluster: &Cluster,
    namespace: &str,
    expected: &Value,
) -> Result<PolicyState, String> {
    Ok(match policy_in_cluster(cluster, namespace).await? {
        None => PolicyState::Missing,
        Some(existing) if existing["spec"] == expected["spec"] => PolicyState::Matches,
        Some(_) => PolicyState::Differs,
    })
}

pub async fn policy_in_cluster(
    cluster: &Cluster,
    namespace: &str,
) -> Result<Option<Value>, String> {
    cluster
        .get(&kinds::NETWORK_POLICY, Some(namespace), NETWORK_POLICY)
        .await
        .map_err(|error| format!("NetworkPolicy {namespace}/{NETWORK_POLICY}: {error}"))
}

/// The namespaces the mTLS rule of the policy admits.
pub fn admitted_namespaces(policy: &Value) -> BTreeSet<String> {
    policy["spec"]["ingress"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|rule| rule["from"].as_array().into_iter().flatten())
        .filter_map(|peer| {
            peer["namespaceSelector"]["matchLabels"][NAMESPACE_NAME_LABEL]
                .as_str()
                .map(str::to_owned)
        })
        .collect()
}
