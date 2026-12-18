//! `schedule apply --harness` (ADR-0148): the CronJobs of a harness in namespace `schedules` are
//! made to match its `schedules`. A CronJob of a harness carries the label
//! `ahornblatt.io/harness=<agent>`; only those are changed and removed.

use std::path::Path;

use ahornblatt_agent_deploy::gather::find_agent_namespace;
use ahornblatt_agent_deploy::owner::check_owner;
use ahornblatt_cluster_setup::schedules;
pub use ahornblatt_cluster_setup::schedules::check;
use ahornblatt_spec::Harness;

use crate::io::Io;
use crate::services::Services;

/// Makes the CronJobs of the harness of `agent` match its file; [`check`] first.
pub async fn reconcile(
    services: &Services,
    io: &mut Io<'_>,
    agent: &str,
    harness: &Harness,
    image: Option<&str>,
    pull_secret: Option<&str>,
) -> Result<(), String> {
    let written = schedules::reconcile(
        &services.cluster,
        &services.settings,
        agent,
        harness,
        image,
        pull_secret,
        &mut |line| io.line(line),
    )
    .await?;
    for written in &written {
        crate::schedule::hint(&services.cluster, io, written).await;
    }
    Ok(())
}

/// `schedule apply`: reads the harness file and makes the cluster's schedules match it.
pub async fn apply(
    services: &Services,
    io: &mut Io<'_>,
    file: &Path,
    image: Option<&str>,
    pull_secret: Option<&str>,
) -> Result<(), String> {
    let harness = crate::harness::read(file)?;
    let placement = crate::harness::place(file, &harness)?;
    let agent = placement.identity.name;
    if let Some((namespace, current)) = find_agent_namespace(&services.cluster, &agent).await? {
        check_owner(current.as_deref(), placement.owner.as_deref(), false)
            .map_err(|refused| refused.message(&agent, &namespace))?;
    }
    check(&services.cluster, &agent, &harness, image, "--image").await?;
    reconcile(services, io, &agent, &harness, image, pull_secret).await
}
