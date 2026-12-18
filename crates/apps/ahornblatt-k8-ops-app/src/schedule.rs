//! `schedule add | list | remove | run-now` (ADR-0111 stage 3, Q7): the commands of the schedules
//! that `ahornblatt_cluster_setup::schedules` writes. The grant itself is made by the person
//! (`ahornblatt identity grant create`); the identity service's policy must let the schedule
//! trigger it (`identity allow --trigger <name>`).

use ahornblatt_cluster_setup::schedules::{
    self, GRANT_ANNOTATION, HARNESS_LABEL, NAMESPACE, Wanted, Written,
};
use ahornblatt_k8s::{Cluster, kinds};
use serde_json::{Value, json};

use crate::agent::{self, AGENT_LABEL};
use crate::cli::ScheduleCommand;
use crate::io::Io;
use crate::services::Services;

/// The arguments of `schedule add`.
pub struct AddOptions {
    pub name: String,
    pub agent: String,
    pub grant: String,
    pub cron: String,
    pub input: String,
    pub image: String,
    pub pull_secret: Option<String>,
}

pub async fn run(
    services: &Services,
    io: &mut Io<'_>,
    command: ScheduleCommand,
) -> Result<i32, String> {
    match command {
        ScheduleCommand::Add {
            name,
            agent,
            grant,
            cron,
            input,
            image,
            pull_secret,
        } => add(
            services,
            io,
            AddOptions {
                name,
                agent,
                grant,
                cron,
                input,
                image,
                pull_secret,
            },
        )
        .await
        .map(|()| 0),
        ScheduleCommand::Apply {
            harness,
            image,
            pull_secret,
        } => crate::harness_schedules::apply(
            services,
            io,
            &harness,
            image.as_deref(),
            pull_secret.as_deref(),
        )
        .await
        .map(|()| 0),
        ScheduleCommand::List { json } => list(services, io, json).await.map(|()| 0),
        ScheduleCommand::Remove { name } => {
            let from = schedules::existing(&services.cluster, &name).await?["metadata"]["labels"]
                [HARNESS_LABEL]
                .as_str()
                .map(str::to_owned);
            schedules::remove(&services.cluster, &name, &mut |line| io.line(line)).await?;
            if let Some(agent) = from {
                io.line(&format!(
                    "note: the harness of agent {agent} made {name}: while its file lists it, the \
                     next `schedule apply` creates it again"
                ));
            }
            Ok(0)
        }
        ScheduleCommand::RunNow { name } => run_now(services, io, &name).await.map(|()| 0),
    }
}

/// `grt_` and 32 lowercase hex digits (the identity service's grant IDs).
fn check_grant(grant: &str) -> Result<(), String> {
    if ahornblatt_spec::is_grant_id(grant) {
        Ok(())
    } else {
        Err(format!(
            "--grant '{grant}' is not a grant ID (grt_ and 32 hex digits, from `ahornblatt identity grant create`)"
        ))
    }
}

/// Five fields of a cron line, or a macro such as `@hourly`; the API server checks the rest.
fn check_cron(cron: &str) -> Result<(), String> {
    let fields = cron.split_whitespace().count();
    if fields == 5 || (cron.starts_with('@') && fields == 1) {
        Ok(())
    } else {
        Err(format!(
            "--cron '{cron}' is not a cron schedule (five fields, e.g. \"0 7 * * 1-5\", or @hourly, @daily …)"
        ))
    }
}

async fn add(services: &Services, io: &mut Io<'_>, options: AddOptions) -> Result<(), String> {
    // Refuse before anything is written.
    agent::validate_name(&options.name)?;
    check_grant(&options.grant)?;
    check_cron(&options.cron)?;
    if options.input.is_empty() {
        return Err("--input is empty".into());
    }
    let wanted = Wanted {
        name: &options.name,
        agent: &options.agent,
        grant: Some(&options.grant),
        cron: &options.cron,
        time_zone: None,
        suspend: None,
        input: &options.input,
        harness: None,
    };
    // A schedule of a harness file is changed there; `add` would silently take it over.
    if let Some(job) = services
        .cluster
        .get(&kinds::CRON_JOB, Some(NAMESPACE), &options.name)
        .await
        .map_err(|error| format!("CronJob {NAMESPACE}/{}: {error}", options.name))?
        && let Some(agent) = job["metadata"]["labels"][HARNESS_LABEL].as_str()
    {
        return Err(format!(
            "schedule {} belongs to the harness of agent {agent}: change it in the harness file \
             (`schedule apply`) or choose another name",
            options.name
        ));
    }
    let written = schedules::write(
        &services.cluster,
        &services.settings,
        &wanted,
        &options.image,
        options.pull_secret.as_deref(),
        &mut |line| io.line(line),
    )
    .await?;
    hint(&services.cluster, io, &written).await;
    Ok(())
}

