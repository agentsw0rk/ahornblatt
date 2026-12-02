//! The NetworkPolicy live check (ADR-0131 note "live NetworkPolicy check"): the API cannot say
//! whether the cluster's network plugin enforces `ahornblatt-mtls-callers`, so this measures it.
//! A short-lived Job in the namespace `ahornblatt-netpol-check` (never an agent's namespace, so
//! it is not an allowed caller) tries the mTLS port and the http port of every deployed agent
//! that has the policy: the mTLS port must be closed to it, the http port open.
//!
//! This is the only code in the crate that makes writes outside an agent's own objects, and it
//! only runs when asked: a namespace, one Job, both deleted again (unless `keep`).

use std::time::{Duration, Instant};

use ahornblatt_agent_deploy::names::{MANAGED_BY, MANAGER};
use ahornblatt_k8s::{Cluster, job_log, kinds};
use serde_json::{Value, json};

use crate::agent;
use crate::callers::{self, NETWORK_POLICY};
use crate::doctor::{Check, Level, Section};

/// The namespace of the probe. A namespace of this name without the labels below is not ours and
/// is never touched.
pub const CHECK_NAMESPACE: &str = "ahornblatt-netpol-check";
/// The label value that marks the namespace as the probe's (next to `managed-by`).
pub const COMPONENT_LABEL: &str = "ahornblatt.io/component";
pub const COMPONENT: &str = "netpol-check";
/// The image of the probe pod (`nc` from busybox).
pub const DEFAULT_IMAGE: &str = "busybox:1.36";
/// The name of the check in the doctor's list, the row that the live check replaces.
pub const CHECK_NAME: &str = "NetworkPolicy enforcement";

/// `activeDeadlineSeconds` of the Job: a probe that hangs is killed by the cluster.
const JOB_DEADLINE_SECONDS: u64 = 60;
/// `ttlSecondsAfterFinished`: the cluster collects the Job even if this program is killed
/// before it cleans up (the namespace stays and is reused by the next check).
const JOB_TTL_SECONDS: u64 = 120;

/// One agent whose policy is measured.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub agent: String,
    pub namespace: String,
    /// The Service the probe connects to (the agent's name).
    pub service: String,
    pub http_port: u16,
    pub mtls_port: u16,
}

#[derive(Debug, Clone)]
pub struct LiveOptions {
    /// The image of the probe pod; it needs `sh` and `nc` (default [`DEFAULT_IMAGE`]).
    pub image: String,
    /// Leave the namespace and the Job in the cluster (to read the pod's log by hand).
    pub keep: bool,
    /// How long to wait for the Job (the Job's own deadline is 60 s; add the image pull).
    pub timeout: Duration,
    /// How often the Job is looked at.
    pub poll: Duration,
}

impl Default for LiveOptions {
    fn default() -> Self {
        Self {
            image: DEFAULT_IMAGE.to_owned(),
            keep: false,
            timeout: Duration::from_secs(90),
            poll: Duration::from_millis(500),
        }
    }
}

/// What the probe measured for one agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// The mTLS port is closed to the probe, the http port is open: the policy works.
    Enforced,
    /// The mTLS port is open to a pod that is not an allowed caller.
    NotEnforced,
    /// Neither port answered (or the probe said nothing): the probe pod may have no network or DNS.
    Inconclusive,
}

impl Verdict {
    pub fn as_str(self) -> &'static str {
        match self {
            Verdict::Enforced => "enforced",
            Verdict::NotEnforced => "not_enforced",
            Verdict::Inconclusive => "inconclusive",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetResult {
    pub target: Target,
    pub verdict: Verdict,
    pub message: String,
}

/// How the run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The probe ran and its lines were read.
    Measured,
    /// No deployed agent has the policy: nothing was created.
    NothingToCheck,
    /// The namespace of the probe's name is not ours (or is being deleted): nothing was touched.
    Refused,
    /// The cluster refused a write, the Job failed without a result, or the log was empty.
    Failed,
    /// The Job did not finish within the time given.
    TimedOut,
}

impl Outcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Outcome::Measured => "measured",
            Outcome::NothingToCheck => "nothing_to_check",
            Outcome::Refused => "refused",
            Outcome::Failed => "failed",
            Outcome::TimedOut => "timed_out",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveCheckResult {
    pub outcome: Outcome,
    /// ok: enforced everywhere; fail: not enforced for an agent; warn: inconclusive, or the
    /// check could not run.
    pub level: Level,
    pub message: String,
    pub fix: Option<String>,
    pub targets: Vec<TargetResult>,
    /// The namespace and the Job were left in the cluster (`keep`).
    pub kept: bool,
}

impl LiveCheckResult {
    /// The row that replaces the doctor's warning "NetworkPolicy enforcement".
    pub fn to_check(&self) -> Check {
        Check {
            section: Section::Setup,
            name: CHECK_NAME.to_owned(),
            level: self.level,
            message: self.message.clone(),
            fix: self.fix.clone(),
        }
    }

