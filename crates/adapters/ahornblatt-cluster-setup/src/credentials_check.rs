//! `agent check` as library code (F14.43): the credentials check of ADR-0110 as a Job in the
//! agent's namespace, run by [`execute`] after [`prepare`] decided which variables to check, and
//! its log read per variable. The CLI prints the log, the studio shows the results.

use std::collections::BTreeMap;
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::time::{Duration, Instant};

use ahornblatt_k8s::{Cluster, kinds};
use serde_json::{Value, json};

use crate::agent::{self, CONFIG_KEY, CONFIG_MAP, MANAGED_BY, MANAGER};
use crate::services::Services;

const POLL: Duration = Duration::from_millis(250);

/// `ahornblatt-check-<random>`.
fn job_name() -> String {
    let random = RandomState::new().build_hasher().finish();
    format!("ahornblatt-check-{:06x}", random & 0xff_ffff)
}

/// The Job of the example `30-ahornblatt-job.yaml`, for the restricted Pod Security Standard.
pub fn job_object(
    name: &str,
    namespace: &str,
    agent: &str,
    image: &str,
    variables: &[String],
    timeout: u64,
) -> Value {
    let mut command = vec![
        "ahornblatt".to_owned(),
        "credentials".to_owned(),
        "check".to_owned(),
    ];
    command.extend(variables.iter().cloned());
    command.extend([
        "--config".to_owned(),
        format!("/etc/ahornblatt/{CONFIG_KEY}"),
    ]);
    json!({"apiVersion": "batch/v1", "kind": "Job",
    "metadata": {"name": name, "namespace": namespace, "labels": {MANAGED_BY: MANAGER}},
    "spec": {"backoffLimit": 0, "ttlSecondsAfterFinished": 600, "activeDeadlineSeconds": timeout,
        "template": {
            "metadata": {"labels": {"app.kubernetes.io/name": "ahornblatt"}},
            "spec": {
                "restartPolicy": "Never",
                "serviceAccountName": agent,
                // The user is numeric: the image's user `nonroot` is a name, which
                // runAsNonRoot cannot check.
                "securityContext": {"runAsNonRoot": true, "runAsUser": 65532, "runAsGroup": 65532,
                    "seccompProfile": {"type": "RuntimeDefault"}},
                "containers": [{
                    "name": "ahornblatt",
                    "image": image,
                    "command": command,
                    "securityContext": {"allowPrivilegeEscalation": false,
                        "capabilities": {"drop": ["ALL"]}},
                    "env": [{"name": "SPIFFE_ENDPOINT_SOCKET",
                        "value": "unix:///spiffe-workload-api/agent.sock"}],
                    "volumeMounts": [
                        {"name": "config", "mountPath": "/etc/ahornblatt", "readOnly": true},
                        {"name": "spiffe-workload-api", "mountPath": "/spiffe-workload-api", "readOnly": true}],
                }],
                "volumes": [
                    {"name": "config", "configMap": {"name": CONFIG_MAP}},
                    {"name": "spiffe-workload-api", "csi": {"driver": "csi.spiffe.io", "readOnly": true}}],
            }}}})
}

/// What a check will run: the agent, its namespace, the variables (sorted) and the Job's name.
#[derive(Debug, Clone)]
pub struct CheckJob {
    pub agent: String,
    pub namespace: String,
    /// The variables to resolve, all in one Job.
    pub variables: Vec<String>,
    /// Every variable mapped in the agent's configuration, with its source.
    pub mapped: BTreeMap<String, String>,
    pub name: String,
}

/// How a check ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Succeeded,
    Failed,
    TimedOut,
}

/// One line of the Job's log; `hint` is set for `permission denied` when reading a mapped
/// variable's secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogLine {
    pub text: String,
    pub hint: Option<String>,
}

/// What the log says about one variable. Never a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariableResult {
    pub variable: String,
    pub ok: bool,
    /// Where it was read from (`openbao`, `file:/run/x`, …).
    pub source: Option<String>,
    /// Why it failed.
    pub reason: Option<String>,
}

/// The finished check.
#[derive(Debug, Clone)]
pub struct CheckReport {
    pub verdict: Verdict,
    pub log: Vec<LogLine>,
    pub results: Vec<VariableResult>,
}

/// Decides what to check: `variables` (each must be mapped) or, when empty, every mapped
/// variable. `Err` for an agent that does not exist, has no configuration, or maps no variable.
pub async fn prepare(
    services: &Services,
    agent: &str,
    variables: Vec<String>,
) -> Result<CheckJob, String> {
    agent::validate_name(agent)?;
    let cluster = &services.cluster;
    let namespace = agent::find_namespace(cluster, agent)
        .await?
        .ok_or_else(|| {
            format!(
                "agent {agent} not found (create it with `ahornblatt-k8-ops agent add {agent}`)"
            )
        })?;
    let config = agent::current_config(cluster, &namespace)
        .await?
        .ok_or_else(|| format!("ConfigMap {namespace}/{CONFIG_MAP} not found: run `ahornblatt-k8-ops agent add {agent}`"))?;
    let mapped = agent::variables_of(&config);
    for name in &variables {
        if !mapped.contains_key(name) {
            return Err(format!(
                "{name} is not mapped in the configuration of agent {agent}"
            ));
        }
    }
    // Without `--variable` every mapped variable is checked.
    let variables = if variables.is_empty() {
        mapped.keys().cloned().collect()
    } else {
        let mut variables = variables;
        variables.sort();
        variables.dedup();
        variables
    };
    if variables.is_empty() {
        return Err(format!(
            "agent {agent} maps no variable: `ahornblatt-k8-ops secret set {agent} <key> --variable <NAME>`"
        ));
    }
    Ok(CheckJob {
        agent: agent.to_owned(),
        namespace,
        variables,
        mapped,
        name: job_name(),
    })
}