/// A run without a grant needs no identity service.
pub(crate) async fn hint(cluster: &Cluster, io: &mut Io<'_>, written: &Written) {
    if written.grant {
        hint_policy(cluster, io, &written.agent_id, &written.own_id).await;
    }
}

/// Says what the identity service's policy still lacks for runs of this schedule.
async fn hint_policy(cluster: &Cluster, io: &mut Io<'_>, agent_id: &str, own_id: &str) {
    let Ok(Some(policy)) = crate::identity::read_policy(cluster).await else {
        io.line("the identity service is not installed: grant runs get 503 until `ahornblatt-k8-ops identity install --grant-client-id …`");
        return;
    };
    let covered = |id: &str, keys: Vec<&String>| {
        keys.into_iter().any(|key| {
            key == id
                || key.strip_suffix("/*").is_some_and(|prefix| {
                    id.strip_prefix(prefix)
                        .is_some_and(|rest| rest.starts_with('/'))
                })
        })
    };
    if !covered(agent_id, policy.grant_agents.keys().collect()) {
        io.line(&format!(
            "the identity service's policy does not let {agent_id} run on grants yet: `ahornblatt-k8-ops identity allow <agent> --grants`"
        ));
    }
    if !covered(own_id, policy.triggers.iter().collect()) {
        io.line(&format!(
            "the identity service's policy does not let {own_id} trigger grants yet: `ahornblatt-k8-ops identity allow --trigger <name>`"
        ));
    }
}

/// The schedules: name, cron, agent, grant, last run and where each comes from.
async fn list(services: &Services, io: &mut Io<'_>, as_json: bool) -> Result<(), String> {
    let jobs = schedules::all(&services.cluster).await?;
    let rows: Vec<Value> = jobs
        .iter()
        .map(|job| {
            json!({
                "name": job["metadata"]["name"],
                "cron": job["spec"]["schedule"],
                "agent": job["metadata"]["labels"][AGENT_LABEL],
                "grant": job["metadata"]["annotations"][GRANT_ANNOTATION],
                "suspended": job["spec"]["suspend"].as_bool().unwrap_or(false),
                "last_schedule": job["status"]["lastScheduleTime"],
                "last_success": job["status"]["lastSuccessfulTime"],
                "time_zone": job["spec"]["timeZone"],
                "harness": job["metadata"]["labels"][HARNESS_LABEL],
            })
        })
        .collect();
    if as_json {
        io.line(&json!({ "schedules": rows }).to_string());
        return Ok(());
    }
    if rows.is_empty() {
        io.line("no schedules");
    }
    let text = |value: &Value| value.as_str().unwrap_or("-").to_owned();
    for row in &rows {
        io.line(&format!(
            "{}  \"{}\"  agent {}  grant {}  last run {}  last success {}{}  {}",
            text(&row["name"]),
            text(&row["cron"]),
            text(&row["agent"]),
            text(&row["grant"]),
            text(&row["last_schedule"]),
            text(&row["last_success"]),
            if row["suspended"] == true {
                "  (suspended)"
            } else {
                ""
            },
            match row["harness"].as_str() {
                Some(agent) => format!("from the harness of {agent}"),
                None => "made by hand".to_owned(),
            }
        ));
    }
    Ok(())
}

/// Starts one run now: a Job from the CronJob's template.
async fn run_now(services: &Services, io: &mut Io<'_>, name: &str) -> Result<(), String> {
    let job_name = schedules::run_now(&services.cluster, name).await?;
    io.line(&format!(
        "Job {NAMESPACE}/{job_name}: created (logs: kubectl -n {NAMESPACE} logs job/{job_name})"
    ));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grants_and_cron_lines_are_checked() {
        assert!(check_grant("grt_0123456789abcdef0123456789abcdef").is_ok());
        assert!(check_grant("grt_x").is_err());
        assert!(check_grant("0123456789abcdef0123456789abcdef").is_err());
        assert!(check_cron("*/5 * * * *").is_ok());
        assert!(check_cron("@hourly").is_ok());
        assert!(check_cron("* * *").is_err());
        assert!(check_cron("@ hourly").is_err());
    }
}