    fn without_targets(outcome: Outcome, level: Level, message: String, fix: Option<&str>) -> Self {
        Self {
            outcome,
            level,
            message,
            fix: fix.map(str::to_owned),
            targets: Vec::new(),
            kept: false,
        }
    }
}

/// The agents the check measures: deployed (a Deployment) and with the policy [`NETWORK_POLICY`];
/// the ports as the doctor finds them (the Deployment's, else the defaults).
pub async fn targets(cluster: &Cluster) -> Result<Vec<Target>, String> {
    let mut found = Vec::new();
    for (name, namespace) in agent::agents(cluster).await? {
        let deployed = cluster
            .get(&kinds::DEPLOYMENT, Some(&namespace), &name)
            .await
            .map_err(|error| format!("Deployment {namespace}/{name}: {error}"))?
            .is_some();
        if !deployed
            || callers::policy_in_cluster(cluster, &namespace)
                .await?
                .is_none()
        {
            continue;
        }
        let (http_port, mtls_port) = callers::ports_of(cluster, &namespace, &name).await;
        found.push(Target {
            agent: name.clone(),
            namespace,
            service: name,
            http_port,
            mtls_port,
        });
    }
    Ok(found)
}

/// The namespace of the probe: restricted Pod Security, labelled as the tool's and as the
/// probe's, and never as an agent's (so no agent's policy admits it).
pub fn namespace_object() -> Value {
    json!({"apiVersion": "v1", "kind": "Namespace", "metadata": {"name": CHECK_NAMESPACE, "labels": {
        MANAGED_BY: MANAGER,
        COMPONENT_LABEL: COMPONENT,
        "pod-security.kubernetes.io/enforce": "restricted",
    }}})
}

/// The shell script of the probe: one line `PROBE <namespace> <port> open|closed` per port, the
/// http port first. `nc -z -w 3` connects without sending and gives up after 3 seconds (the
/// time a dropped connection needs to show).
pub fn probe_script(targets: &[Target]) -> String {
    let mut script = String::from(
        "probe() { if nc -z -w 3 \"$2.$1.svc\" \"$3\" >/dev/null 2>&1; then echo \"PROBE $1 $3 open\"; else echo \"PROBE $1 $3 closed\"; fi; }\n",
    );
    for target in targets {
        for port in [target.http_port, target.mtls_port] {
            script.push_str(&format!(
                "probe {} {} {port}\n",
                quote(&target.namespace),
                quote(&target.service)
            ));
        }
    }
    script
}

fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// The probe's Job: no retry, killed by the cluster after a minute, collected after two; a pod
/// that passes the restricted Pod Security Standard (numeric non-root user, seccomp
/// `RuntimeDefault`, no capabilities, no privilege escalation, read-only root, no service account
/// token).
pub fn job_object(name: &str, image: &str, targets: &[Target]) -> Value {
    json!({
        "apiVersion": "batch/v1",
        "kind": "Job",
        "metadata": {"name": name, "namespace": CHECK_NAMESPACE,
            "labels": {MANAGED_BY: MANAGER, COMPONENT_LABEL: COMPONENT}},
        "spec": {
            "backoffLimit": 0,
            "activeDeadlineSeconds": JOB_DEADLINE_SECONDS,
            "ttlSecondsAfterFinished": JOB_TTL_SECONDS,
            "template": {
                "metadata": {"labels": {COMPONENT_LABEL: COMPONENT}},
                "spec": {
                    "restartPolicy": "Never",
                    "automountServiceAccountToken": false,
                    "securityContext": {
                        "runAsNonRoot": true,
                        "runAsUser": 65534,
                        "runAsGroup": 65534,
                        "seccompProfile": {"type": "RuntimeDefault"},
                    },
                    "containers": [{
                        "name": "probe",
                        "image": image,
                        "command": ["sh", "-c", probe_script(targets)],
                        "securityContext": {
                            "allowPrivilegeEscalation": false,
                            "readOnlyRootFilesystem": true,
                            "capabilities": {"drop": ["ALL"]},
                        },
                        "resources": {
                            "requests": {"cpu": "10m", "memory": "8Mi"},
                            "limits": {"cpu": "100m", "memory": "32Mi"},
                        },
                    }],
                },
            },
        },
    })
}

/// The ports the probe found open, from its log: `(namespace, port)` to open or closed. Lines
/// that are not `PROBE <namespace> <port> open|closed` are ignored.
fn parse_log(log: &[String]) -> Vec<(String, u16, bool)> {
    log.iter()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            (words.next()? == "PROBE").then_some(())?;
            let namespace = words.next()?.to_owned();
            let port = words.next()?.parse().ok()?;
            let open = match words.next()? {
                "open" => true,
                "closed" => false,
                _ => return None,
            };
            Some((namespace, port, open))
        })
        .collect()
}

