//! The users file of an agent (F11.12, ADR-0136): the ConfigMap `ahornblatt-users` with the hashes of
//! the user tokens (`{"<user>": "sha256:<hex>"}`, never a token), mounted like the callers and
//! watched by the service. The pure part; `agent user` (cluster-setup) writes it.

use std::collections::BTreeMap;

use ahornblatt_k8s::{Cluster, kinds};
use serde_json::{Value, json};

use crate::names::{MANAGED_BY, MANAGER};

/// The ConfigMap with the users.
pub const USERS_MAP: &str = "ahornblatt-users";
pub const USERS_KEY: &str = "users.json";
/// Where the ConfigMap is mounted: a directory, never `subPath` (only a directory sees the
/// `..data` swap that makes the service read the file again).
pub const USERS_DIR: &str = "/etc/ahornblatt/users";

/// User to `sha256:<hex>` of the user's token.
pub type Users = BTreeMap<String, String>;

pub fn users_text(users: &Users) -> String {
    let mut text = serde_json::to_string_pretty(users).unwrap_or_else(|_| "{}".to_owned());
    text.push('\n');
    text
}

pub fn users_object(namespace: &str, users: &Users) -> Value {
    json!({"apiVersion": "v1", "kind": "ConfigMap",
        "metadata": {"name": USERS_MAP, "namespace": namespace, "labels": {MANAGED_BY: MANAGER}},
        "data": {USERS_KEY: users_text(users)}})
}

/// The mapping of the file's text: a JSON object of user to `sha256:<hex>`.
pub fn parse_users(text: &str) -> Result<Users, String> {
    let value: Value =
        serde_json::from_str(text).map_err(|error| format!("is not valid JSON: {error}"))?;
    let object = value
        .as_object()
        .ok_or("is not a JSON object (user to sha256:<hex>)")?;
    object
        .iter()
        .map(|(user, hash)| {
            hash.as_str()
                .map(|hash| (user.clone(), hash.to_owned()))
                .ok_or_else(|| format!("maps {user} to something that is not a hash"))
        })
        .collect()
}

/// Gather: the users in `namespace`; `None` if there is no ConfigMap, an error if it does not parse.
pub async fn read_users(cluster: &Cluster, namespace: &str) -> Result<Option<Users>, String> {
    let Some(object) = cluster
        .get(&kinds::CONFIG_MAP, Some(namespace), USERS_MAP)
        .await
        .map_err(|error| format!("ConfigMap {namespace}/{USERS_MAP}: {error}"))?
    else {
        return Ok(None);
    };
    let text = object["data"][USERS_KEY]
        .as_str()
        .ok_or_else(|| format!("ConfigMap {namespace}/{USERS_MAP} has no key {USERS_KEY}"))?;
    parse_users(text)
        .map(Some)
        .map_err(|error| format!("ConfigMap {namespace}/{USERS_MAP}, {USERS_KEY} {error}"))
}
