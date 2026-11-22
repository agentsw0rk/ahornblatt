//! `agent allow | deny | callers`: which agents may call an agent over the mTLS port (ADR-0109
//! Q7-Q9). The callers are the ConfigMap `grauwolf-callers` (key `callers.json`, SPIFFE ID to user)
//! in the target's namespace, mounted into the pod as a directory so that the service reads it again
//! when it changes; the NetworkPolicy `grauwolf-mtls-callers` lets only the namespaces of the
//! callers reach the mTLS port.

use grauwolf_k8s::{Cluster, kinds};
use serde_json::{Value, json};

use crate::agent;
use crate::io::Io;
use crate::report;
use crate::services::Services;
use crate::spire;
pub use grauwolf_cluster_setup::callers::*;

/// Writes the mapping; the outcome says whether anything changed.
async fn write_callers(
    cluster: &Cluster,
    namespace: &str,
    callers: &Callers,
) -> Result<grauwolf_k8s::Outcome, String> {
    cluster
        .ensure(
            &kinds::CONFIG_MAP,
            Some(namespace),
            &callers_object(namespace, callers),
        )
        .await
        .map_err(|error| format!("ConfigMap {namespace}/{CALLERS_MAP}: {error}"))
}

/// Makes the NetworkPolicy of `agent` fit `callers` and the ports of its pod.
pub async fn sync_policy(
    cluster: &Cluster,
    io: &mut Io<'_>,
    agent: &str,
    namespace: &str,
    callers: &Callers,
) -> Result<(), String> {
    let ports = ports_of(cluster, namespace, agent).await;
    sync_policy_with(cluster, io, agent, namespace, callers, ports).await
}

/// Like [`sync_policy`] for ports that are not in the cluster yet (`agent deploy`).
pub async fn sync_policy_with(
    cluster: &Cluster,
    io: &mut Io<'_>,
    agent: &str,
    namespace: &str,
    callers: &Callers,
    (http, mtls): (u16, u16),
) -> Result<(), String> {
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
    io.line(&format!(
        "NetworkPolicy {namespace}/{NETWORK_POLICY} (port {mtls} from {}; port {http} from anywhere): {}",
        describe_namespaces(callers),
        report::k8s(outcome)
    ));
    Ok(())
}