fn judge(targets: &[Target], log: &[String]) -> Vec<TargetResult> {
    let probes = parse_log(log);
    let answer = |namespace: &str, port: u16| {
        probes
            .iter()
            .find(|(probed, probed_port, _)| probed == namespace && *probed_port == port)
            .map(|(_, _, open)| *open)
    };
    targets
        .iter()
        .map(|target| {
            let address = format!("{}.{}.svc", target.service, target.namespace);
            let (http, mtls) = (
                answer(&target.namespace, target.http_port),
                answer(&target.namespace, target.mtls_port),
            );
            let (verdict, message) = match (http, mtls) {
                (_, Some(true)) => (
                    Verdict::NotEnforced,
                    format!(
                        "NOT enforced: the mTLS port {} of {address} is reachable from a pod that is not an allowed caller",
                        target.mtls_port
                    ),
                ),
                (Some(true), Some(false)) => (
                    Verdict::Enforced,
                    format!(
                        "enforced: the mTLS port {} of {address} is closed to a pod that is not an allowed caller, the http port {} is open",
                        target.mtls_port, target.http_port
                    ),
                ),
                _ => (
                    Verdict::Inconclusive,
                    format!(
                        "inconclusive: the probe reached neither port of {address} (http {}, mTLS {}); its pod may have no network or DNS",
                        target.http_port, target.mtls_port
                    ),
                ),
            };
            TargetResult {
                target: target.clone(),
                verdict,
                message,
            }
        })
        .collect()
}

fn summarize(results: Vec<TargetResult>, kept: bool) -> LiveCheckResult {
    let names = |verdict: Verdict| {
        results
            .iter()
            .filter(|result| result.verdict == verdict)
            .map(|result| result.target.agent.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let (level, message, fix) = if results
        .iter()
        .any(|result| result.verdict == Verdict::NotEnforced)
    {
        (
            Level::Fail,
            format!(
                "measured: {NETWORK_POLICY} is NOT enforced for {}: the mTLS port is reachable from any pod",
                names(Verdict::NotEnforced)
            ),
            Some(
                "use a network plugin that enforces NetworkPolicies (for example Calico or Cilium), or turn its enforcement on",
            ),
        )
    } else if results
        .iter()
        .any(|result| result.verdict == Verdict::Inconclusive)
    {
        (
            Level::Warn,
            format!(
                "measured, but inconclusive for {}: the probe reached neither port, so it does not show whether {NETWORK_POLICY} is enforced",
                names(Verdict::Inconclusive)
            ),
            Some(
                "check that a pod in the cluster can resolve and reach a Service (DNS, network, the image can be pulled), then run the live check again",
            ),
        )
    } else {
        (
            Level::Ok,
            format!(
                "measured: {NETWORK_POLICY} is enforced for {}",
                names(Verdict::Enforced)
            ),
            None,
        )
    };
    LiveCheckResult {
        outcome: Outcome::Measured,
        level,
        message,
        fix: fix.map(str::to_owned),
        targets: results,
        kept,
    }
}

/// [`targets`] and [`netpol_live_check`] in one: what the CLI and ahornblatt studio call.
pub async fn live_check(cluster: &Cluster, options: &LiveOptions) -> LiveCheckResult {
    match targets(cluster).await {
        Ok(found) => netpol_live_check(cluster, &found, options).await,
        Err(error) => LiveCheckResult::without_targets(
            Outcome::Failed,
            Level::Warn,
            format!("cannot find the agents to check: {error}"),
            Some("check the rights on namespaces, deployments and networkpolicies"),
        ),
    }
}

/// Runs the live check for `targets` (see [`targets`]). Writes: the namespace
/// [`CHECK_NAMESPACE`] and one Job in it; both are deleted again whatever happened, unless
/// `options.keep`. A namespace of that name that is not the probe's is refused and not touched.
pub async fn netpol_live_check(
    cluster: &Cluster,
    targets: &[Target],
    options: &LiveOptions,
) -> LiveCheckResult {
    if targets.is_empty() {
        return LiveCheckResult::without_targets(
            Outcome::NothingToCheck,
            Level::Ok,
            format!("no deployed agent has the NetworkPolicy {NETWORK_POLICY}: nothing to check"),
            None,
        );
    }
    match cluster.get(&kinds::NAMESPACE, None, CHECK_NAMESPACE).await {
        Err(error) => {
            return LiveCheckResult::without_targets(
                Outcome::Failed,
                Level::Warn,
                format!("cannot look at namespace {CHECK_NAMESPACE}: {error}"),
                Some("check the rights on namespaces"),
            );
        }
        Ok(Some(existing)) => {
            let labels = &existing["metadata"]["labels"];
            if labels[MANAGED_BY] != MANAGER || labels[COMPONENT_LABEL] != COMPONENT {
                return LiveCheckResult::without_targets(
                    Outcome::Refused,
                    Level::Warn,
                    format!(
                        "namespace {CHECK_NAMESPACE} exists and is not the live check's (it lacks the labels {MANAGED_BY}={MANAGER} and {COMPONENT_LABEL}={COMPONENT}); it was not touched"
                    ),
                    Some("rename or remove that namespace, then run the live check again"),
                );
            }
            if existing["metadata"].get("deletionTimestamp").is_some() {
                return LiveCheckResult::without_targets(
                    Outcome::Refused,
                    Level::Warn,
                    format!("namespace {CHECK_NAMESPACE} is still being deleted"),
                    Some("wait a moment and run the live check again"),
                );
            }
        }
        Ok(None) => {}
    }

    let job = job_object(&job_name(), &options.image, targets);
    let name = job["metadata"]["name"].as_str().unwrap_or("").to_owned();
    let mut result = run(cluster, targets, options, &job, &name).await;
    if options.keep {
        result.kept = true;
        result
            .message
            .push_str(&format!(" (kept: namespace {CHECK_NAMESPACE}, Job {name})"));
    } else if let Err(error) = cleanup(cluster, &name).await {
        result.level = result.level.max(Level::Warn);
        result.message.push_str(&format!(
            "; cleanup failed: {error} - remove it with `kubectl delete namespace {CHECK_NAMESPACE}`"
        ));
    }
    result
}

fn job_name() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0);
    format!("netpol-check-{seconds:x}")
}

