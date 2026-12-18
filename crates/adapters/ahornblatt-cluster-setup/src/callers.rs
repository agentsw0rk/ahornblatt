//! The read side of `agent allow | deny | callers` (ADR-0109 Q7-Q9): who may call an agent and
//! whether its NetworkPolicy fits. The writes stay in `ahornblatt-k8-ops`.

use std::collections::BTreeSet;

use ahornblatt_k8s::{Cluster, kinds};
use serde_json::{Value, json};

pub use ahornblatt_agent_deploy::callers::*;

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

/// The annotation of `ahornblatt-callers` that marks the entries made automatically (ADR-0128 H13
/// stage 2): a JSON object of SPIFFE ID to `harness <caller harness path>`. `callers.json` stays
/// the plain mapping the service reads; an entry without a mark was made by hand with
/// `agent allow` and is never withdrawn automatically.
pub const GRANTED_BY: &str = "ahornblatt.io/granted-by";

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
) -> Result<ahornblatt_k8s::Outcome, String> {
    let marks: Marks = marks
        .iter()
        .filter(|(id, _)| callers.contains_key(*id))
        .map(|(id, mark)| (id.clone(), mark.clone()))
        .collect();
    let fail =
        |error: ahornblatt_k8s::K8sError| format!("ConfigMap {namespace}/{CALLERS_MAP}: {error}");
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

/// Writes the mapping after a person's change: the marks of the entries in `by_hand` go, the
/// others stay.
async fn write_by_hand(
    cluster: &Cluster,
    namespace: &str,
    callers: &Callers,
    by_hand: &[&str],
) -> Result<ahornblatt_k8s::Outcome, String> {
    let mut marks = read_marks(cluster, namespace).await?;
    marks.retain(|id, _| !by_hand.contains(&id.as_str()));
    write_callers(cluster, namespace, callers, &marks).await
}

fn outcome_word(outcome: ahornblatt_k8s::Outcome) -> &'static str {
    match outcome {
        ahornblatt_k8s::Outcome::Created => "created",
        ahornblatt_k8s::Outcome::Updated => "updated",
        ahornblatt_k8s::Outcome::Unchanged => "unchanged",
    }
}

/// The lines of the mapping and of the policy after a change of `callers`.
async fn written_lines(
    cluster: &Cluster,
    agent: &str,
    namespace: &str,
    callers: &Callers,
    by_hand: &[&str],
    on_line: &mut impl FnMut(&str),
) -> Result<(), String> {
    let outcome = write_by_hand(cluster, namespace, callers, by_hand).await?;
    on_line(&format!(
        "ConfigMap {namespace}/{CALLERS_MAP}: {}",
        outcome_word(outcome)
    ));
    let (http, mtls) = ports_of(cluster, namespace, agent).await;
    let outcome = ensure_policy(cluster, agent, namespace, callers, (http, mtls)).await?;
    on_line(&format!(
        "NetworkPolicy {namespace}/{NETWORK_POLICY} (port {mtls} from {}; port {http} from anywhere): {}",
        describe_namespaces(callers),
        outcome_word(outcome)
    ));
    Ok(())
}

/// Adds `id` as `user` to the callers of `agent` (namespace `namespace`) and makes its
/// NetworkPolicy fit – for workloads that are not agents, such as schedules.
pub async fn admit(
    cluster: &Cluster,
    agent: &str,
    namespace: &str,
    id: &str,
    user: &str,
    on_line: &mut impl FnMut(&str),
) -> Result<(), String> {
    let mut callers = read_callers(cluster, namespace).await?.unwrap_or_default();
    let entry = match callers.insert(id.to_owned(), user.to_owned()) {
        None => "created",
        Some(old) if old != user => "updated",
        Some(_) => "unchanged",
    };
    on_line(&format!(
        "agent {agent} (namespace {namespace}) allows {id} as user {user}: {entry}"
    ));
    written_lines(cluster, agent, namespace, &callers, &[id], on_line).await
}

