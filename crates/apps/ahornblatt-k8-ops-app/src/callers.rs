//! `agent allow | deny | callers`: which agents may call an agent over the mTLS port (ADR-0109
//! Q7-Q9). The callers are the ConfigMap `ahornblatt-callers` (key `callers.json`, SPIFFE ID to user)
//! in the target's namespace, mounted into the pod as a directory so that the service reads it again
//! when it changes; the NetworkPolicy `ahornblatt-mtls-callers` lets only the namespaces of the
//! callers reach the mTLS port.

use ahornblatt_k8s::Cluster;
use serde_json::{Value, json};

use crate::agent;
use crate::io::Io;
use crate::services::Services;
pub use ahornblatt_cluster_setup::callers::*;

async fn existing_agent(cluster: &Cluster, name: &str) -> Result<String, String> {
    agent::validate_name(name)?;
    agent::find_namespace(cluster, name).await?.ok_or_else(|| {
        format!("agent {name} not found (create it with `ahornblatt-k8-ops agent add {name}`)")
    })
}

pub async fn allow(
    services: &Services,
    io: &mut Io<'_>,
    target: &str,
    caller: &str,
    user: Option<String>,
) -> Result<(), String> {
    let change = allow_caller(services, target, caller, user).await?;
    change.lines.iter().for_each(|line| io.line(line));
    Ok(())
}

pub async fn deny(
    services: &Services,
    io: &mut Io<'_>,
    target: &str,
    caller: &str,
) -> Result<(), String> {
    let change = deny_caller(services, target, caller).await?;
    change.lines.iter().for_each(|line| io.line(line));
    Ok(())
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
    let marks = read_marks(cluster, &target_ns).await?;
    let rows: Vec<Value> = callers
        .iter()
        .map(|(id, user)| {
            let namespace = namespace_of_id(id);
            let name = id.rsplit_once("/sa/").map(|(_, sa)| sa).filter(|sa| {
                known
                    .iter()
                    .any(|(a, ns)| a == sa && Some(ns.as_str()) == namespace)
            });
            let mut row = json!({"id": id, "user": user, "agent": name,
                "network_policy": namespace.is_some_and(|ns| admitted.contains(ns))});
            // Only entries made automatically (ADR-0128 H13) say so.
            if let Some(mark) = marks.get(id) {
                row["granted_by"] = json!(mark);
            }
            row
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
            "agent {target} (namespace {target_ns}): no callers (ConfigMap {CALLERS_MAP} not made yet; `ahornblatt-k8-ops agent allow {target} --from <agent>`)"
        ));
    } else {
        io.line(&format!(
            "agent {target} (namespace {target_ns}): {} caller(s)",
            rows.len()
        ));
    }
    for row in &rows {
        io.line(&format!(
            "  {}  user {}  {}  network policy: {}{}",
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
            },
            row["granted_by"]
                .as_str()
                .map(|mark| format!("  granted automatically by {mark}"))
                .unwrap_or_default()
        ));
    }
    io.line(&format!(
        "NetworkPolicy {target_ns}/{NETWORK_POLICY}: {}",
        state.word()
    ));
    Ok(())
}
