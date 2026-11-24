//! The read side of `agent allow | deny | callers` (ADR-0109 Q7-Q9): who may call an agent and
//! whether its NetworkPolicy fits. The writes stay in `grauwolf-k8-ops`.

use std::collections::BTreeSet;

use grauwolf_k8s::{Cluster, kinds};
use serde_json::{Value, json};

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

/// The annotation of `grauwolf-callers` that marks the entries made automatically (ADR-0128 H13
/// stage 2): a JSON object of SPIFFE ID to `harness <caller harness path>`. `callers.json` stays
/// the plain mapping the service reads; an entry without a mark was made by hand with
/// `agent allow` and is never withdrawn automatically.
pub const GRANTED_BY: &str = "grauwolf.io/granted-by";

/// SPIFFE ID to the mark of the harness that granted it.
pub type Marks = std::collections::BTreeMap<String, String>;

/// [`callers_object`] with the marks as the annotation (none: no annotation).
pub fn callers_object_marked(namespace: &str, callers: &Callers, marks: &Marks) -> Value {
    let mut object = callers_object(namespace, callers);
    if !marks.is_empty() {
        object["metadata"]["annotations"] = json!({GRANTED_BY: json!(marks).to_string()});
    }
    object
}

/// The marks of a ConfigMap object; an unreadable annotation is no marks.
pub fn marks_of(object: &Value) -> Marks {
    object["metadata"]["annotations"][GRANTED_BY]
        .as_str()
        .and_then(|text| serde_json::from_str(text).ok())
        .unwrap_or_default()
}

/// Gather: the marks of the callers in `namespace`.
pub async fn read_marks(cluster: &Cluster, namespace: &str) -> Result<Marks, String> {
    Ok(cluster
        .get(&kinds::CONFIG_MAP, Some(namespace), CALLERS_MAP)
        .await
        .map_err(|error| format!("ConfigMap {namespace}/{CALLERS_MAP}: {error}"))?
        .map(|object| marks_of(&object))
        .unwrap_or_default())
}

/// Writes the mapping with its marks (only those of entries that are still there); the outcome
/// says whether anything changed.
pub async fn write_callers(
    cluster: &Cluster,
    namespace: &str,
    callers: &Callers,
    marks: &Marks,
) -> Result<grauwolf_k8s::Outcome, String> {
    let marks: Marks = marks
        .iter()
        .filter(|(id, _)| callers.contains_key(*id))
        .map(|(id, mark)| (id.clone(), mark.clone()))
        .collect();
    let fail =
        |error: grauwolf_k8s::K8sError| format!("ConfigMap {namespace}/{CALLERS_MAP}: {error}");
    let outcome = cluster
        .ensure(
            &kinds::CONFIG_MAP,
            Some(namespace),
            &callers_object_marked(namespace, callers, &marks),
        )
        .await
        .map_err(fail)?;
    // Without marks the annotation must be gone; an apply that leaves it out does not remove it
    // everywhere, so say so.
    if marks.is_empty()
        && let Some(object) = cluster
            .get(&kinds::CONFIG_MAP, Some(namespace), CALLERS_MAP)
            .await
            .map_err(fail)?
        && object["metadata"]["annotations"].get(GRANTED_BY).is_some()
    {
        cluster
            .patch(
                &kinds::CONFIG_MAP,
                Some(namespace),
                CALLERS_MAP,
                &json!({"metadata": {"annotations": {GRANTED_BY: null}}}),
            )
            .await
            .map_err(fail)?;
    }
    Ok(outcome)
}

/// Makes the NetworkPolicy of `agent` fit `callers` and the ports of its pod (`http`, `mtls`).
pub async fn ensure_policy(
    cluster: &Cluster,
    agent: &str,
    namespace: &str,
    callers: &Callers,
    (http, mtls): (u16, u16),
) -> Result<grauwolf_k8s::Outcome, String> {
    let desired = policy_object(agent, namespace, http, mtls, callers);
    let mut outcome = cluster
        .ensure(&kinds::NETWORK_POLICY, Some(namespace), &desired)
        .await
        .map_err(|error| format!("NetworkPolicy {NETWORK_POLICY}: {error}"))?;
    // `ensure` trusts its hash annotation, which survives an edit by hand: the rules of a policy
    // matter too much to leave a deviation in place.
    if outcome == grauwolf_k8s::Outcome::Unchanged
        && policy_state(cluster, namespace, &desired).await? == PolicyState::Differs
    {
        cluster
            .patch(
                &kinds::NETWORK_POLICY,
                Some(namespace),
                NETWORK_POLICY,
                &json!({"spec": desired["spec"]}),
            )
            .await
            .map_err(|error| format!("NetworkPolicy {NETWORK_POLICY}: {error}"))?;
        outcome = grauwolf_k8s::Outcome::Updated;
    }
    Ok(outcome)
}