/// Removes `id` from the callers of `agent`, if it is there, and makes the NetworkPolicy fit.
pub async fn release(
    cluster: &Cluster,
    agent: &str,
    namespace: &str,
    id: &str,
    on_line: &mut impl FnMut(&str),
) -> Result<(), String> {
    let Some(mut callers) = read_callers(cluster, namespace).await? else {
        return Ok(());
    };
    if callers.remove(id).is_none() {
        on_line(&format!(
            "agent {agent} does not list {id} as a caller: unchanged"
        ));
        return Ok(());
    }
    on_line(&format!(
        "agent {agent} (namespace {namespace}) no longer allows {id}: removed"
    ));
    written_lines(cluster, agent, namespace, &callers, &[], on_line).await
}

/// Makes the NetworkPolicy of `agent` fit `callers` and the ports of its pod (`http`, `mtls`).
pub async fn ensure_policy(
    cluster: &Cluster,
    agent: &str,
    namespace: &str,
    callers: &Callers,
    (http, mtls): (u16, u16),
) -> Result<ahornblatt_k8s::Outcome, String> {
    let desired = policy_object(agent, namespace, http, mtls, callers);
    let mut outcome = cluster
        .ensure(&kinds::NETWORK_POLICY, Some(namespace), &desired)
        .await
        .map_err(|error| format!("NetworkPolicy {NETWORK_POLICY}: {error}"))?;
    // `ensure` trusts its hash annotation, which survives an edit by hand: the rules of a policy
    // matter too much to leave a deviation in place.
    if outcome == ahornblatt_k8s::Outcome::Unchanged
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
        outcome = ahornblatt_k8s::Outcome::Updated;
    }
    Ok(outcome)
}

/// What `agent allow` or `agent deny` did (also for the studio's manual call grants, F14.38):
/// the target's namespace, the SPIFFE IDs concerned, whether anything changed and the lines the CLI
/// prints.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub namespace: String,
    pub ids: Vec<String>,
    pub changed: bool,
    pub lines: Vec<String>,
}

fn word(outcome: ahornblatt_k8s::Outcome) -> &'static str {
    match outcome {
        ahornblatt_k8s::Outcome::Created => "created",
        ahornblatt_k8s::Outcome::Updated => "updated",
        ahornblatt_k8s::Outcome::Unchanged => "unchanged",
    }
}

async fn existing_agent(cluster: &Cluster, name: &str) -> Result<String, String> {
    crate::agent::validate_name(name)?;
    crate::agent::find_namespace(cluster, name)
        .await?
        .ok_or_else(|| {
            format!("agent {name} not found (create it with `ahornblatt-k8-ops agent add {name}`)")
        })
}

fn validate_user(user: &str) -> Result<(), String> {
    if user.is_empty() || user.chars().any(|c| c.is_whitespace() || c.is_control()) {
        Err(format!(
            "'{user}' is not a user name: it must not be empty or contain whitespace"
        ))
    } else {
        Ok(())
    }
}

/// Writes the mapping and the policy after a change by hand and reports both as the CLI does. The
/// marks of automatic grants stay except those of the entries in `by_hand`: an entry written or
/// confirmed by a person is never withdrawn automatically.
async fn store(
    cluster: &Cluster,
    target: &str,
    namespace: &str,
    callers: &Callers,
    by_hand: &[&str],
    lines: &mut Vec<String>,
) -> Result<(), String> {
    let mut marks = read_marks(cluster, namespace).await?;
    marks.retain(|id, _| !by_hand.contains(&id.as_str()));
    let outcome = write_callers(cluster, namespace, callers, &marks).await?;
    lines.push(format!(
        "ConfigMap {namespace}/{CALLERS_MAP}: {}",
        word(outcome)
    ));
    let (http, mtls) = ports_of(cluster, namespace, target).await;
    let outcome = ensure_policy(cluster, target, namespace, callers, (http, mtls)).await?;
    lines.push(format!(
        "NetworkPolicy {namespace}/{NETWORK_POLICY} (port {mtls} from {}; port {http} from anywhere): {}",
        describe_namespaces(callers),
        word(outcome)
    ));
    Ok(())
}

