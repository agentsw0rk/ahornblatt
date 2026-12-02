//! `agent deploy --egress`: the NetworkPolicy `ahornblatt-egress` derived from the agent's spec
//! (ADR-0110 stage 6). The derivation and the policy itself live in
//! `ahornblatt_agent_deploy::egress` (re-exported here); this module writes the result to the
//! cluster and says what it did.

use ahornblatt_k8s::{Cluster, kinds};
use serde_json::json;

pub use ahornblatt_agent_deploy::egress::*;

/// Makes the policy in the cluster the one of `plan` and says what it does.
pub async fn sync(
    cluster: &Cluster,
    io: &mut crate::io::Io<'_>,
    namespace: &str,
    plan: &Plan,
) -> Result<(), String> {
    let fail = |error: ahornblatt_k8s::K8sError| format!("NetworkPolicy {EGRESS_POLICY}: {error}");
    let mut outcome = cluster
        .ensure(&kinds::NETWORK_POLICY, Some(namespace), &plan.policy)
        .await
        .map_err(fail)?;
    // `ensure` trusts its hash annotation, which survives an edit by hand: the rules of a policy
    // matter too much to leave a deviation in place.
    if outcome == ahornblatt_k8s::Outcome::Unchanged
        && read(cluster, namespace)
            .await?
            .is_some_and(|existing| existing["spec"] != plan.policy["spec"])
    {
        cluster
            .patch(
                &kinds::NETWORK_POLICY,
                Some(namespace),
                EGRESS_POLICY,
                &json!({"spec": plan.policy["spec"]}),
            )
            .await
            .map_err(fail)?;
        outcome = ahornblatt_k8s::Outcome::Updated;
    }
    io.line(&applied_line(namespace, plan, crate::report::k8s(outcome)));
    report_plan(io, plan);
    Ok(())
}

/// The line about the applied policy.
pub fn applied_line(namespace: &str, plan: &Plan, outcome: &str) -> String {
    format!(
        "NetworkPolicy {namespace}/{EGRESS_POLICY} ({} destinations, {} only port-restricted): {outcome}",
        plan.destinations,
        plan.port_only.len(),
    )
}

/// The notes and warnings of the plan.
pub fn report_plan(io: &mut crate::io::Io<'_>, plan: &Plan) {
    for note in &plan.notes {
        io.line(&format!("note: {note}"));
    }
    for warning in &plan.warnings {
        io.error(&format!("warning: {warning}"));
    }
    if !plan.port_only.is_empty() {
        io.error(&format!(
            "warning: egress: {} external destination(s) can only be restricted by port, not by name (NetworkPolicies match addresses): {}; `--egress-strict` leaves them out",
            plan.port_only.len(),
            plan.port_only.join(", ")
        ));
    }
    if !plan.blocked.is_empty() {
        io.line(&format!(
            "note: egress strict: not allowed, so blocked: {}",
            plan.blocked.join(", ")
        ));
    }
}
