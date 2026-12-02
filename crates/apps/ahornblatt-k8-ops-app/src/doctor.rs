//! `doctor` (read-only): the checks are made by `ahornblatt_cluster_setup::doctor` (shared with
//! ahornblatt studio, ADR-0131); this prints them: one line per check: ok, warn or FAIL, with the
//! reason and, where one exists, the next step. Exit code 1 when a check fails.
//!
//! With `--live` it also measures NetworkPolicy enforcement (a probe pod in the namespace
//! `ahornblatt-netpol-check`, the only writes of `doctor`) and puts the result in the place of the
//! warning "NetworkPolicy enforcement".

use ahornblatt_cluster_setup::doctor::{Check, Level, Section, collect};
use ahornblatt_cluster_setup::netpol_check::{
    CHECK_NAME, LiveCheckResult, LiveOptions, live_check,
};
use serde_json::{Value, json};

use crate::io::Io;
use crate::services::Services;

/// The CLI shows the checks of one agent in the setup, as it always did.
fn section_word(check: &Check) -> &'static str {
    match check.section {
        Section::Prerequisites => "prerequisites",
        Section::Setup | Section::Agent => "setup",
    }
}

/// Puts the live result where the warning was (at the end of the list when there was none: no
/// agent had a policy then).
fn replace_row(checks: &mut Vec<Check>, live: &LiveCheckResult) {
    let row = live.to_check();
    match checks.iter().position(|check| check.name == CHECK_NAME) {
        Some(index) => checks[index] = row,
        None => checks.push(row),
    }
}

pub async fn run(
    services: &Services,
    io: &mut Io<'_>,
    json: bool,
    live: Option<LiveOptions>,
) -> Result<i32, String> {
    let mut checks = collect(services).await;
    let mut measured = None;
    if let Some(options) = live {
        // Nothing to measure in a cluster that cannot be reached.
        if checks
            .iter()
            .any(|check| check.name == "cluster" && check.level == Level::Fail)
        {
            io.line("warning: the live check was not run: the cluster check failed");
        } else {
            let result = live_check(&services.cluster, &options).await;
            replace_row(&mut checks, &result);
            measured = Some(result);
        }
    }
    let agents_of = |check: &Check| -> Vec<(String, String, &'static str, String)> {
        match &measured {
            Some(live) if check.name == CHECK_NAME => live
                .targets
                .iter()
                .map(|result| {
                    (
                        result.target.agent.clone(),
                        result.target.namespace.clone(),
                        result.verdict.as_str(),
                        result.message.clone(),
                    )
                })
                .collect(),
            _ => Vec::new(),
        }
    };
    if json {
        let rows: Vec<Value> = checks
            .iter()
            .map(|check| {
                let mut row = json!({"section": section_word(check), "check": check.name, "status": check.level.as_str(),
                    "reason": check.message, "hint": check.fix});
                if measured.is_some() && check.name == CHECK_NAME {
                    row["agents"] = agents_of(check)
                        .into_iter()
                        .map(|(agent, namespace, verdict, message)| {
                            json!({"agent": agent, "namespace": namespace, "verdict": verdict, "message": message})
                        })
                        .collect();
                }
                row
            })
            .collect();
        io.line(&Value::Array(rows).to_string());
    } else {
        // Which cluster this is about, before anything else.
        io.line(&format!("Cluster {}", services.cluster.describe()));
        for (section, title) in [
            (
                "prerequisites",
                "Prerequisites (not installed by ahornblatt-k8-ops)",
            ),
            ("setup", "Setup (installed by ahornblatt-k8-ops)"),
        ] {
            io.line(title);
            for check in checks.iter().filter(|check| section_word(check) == section) {
                io.line(&format!(
                    "  {:<5} {}: {}",
                    check.level.as_str(),
                    check.name,
                    check.message
                ));
                for (agent, _, _, message) in agents_of(check) {
                    io.line(&format!("        {agent}: {message}"));
                }
                if let Some(hint) = &check.fix {
                    io.line(&format!("        next: {hint}"));
                }
            }
        }
    }
    Ok(if checks.iter().any(|check| check.level == Level::Fail) {
        1
    } else {
        0
    })
}