/// `agent allow <target> --from <caller> [--as <user>]`: the caller's SPIFFE ID goes into the
/// target's `ahornblatt-callers` (user: `user`, default the caller's name) and its namespace into
/// the target's NetworkPolicy. An entry that an automatic grant (`harness:` reference) made loses
/// its mark: it was confirmed by hand and is never withdrawn automatically.
pub async fn allow_caller(
    services: &crate::Services,
    target: &str,
    caller: &str,
    user: Option<String>,
) -> Result<Change, String> {
    let cluster = &services.cluster;
    // Refuse before anything is written.
    let namespace = existing_agent(cluster, target).await?;
    let caller_ns = existing_agent(cluster, caller).await?;
    let user = user.unwrap_or_else(|| caller.to_owned());
    validate_user(&user)?;
    let domain = crate::spire::trust_domain(cluster, &services.settings).await?;
    let id = crate::spire::spiffe_id(&domain, &caller_ns, caller);
    let mut callers = read_callers(cluster, &namespace).await?.unwrap_or_default();
    let entry = match callers.insert(id.clone(), user.clone()) {
        None => "created",
        Some(old) if old != user => "updated",
        Some(_) => "unchanged",
    };
    let mut lines = vec![format!(
        "agent {target} (namespace {namespace}) allows {id} as user {user}: {entry}"
    )];
    store(
        cluster,
        target,
        &namespace,
        &callers,
        &[id.as_str()],
        &mut lines,
    )
    .await?;
    Ok(Change {
        namespace,
        ids: vec![id],
        changed: entry != "unchanged",
        lines,
    })
}

/// `agent deny <target> --from <caller>`: the caller's entry goes out of the target's
/// `ahornblatt-callers` and its namespace out of the NetworkPolicy. The caller's ID if the agent
/// exists; one that was removed leaves entries that end in its name.
pub async fn deny_caller(
    services: &crate::Services,
    target: &str,
    caller: &str,
) -> Result<Change, String> {
    let cluster = &services.cluster;
    let namespace = existing_agent(cluster, target).await?;
    crate::agent::validate_name(caller)?;
    let Some(callers) = read_callers(cluster, &namespace).await? else {
        return Ok(no_callers(target, namespace));
    };
    let ids: Vec<String> = match crate::agent::find_namespace(cluster, caller).await? {
        Some(caller_ns) => {
            let domain = crate::spire::trust_domain(cluster, &services.settings).await?;
            vec![crate::spire::spiffe_id(&domain, &caller_ns, caller)]
        }
        None => callers
            .keys()
            .filter(|id| id.rsplit_once("/sa/").is_some_and(|(_, sa)| sa == caller))
            .cloned()
            .collect(),
    };
    remove_entries(cluster, target, namespace, callers, ids, caller).await
}

/// Like [`deny_caller`] for the entry with exactly this SPIFFE ID (a caller whose agent is gone
/// has no name to give).
pub async fn deny_caller_id(
    services: &crate::Services,
    target: &str,
    id: &str,
) -> Result<Change, String> {
    let cluster = &services.cluster;
    let namespace = existing_agent(cluster, target).await?;
    let Some(callers) = read_callers(cluster, &namespace).await? else {
        return Ok(no_callers(target, namespace));
    };
    remove_entries(cluster, target, namespace, callers, vec![id.to_owned()], id).await
}

fn no_callers(target: &str, namespace: String) -> Change {
    Change {
        lines: vec![format!(
            "agent {target} (namespace {namespace}) has no callers: unchanged"
        )],
        namespace,
        ids: Vec::new(),
        changed: false,
    }
}

async fn remove_entries(
    cluster: &Cluster,
    target: &str,
    namespace: String,
    mut callers: Callers,
    ids: Vec<String>,
    named: &str,
) -> Result<Change, String> {
    let mut lines = Vec::new();
    let mut removed = Vec::new();
    for id in &ids {
        if callers.remove(id).is_some() {
            lines.push(format!(
                "agent {target} (namespace {namespace}) no longer allows {id}: removed"
            ));
            removed.push(id.clone());
        }
    }
    if removed.is_empty() {
        lines.push(format!(
            "agent {target} (namespace {namespace}) does not allow {named}: unchanged"
        ));
    }
    store(cluster, target, &namespace, &callers, &[], &mut lines).await?;
    Ok(Change {
        namespace,
        changed: !removed.is_empty(),
        ids: removed,
        lines,
    })
}