/// Creates the namespace and the Job, waits, reads the log.
async fn run(
    cluster: &Cluster,
    targets: &[Target],
    options: &LiveOptions,
    job: &Value,
    name: &str,
) -> LiveCheckResult {
    let failed = |message: String| {
        LiveCheckResult::without_targets(
            Outcome::Failed,
            Level::Warn,
            message,
            Some("check the rights on namespaces, jobs and pods, and that the image can be pulled"),
        )
    };
    if let Err(error) = cluster
        .ensure(&kinds::NAMESPACE, None, &namespace_object())
        .await
    {
        return failed(format!("namespace {CHECK_NAMESPACE}: {error}"));
    }
    if let Err(error) = cluster
        .ensure(&kinds::JOB, Some(CHECK_NAMESPACE), job)
        .await
    {
        return failed(format!("Job {CHECK_NAMESPACE}/{name}: {error}"));
    }
    let started = Instant::now();
    let succeeded = loop {
        match cluster.get(&kinds::JOB, Some(CHECK_NAMESPACE), name).await {
            Err(error) => return failed(format!("Job {CHECK_NAMESPACE}/{name}: {error}")),
            Ok(None) => return failed(format!("Job {CHECK_NAMESPACE}/{name} disappeared")),
            Ok(Some(job)) => {
                if job["status"]["succeeded"].as_u64().unwrap_or(0) > 0 {
                    break true;
                }
                if job["status"]["failed"].as_u64().unwrap_or(0) > 0 {
                    break false;
                }
            }
        }
        if started.elapsed() >= options.timeout {
            return LiveCheckResult::without_targets(
                Outcome::TimedOut,
                Level::Warn,
                format!(
                    "the probe did not finish within {} s, so nothing was measured",
                    options.timeout.as_secs().max(1)
                ),
                Some(
                    "check that the image can be pulled and that pods can start in the namespace, then run the live check again (use --keep to look at the pod)",
                ),
            );
        }
        tokio::time::sleep(options.poll).await;
    };
    let log = job_log(cluster, CHECK_NAMESPACE, name).await;
    if !succeeded && parse_log(&log).is_empty() {
        let tail = log
            .last()
            .map(|line| format!(": {line}"))
            .unwrap_or_default();
        return failed(format!("the probe Job failed without a result{tail}"));
    }
    summarize(judge(targets, &log), false)
}

/// Deletes the Job, then the namespace (which was verified to be the probe's).
async fn cleanup(cluster: &Cluster, job: &str) -> Result<(), String> {
    let job_result = cluster
        .delete(&kinds::JOB, Some(CHECK_NAMESPACE), job)
        .await
        .map_err(|error| format!("Job {job}: {error}"));
    let namespace_result = cluster
        .delete(&kinds::NAMESPACE, None, CHECK_NAMESPACE)
        .await
        .map_err(|error| format!("namespace {CHECK_NAMESPACE}: {error}"));
    job_result.and(namespace_result.map(|_| ()))
}