async fn existing_agent(cluster: &Cluster, name: &str) -> Result<String, String> {
    agent::validate_name(name)?;
    agent::find_namespace(cluster, name).await?.ok_or_else(|| {
        format!("agent {name} not found (create it with `grauwolf-k8-ops agent add {name}`)")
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

/// Adds `id` as `user` to the callers of `agent` (namespace `namespace`) and makes its
/// NetworkPolicy fit – for workloads that are not agents, such as schedules.
pub async fn admit(
    cluster: &Cluster,
    io: &mut Io<'_>,
    agent: &str,
    namespace: &str,
    id: &str,
    user: &str,
) -> Result<(), String> {
    let mut callers = read_callers(cluster, namespace).await?.unwrap_or_default();
    let entry = match callers.insert(id.to_owned(), user.to_owned()) {
        None => "created",
        Some(old) if old != user => "updated",
        Some(_) => "unchanged",
    };
    io.line(&format!(
        "agent {agent} (namespace {namespace}) allows {id} as user {user}: {entry}"
    ));
    let outcome = write_callers(cluster, namespace, &callers).await?;
    io.line(&format!(
        "ConfigMap {namespace}/{CALLERS_MAP}: {}",
        report::k8s(outcome)
    ));
    sync_policy(cluster, io, agent, namespace, &callers).await
}

/// Removes `id` from the callers of `agent`, if it is there, and makes the NetworkPolicy fit.
pub async fn release(
    cluster: &Cluster,
    io: &mut Io<'_>,
    agent: &str,
    namespace: &str,
    id: &str,
) -> Result<(), String> {
    let Some(mut callers) = read_callers(cluster, namespace).await? else {
        return Ok(());
    };
    if callers.remove(id).is_none() {
        io.line(&format!(
            "agent {agent} does not list {id} as a caller: unchanged"
        ));
        return Ok(());
    }
    io.line(&format!(
        "agent {agent} (namespace {namespace}) no longer allows {id}: removed"
    ));
    let outcome = write_callers(cluster, namespace, &callers).await?;
    io.line(&format!(
        "ConfigMap {namespace}/{CALLERS_MAP}: {}",
        report::k8s(outcome)
    ));
    sync_policy(cluster, io, agent, namespace, &callers).await
}

pub async fn allow(
    services: &Services,
    io: &mut Io<'_>,
    target: &str,
    caller: &str,
    user: Option<String>,
) -> Result<(), String> {
    let cluster = &services.cluster;
    // Refuse before anything is written.
    let target_ns = existing_agent(cluster, target).await?;
    let caller_ns = existing_agent(cluster, caller).await?;
    let user = user.unwrap_or_else(|| caller.to_owned());
    validate_user(&user)?;
    let domain = spire::trust_domain(cluster, &services.settings).await?;
    let id = spire::spiffe_id(&domain, &caller_ns, caller);
    let mut callers = read_callers(cluster, &target_ns).await?.unwrap_or_default();

    let entry = match callers.insert(id.clone(), user.clone()) {
        None => "created",
        Some(old) if old != user => "updated",
        Some(_) => "unchanged",
    };
    io.line(&format!(
        "agent {target} (namespace {target_ns}) allows {id} as user {user}: {entry}"
    ));
    let outcome = write_callers(cluster, &target_ns, &callers).await?;
    io.line(&format!(
        "ConfigMap {target_ns}/{CALLERS_MAP}: {}",
        report::k8s(outcome)
    ));
    sync_policy(cluster, io, target, &target_ns, &callers).await
}

pub async fn deny(
    services: &Services,
    io: &mut Io<'_>,
    target: &str,
    caller: &str,
) -> Result<(), String> {
    let cluster = &services.cluster;
    let target_ns = existing_agent(cluster, target).await?;
    agent::validate_name(caller)?;
    let Some(mut callers) = read_callers(cluster, &target_ns).await? else {
        io.line(&format!(
            "agent {target} (namespace {target_ns}) has no callers: unchanged"
        ));
        return Ok(());
    };
    // The caller's ID if it exists; one that was removed leaves entries that end in its name.
    let ids: Vec<String> = match agent::find_namespace(cluster, caller).await? {
        Some(caller_ns) => {
            let domain = spire::trust_domain(cluster, &services.settings).await?;
            vec![spire::spiffe_id(&domain, &caller_ns, caller)]
        }
        None => callers
            .keys()
            .filter(|id| id.rsplit_once("/sa/").is_some_and(|(_, sa)| sa == caller))
            .cloned()
            .collect(),
    };
    let mut removed = false;
    for id in &ids {
        if callers.remove(id).is_some() {
            removed = true;
            io.line(&format!(
                "agent {target} (namespace {target_ns}) no longer allows {id}: removed"
            ));
        }
    }
    if !removed {
        io.line(&format!(
            "agent {target} (namespace {target_ns}) does not allow {caller}: unchanged"
        ));
    }
    let outcome = write_callers(cluster, &target_ns, &callers).await?;
    io.line(&format!(
        "ConfigMap {target_ns}/{CALLERS_MAP}: {}",
        report::k8s(outcome)
    ));
    sync_policy(cluster, io, target, &target_ns, &callers).await
}

pub async fn list(
    services: &Services,
    io: &mut Io<'_>,
    target: &str,
    json: bool,
) -> Result<(), String> {
    let cluster = &services.cluster;
    let target_ns = existing_agent(cluster, target).await?;
    let callers = read_callers(cluster, &target_ns).await?;
    let present = callers.is_some();
    let callers = callers.unwrap_or_default();
    let (http, mtls) = ports_of(cluster, &target_ns, target).await;
    let expected = policy_object(target, &target_ns, http, mtls, &callers);
    let state = policy_state(cluster, &target_ns, &expected).await?;
    let admitted = policy_in_cluster(cluster, &target_ns)
        .await?
        .map(|policy| admitted_namespaces(&policy))
        .unwrap_or_default();
    let known = agent::agents(cluster).await?;
    let rows: Vec<Value> = callers
        .iter()
        .map(|(id, user)| {
            let namespace = namespace_of_id(id);
            let name = id.rsplit_once("/sa/").map(|(_, sa)| sa).filter(|sa| {
                known
                    .iter()
                    .any(|(a, ns)| a == sa && Some(ns.as_str()) == namespace)
            });
            json!({"id": id, "user": user, "agent": name,
                "network_policy": namespace.is_some_and(|ns| admitted.contains(ns))})
        })
        .collect();
    if json {
        io.line(
            &json!({"agent": target, "namespace": target_ns, "callers": rows,
                "network_policy": state.word()})
            .to_string(),
        );
        return Ok(());
    }
    if !present {
        io.line(&format!(
            "agent {target} (namespace {target_ns}): no callers (ConfigMap {CALLERS_MAP} not made yet; `grauwolf-k8-ops agent allow {target} --from <agent>`)"
        ));
    } else {
        io.line(&format!(
            "agent {target} (namespace {target_ns}): {} caller(s)",
            rows.len()
        ));
    }
    for row in &rows {
        io.line(&format!(
            "  {}  user {}  {}  network policy: {}",
            row["id"].as_str().unwrap_or(""),
            row["user"].as_str().unwrap_or(""),
            match row["agent"].as_str() {
                Some(name) => format!("agent {name}"),
                None => "no such agent".to_owned(),
            },
            if row["network_policy"] == true {
                "admitted"
            } else {
                "not admitted"
            }
        ));
    }
    io.line(&format!(
        "NetworkPolicy {target_ns}/{NETWORK_POLICY}: {}",
        state.word()
    ));
    Ok(())
}

/// The other agents that allow `removed` (`agent remove` cleans them up): `(agent, namespace)`.
pub async fn allowing(
    cluster: &Cluster,
    removed: &str,
    removed_ns: &str,
) -> Result<Vec<(String, String)>, String> {
    let suffix = format!("/ns/{removed_ns}/sa/{removed}");
    let mut found = Vec::new();
    for (name, namespace) in agent::agents(cluster).await? {
        if name != removed
            && let Some(callers) = read_callers(cluster, &namespace).await?
            && callers.keys().any(|id| id.ends_with(&suffix))
        {
            found.push((name, namespace));
        }
    }
    Ok(found)
}

/// Drops the entries of the removed agent from the callers of `agent` and fits its policy.
pub async fn forget(
    cluster: &Cluster,
    io: &mut Io<'_>,
    removed: (&str, &str),
    (agent, namespace): (&str, &str),
) -> Result<(), String> {
    let suffix = format!("/ns/{}/sa/{}", removed.1, removed.0);
    let Some(mut callers) = read_callers(cluster, namespace).await? else {
        return Ok(());
    };
    callers.retain(|id, _| !id.ends_with(&suffix));
    write_callers(cluster, namespace, &callers).await?;
    io.line(&format!(
        "ConfigMap {namespace}/{CALLERS_MAP}: {} removed from the callers of {agent}",
        removed.0
    ));
    sync_policy(cluster, io, agent, namespace, &callers).await
}
