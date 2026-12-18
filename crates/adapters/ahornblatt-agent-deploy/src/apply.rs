//! Applies the objects of [`crate::render`] to a cluster (ADR-0128 addendum H11, step 4): in the
//! order they are rendered, each reported as created, updated or unchanged. Used by
//! `ahornblatt-k8-ops agent deploy` and by the studio's Deploy, so both make the same changes.
//!
//! The rules, all moved here from `agent deploy`:
//! - `ahornblatt-callers` is only ever in the result of `render` when it is missing, so applying it
//!   never replaces the callers `agent allow` wrote;
//! - a Deployment that switches from `RollingUpdate` to `Recreate` loses the defaulted
//!   `rollingUpdate` parameters first (a merge patch), otherwise the API server refuses the apply;
//! - a NetworkPolicy whose spec was edited by hand is put back although its hash annotation still
//!   matches;
//! - what the objects leave out but an earlier deploy made is deleted: the ConfigMap
//!   `ahornblatt-agent` (no tree), the ConfigMap `ahornblatt-worker` (no worker harness), the Ingress (no host) and the NetworkPolicy `ahornblatt-egress`
//!   (no egress policy), each reported as `Deleted` only if it existed.

use ahornblatt_k8s::{Cluster, Kind, Outcome, kinds};
use serde_json::{Value, json};

use crate::agent_files::AGENT_MAP;
use crate::egress::EGRESS_POLICY;
use crate::worker::WORKER_MAP;

/// What applying one object did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApplyOutcome {
    Created,
    Updated,
    Unchanged,
    Deleted,
}

impl ApplyOutcome {
    pub fn word(self) -> &'static str {
        match self {
            ApplyOutcome::Created => "created",
            ApplyOutcome::Updated => "updated",
            ApplyOutcome::Unchanged => "unchanged",
            ApplyOutcome::Deleted => "deleted",
        }
    }
}

impl From<Outcome> for ApplyOutcome {
    fn from(outcome: Outcome) -> Self {
        match outcome {
            Outcome::Created => ApplyOutcome::Created,
            Outcome::Updated => ApplyOutcome::Updated,
            Outcome::Unchanged => ApplyOutcome::Unchanged,
        }
    }
}

/// One object that was applied (or deleted).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Applied {
    pub kind: String,
    pub name: String,
    pub outcome: ApplyOutcome,
}

fn kind_of(kind: &str) -> Option<Kind> {
    Some(match kind {
        "ServiceAccount" => kinds::SERVICE_ACCOUNT,
        "ConfigMap" => kinds::CONFIG_MAP,
        "PersistentVolumeClaim" => kinds::PERSISTENT_VOLUME_CLAIM,
        "Deployment" => kinds::DEPLOYMENT,
        "Service" => kinds::SERVICE,
        "Ingress" => kinds::INGRESS,
        "NetworkPolicy" => kinds::NETWORK_POLICY,
        _ => return None,
    })
}

fn name_of(object: &Value) -> &str {
    object["metadata"]["name"].as_str().unwrap_or("")
}

/// Applies `objects` in order; `on_applied` hears of each one right after it was done. Objects
/// named in `skip` (`(kind, name)`) are left to the caller (the service account and the
/// configuration of `agent deploy`, which it writes earlier). Returns what was done; stops at the
/// first failure with a message `<Kind> <name>: <error>`.
pub async fn apply(
    cluster: &Cluster,
    namespace: &str,
    agent: &str,
    objects: &[Value],
    skip: &[(&str, &str)],
    on_applied: &mut impl FnMut(&Applied),
) -> Result<Vec<Applied>, String> {
    let mut done = Vec::new();
    let mut report = |applied: Applied, done: &mut Vec<Applied>| {
        on_applied(&applied);
        done.push(applied);
    };
    for object in objects {
        let kind_name = object["kind"].as_str().unwrap_or("");
        let name = name_of(object);
        if skip.contains(&(kind_name, name)) {
            continue;
        }
        let kind = kind_of(kind_name)
            .ok_or_else(|| format!("cannot apply an object of kind {kind_name}"))?;
        let fail = |error: ahornblatt_k8s::K8sError| format!("{kind_name} {name}: {error}");
        if kind_name == "Deployment" {
            drop_rolling_update_for_recreate(cluster, namespace, name, object).await?;
        }
        let mut outcome = ApplyOutcome::from(
            cluster
                .ensure(&kind, Some(namespace), object)
                .await
                .map_err(fail)?,
        );
        // `ensure` trusts its hash annotation, which survives an edit by hand: the rules of a
        // policy matter too much to leave a deviation in place.
        if kind_name == "NetworkPolicy"
            && outcome == ApplyOutcome::Unchanged
            && cluster
                .get(&kind, Some(namespace), name)
                .await
                .map_err(fail)?
                .is_some_and(|existing| existing["spec"] != object["spec"])
        {
            cluster
                .patch(
                    &kind,
                    Some(namespace),
                    name,
                    &json!({"spec": object["spec"]}),
                )
                .await
                .map_err(fail)?;
            outcome = ApplyOutcome::Updated;
        }
        report(
            Applied {
                kind: kind_name.to_owned(),
                name: name.to_owned(),
                outcome,
            },
            &mut done,
        );
    }
    let left_out = |kind: &str, name: &str| {
        !objects
            .iter()
            .any(|object| object["kind"] == kind && name_of(object) == name)
    };
    for (kind_name, kind, name) in [
        ("ConfigMap", kinds::CONFIG_MAP, AGENT_MAP),
        ("ConfigMap", kinds::CONFIG_MAP, WORKER_MAP),
        ("Ingress", kinds::INGRESS, agent),
        ("NetworkPolicy", kinds::NETWORK_POLICY, EGRESS_POLICY),
    ] {
        if skip.contains(&(kind_name, name)) || !left_out(kind_name, name) {
            continue;
        }
        if cluster
            .delete(&kind, Some(namespace), name)
            .await
            .map_err(|error| format!("{kind_name} {name}: {error}"))?
        {
            report(
                Applied {
                    kind: kind_name.to_owned(),
                    name: name.to_owned(),
                    outcome: ApplyOutcome::Deleted,
                },
                &mut done,
            );
        }
    }
    Ok(done)
}

/// Switching a Deployment from `RollingUpdate` to `Recreate` by server-side apply is refused by
/// the API server: the `rollingUpdate` parameters it defaulted stay, and `Recreate` may not
/// carry them. They are removed first, with a merge patch that also sets the type; the apply that
/// follows then finds nothing in its way. Nothing happens for a new Deployment or when the type
/// is not changing to `Recreate`.
async fn drop_rolling_update_for_recreate(
    cluster: &Cluster,
    namespace: &str,
    agent: &str,
    desired: &Value,
) -> Result<(), String> {
    if desired["spec"]["strategy"]["type"] != "Recreate" {
        return Ok(());
    }
    let existing = cluster
        .get(&kinds::DEPLOYMENT, Some(namespace), agent)
        .await
        .map_err(|error| format!("Deployment {agent}: {error}"))?;
    if existing.is_some_and(|found| found["spec"]["strategy"].get("rollingUpdate").is_some()) {
        cluster
            .patch(
                &kinds::DEPLOYMENT,
                Some(namespace),
                agent,
                &json!({"spec": {"strategy": {"type": "Recreate", "rollingUpdate": null}}}),
            )
            .await
            .map_err(|error| format!("Deployment {agent}: {error}"))?;
    }
    Ok(())
}
