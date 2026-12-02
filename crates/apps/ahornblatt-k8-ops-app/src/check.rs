//! `agent check`: the credentials check of ADR-0110 as a Job in the agent's namespace (the work is
//! in `ahornblatt_cluster_setup::credentials_check`; this prints it).

use ahornblatt_cluster_setup::credentials_check::{self, Verdict};

use crate::io::Io;
use crate::services::Services;

pub async fn run(
    services: &Services,
    io: &mut Io<'_>,
    agent: &str,
    image: &str,
    variables: Vec<String>,
    timeout: u64,
) -> Result<i32, String> {
    let job = credentials_check::prepare(services, agent, variables).await?;
    if let Some(hint) = crate::identity::hint_for(&services.cluster, &job.namespace, agent).await {
        io.error(&format!("hint: {hint}"));
    }
    io.line(&format!(
        "running Job {}/{} (check of {}, image {image})",
        job.namespace,
        job.name,
        job.variables.join(", ")
    ));
    let report = credentials_check::execute(services, &job, image, timeout).await?;
    io.line(&format!("Job {}: deleted", job.name));

    if report.log.is_empty() {
        io.line(&format!("agent {agent}: (no log)"));
    }
    for line in &report.log {
        io.line(&format!("agent {agent}: {}", line.text));
        if let Some(hint) = &line.hint {
            io.line(&format!("agent {agent}: hint: {hint}"));
        }
    }
    match report.verdict {
        Verdict::Succeeded => Ok(0),
        Verdict::Failed => {
            io.line(&format!("agent {agent}: the check failed"));
            Ok(1)
        }
        Verdict::TimedOut => {
            io.line(&format!(
                "agent {agent}: the check did not finish within {timeout} s"
            ));
            Ok(1)
        }
    }
}
