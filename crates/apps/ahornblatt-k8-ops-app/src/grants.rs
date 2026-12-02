//! The automatic call grants of `agent deploy --harness` and `agent add --harness` (ADR-0128 H13,
//! stage 2): the work is in `ahornblatt_cluster_setup::grants`, this prints the lines. A failure is
//! reported and never undoes what was done before it.

use std::path::Path;

use ahornblatt_cluster_setup::grants::{Grant, admit_callers, grant_callees};

use crate::io::Io;
use crate::services::Services;

fn print(io: &mut Io<'_>, agent: &str, grants: &[Grant]) {
    if grants.is_empty() {
        return;
    }
    io.line(&format!(
        "call grants of agent {agent} (harness: references):"
    ));
    for grant in grants {
        io.line(&format!("  {}", grant.line));
    }
}

/// After the objects of the caller are applied: admits it at the targets it references and
/// withdraws the grants of references that are gone, then admits the callers that reference this
/// agent (it may be a target that was not deployed before).
pub async fn after_deploy(services: &Services, io: &mut Io<'_>, agent: &str, harness_file: &Path) {
    let (cluster, settings) = (&services.cluster, &services.settings);
    let mut grants = Vec::new();
    let mut failures = Vec::new();
    match grant_callees(cluster, settings, harness_file, &mut |_| {}).await {
        Ok(done) => grants.extend(done),
        Err(error) => failures.push(error),
    }
    match admit_callers(cluster, settings, harness_file, &mut |_| {}).await {
        Ok(done) => grants.extend(done),
        Err(error) => failures.push(error),
    }
    print(io, agent, &grants);
    for failure in failures {
        io.error(&format!(
            "call grants of agent {agent} failed (the deploy stays in place): {failure}"
        ));
    }
}

/// After `agent add --harness`: admits the callers that reference the agent.
pub async fn after_add(services: &Services, io: &mut Io<'_>, agent: &str, harness_file: &Path) {
    match admit_callers(
        &services.cluster,
        &services.settings,
        harness_file,
        &mut |_| {},
    )
    .await
    {
        Ok(grants) => print(io, agent, &grants),
        Err(error) => io.error(&format!(
            "call grants of agent {agent} failed (the agent stays prepared): {error}"
        )),
    }
}
