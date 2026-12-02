//! The caller mapping and the NetworkPolicy of the mTLS port (ADR-0109 Q7-Q9): the pure part.

use std::collections::{BTreeMap, BTreeSet};

use ahornblatt_k8s::{Cluster, kinds};
use serde_json::{Value, json};

use crate::names::{AGENT_LABEL, MANAGED_BY, MANAGER};

/// The ConfigMap with the caller mapping.
pub const CALLERS_MAP: &str = "ahornblatt-callers";
pub const CALLERS_KEY: &str = "callers.json";
/// Where the ConfigMap is mounted (a directory, never `subPath`: only a directory sees the
/// `..data` swap that makes the service read the file again).
pub const CALLERS_DIR: &str = "/etc/ahornblatt/callers";
pub const NETWORK_POLICY: &str = "ahornblatt-mtls-callers";
pub const DEFAULT_PORT: u16 = 8080;
pub const DEFAULT_MTLS_PORT: u16 = 8443;
pub const NAMESPACE_NAME_LABEL: &str = "kubernetes.io/metadata.name";

/// SPIFFE ID (or `…/*` prefix) to user.
pub type Callers = BTreeMap<String, String>;

pub fn callers_text(callers: &Callers) -> String {
    let mut text = serde_json::to_string_pretty(callers).unwrap_or_else(|_| "{}".to_owned());
    text.push('\n');
    text
}

pub fn callers_object(namespace: &str, callers: &Callers) -> Value {
    json!({"apiVersion": "v1", "kind": "ConfigMap",
        "metadata": {"name": CALLERS_MAP, "namespace": namespace, "labels": {MANAGED_BY: MANAGER}},
        "data": {CALLERS_KEY: callers_text(callers)}})
}

/// The mapping of the file's text: a JSON object of text to text.
pub fn parse_callers(text: &str) -> Result<Callers, String> {
    let value: Value =
        serde_json::from_str(text).map_err(|error| format!("is not valid JSON: {error}"))?;
    let object = value
        .as_object()
        .ok_or("is not a JSON object (SPIFFE ID to user)")?;
    object
        .iter()
        .map(|(id, user)| {
            user.as_str()
                .map(|user| (id.clone(), user.to_owned()))
                .ok_or_else(|| format!("maps {id} to something that is not a user name"))
        })
        .collect()
}

/// The namespace a SPIFFE ID (or `…/*` prefix) names: `spiffe://<domain>/ns/<namespace>/…`.
pub fn namespace_of_id(id: &str) -> Option<&str> {
    let path = id.strip_prefix("spiffe://")?.split_once('/')?.1;
    let mut parts = path.split('/');
    (parts.next()? == "ns")
        .then(|| parts.next())
        .flatten()
        .filter(|namespace| !namespace.is_empty() && *namespace != "*")
}

/// The namespaces of the callers, sorted.
pub fn caller_namespaces(callers: &Callers) -> BTreeSet<String> {
    callers
        .keys()
        .filter_map(|id| namespace_of_id(id))
        .map(str::to_owned)
        .collect()
}

/// The HTTP port stays open from anywhere (ingress, probes, people with tokens); the mTLS port is
/// open to the namespaces of the callers only. Without callers there is no rule for it: an ingress
/// rule without `from` would admit everybody, no rule admits nobody.
pub fn policy_object(
    agent: &str,
    namespace: &str,
    http_port: u16,
    mtls_port: u16,
    callers: &Callers,
) -> Value {
    let mut ingress = vec![json!({"ports": [{"protocol": "TCP", "port": http_port}]})];
    let namespaces = caller_namespaces(callers);
    if !namespaces.is_empty() {
        let from: Vec<Value> = namespaces
            .iter()
            .map(|name| json!({"namespaceSelector": {"matchLabels": {NAMESPACE_NAME_LABEL: name}}}))
            .collect();
        ingress.push(json!({"from": from, "ports": [{"protocol": "TCP", "port": mtls_port}]}));
    }
    json!({"apiVersion": "networking.k8s.io/v1", "kind": "NetworkPolicy",
        "metadata": {"name": NETWORK_POLICY, "namespace": namespace,
            "labels": {MANAGED_BY: MANAGER, AGENT_LABEL: agent}},
        "spec": {"podSelector": {"matchLabels": {AGENT_LABEL: agent}},
            "policyTypes": ["Ingress"], "ingress": ingress}})
}

/// Gather: the mapping in `namespace`; `None` if there is no ConfigMap, an error if it does not parse.
pub async fn read_callers(cluster: &Cluster, namespace: &str) -> Result<Option<Callers>, String> {
    let Some(object) = cluster
        .get(&kinds::CONFIG_MAP, Some(namespace), CALLERS_MAP)
        .await
        .map_err(|error| format!("ConfigMap {namespace}/{CALLERS_MAP}: {error}"))?
    else {
        return Ok(None);
    };
    let text = object["data"][CALLERS_KEY]
        .as_str()
        .ok_or_else(|| format!("ConfigMap {namespace}/{CALLERS_MAP} has no key {CALLERS_KEY}"))?;
    parse_callers(text)
        .map(Some)
        .map_err(|error| format!("ConfigMap {namespace}/{CALLERS_MAP}, {CALLERS_KEY} {error}"))
}