/// Runs the Job with `image`, waits up to `timeout` seconds, reads its log and deletes it
/// whatever happened.
pub async fn execute(
    services: &Services,
    job: &CheckJob,
    image: &str,
    timeout: u64,
) -> Result<CheckReport, String> {
    let cluster = &services.cluster;
    let (namespace, name) = (job.namespace.as_str(), job.name.as_str());
    let object = job_object(name, namespace, &job.agent, image, &job.variables, timeout);
    cluster
        .ensure(&kinds::JOB, Some(namespace), &object)
        .await
        .map_err(|error| format!("Job {name}: {error}"))?;

    // The Job is deleted whatever happens while waiting.
    let verdict = wait(cluster, namespace, name, Duration::from_secs(timeout)).await;
    let log = job_log(cluster, namespace, name).await;
    let deleted = cluster.delete(&kinds::JOB, Some(namespace), name).await;
    let verdict = verdict?;
    deleted.map_err(|error| format!("cannot delete Job {name}: {error}"))?;

    let results = results_of(&job.variables, &log);
    let log = log
        .into_iter()
        .map(|text| LogLine {
            hint: permission_hint(services, &job.agent, &job.mapped, &text),
            text,
        })
        .collect();
    Ok(CheckReport {
        verdict,
        log,
        results,
    })
}

/// For each variable, what the log says: `resolved <VAR> from <origin> (N bytes)` or
/// `credentials: <VAR>[ from <source>]: <reason>`; no line is a failure.
pub fn results_of(variables: &[String], log: &[String]) -> Vec<VariableResult> {
    variables
        .iter()
        .map(|variable| {
            let resolved = format!("resolved {variable} from ");
            let failed = format!("credentials: {variable}");
            for line in log {
                if let Some(rest) = line.strip_prefix(&resolved) {
                    let source = rest.rsplit_once(" (").map_or(rest, |(source, _)| source);
                    return VariableResult {
                        variable: variable.clone(),
                        ok: true,
                        source: Some(source.to_owned()),
                        reason: None,
                    };
                }
                if let Some(rest) = line.strip_prefix(&failed) {
                    let (source, reason) = match rest.strip_prefix(" from ") {
                        Some(rest) => match rest.split_once(": ") {
                            Some((source, reason)) => (Some(source.to_owned()), reason),
                            None => (Some(rest.to_owned()), ""),
                        },
                        None => (None, rest.strip_prefix(": ").unwrap_or(rest)),
                    };
                    return VariableResult {
                        variable: variable.clone(),
                        ok: false,
                        source,
                        reason: Some(reason.to_owned()),
                    };
                }
            }
            VariableResult {
                variable: variable.clone(),
                ok: false,
                source: None,
                reason: Some("the check's log does not mention it".to_owned()),
            }
        })
        .collect()
}

/// For a line of the log that says `permission denied` when reading a mapped variable's secret
/// (not for a refused login): what the agent's policy allows and the path that was tried.
fn permission_hint(
    services: &Services,
    agent: &str,
    mapped: &BTreeMap<String, String>,
    line: &str,
) -> Option<String> {
    if !line.contains("permission denied") || line.contains("login") {
        return None;
    }
    let (variable, source) = mapped
        .iter()
        .find(|(variable, _)| line.contains(&format!("credentials: {variable} from ")))?;
    let location = source
        .strip_prefix("openbao:")
        .or_else(|| source.strip_prefix("vault:"))?
        .split('#')
        .next()?;
    let (mount, path) = location.split_once('/')?;
    Some(format!(
        "the policy {} of the agent only reads {}/data/{}/*; {variable} maps to {source}, which reads {mount}/data/{path} - store the secret below that prefix (`secret set {agent} <key> --variable {variable}`)",
        agent::role_name(agent),
        services.settings.kv_mount,
        agent::kv_prefix(agent),
    ))
}

async fn wait(
    cluster: &Cluster,
    namespace: &str,
    name: &str,
    timeout: Duration,
) -> Result<Verdict, String> {
    let started = Instant::now();
    loop {
        let job = cluster
            .get(&kinds::JOB, Some(namespace), name)
            .await
            .map_err(|error| format!("Job {name}: {error}"))?
            .ok_or_else(|| format!("Job {name} disappeared"))?;
        if job["status"]["succeeded"].as_u64().unwrap_or(0) > 0 {
            return Ok(Verdict::Succeeded);
        }
        if job["status"]["failed"].as_u64().unwrap_or(0) > 0 {
            return Ok(Verdict::Failed);
        }
        if started.elapsed() >= timeout {
            return Ok(Verdict::TimedOut);
        }
        tokio::time::sleep(POLL).await;
    }
}

/// The non-empty lines of the log of the Job's pod.
async fn job_log(cluster: &Cluster, namespace: &str, job: &str) -> Vec<String> {
    let Ok(pods) = cluster
        .list(
            &kinds::POD,
            Some(namespace),
            Some(&format!("job-name={job}")),
        )
        .await
    else {
        return Vec::new();
    };
    let Some(pod) = pods
        .first()
        .and_then(|pod| pod["metadata"]["name"].as_str())
    else {
        return Vec::new();
    };
    let Ok(log) = cluster.pod_log(namespace, pod, 200).await else {
        return Vec::new();
    };
    log.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}
