//! The schedules of agents (ADR-0111 stage 3, ADR-0148): a CronJob in namespace `schedules` that
//! calls an agent. Each schedule has its own service account and SPIFFE ID
//! (`spiffe://<td>/ns/schedules/sa/<name>`, a `ClusterSPIFFEID` of its own), runs `ahornblatt call`
//! of the CLI image over mTLS with the SPIFFE CSI volume like an agent pod, may reach only DNS and
//! the agent's mTLS port, and is a caller of the agent. `ahornblatt-k8-ops` and ahornblatt studio
//! write them with this code. A CronJob made from a harness file carries the label
//! `ahornblatt.io/harness=<agent>`.

use ahornblatt_agent_deploy::egress::{DEFAULT_DNS_NAMESPACE, DEFAULT_DNS_SELECTOR};
use ahornblatt_k8s::{Cluster, Outcome, kinds};
use ahornblatt_spec::{Harness, HarnessSchedule};
use serde_json::{Value, json};

use crate::add::{Step, copy_pull_secret};
use crate::agent::{self, AGENT_LABEL, MANAGED_BY, MANAGER};
use crate::callers;
use crate::overview::PAUSED_ANNOTATION;
use crate::settings::Settings;
use crate::spire::{self, SPIFFE_ID_TEMPLATE};

/// The namespace of every schedule.
pub const NAMESPACE: &str = "schedules";
/// The label that names a schedule on its objects and pods.
pub const SCHEDULE_LABEL: &str = "ahornblatt.io/schedule";
/// The label of a schedule that a harness file made (ADR-0148): the agent's cluster name.
pub const HARNESS_LABEL: &str = "ahornblatt.io/harness";
/// The grant of a CronJob that runs on a person's grant.
pub const GRANT_ANNOTATION: &str = "ahornblatt.io/grant";
const NAMESPACE_NAME_LABEL: &str = "kubernetes.io/metadata.name";

/// The SPIFFE ID of the schedule `name`.
pub fn spiffe_id(trust_domain: &str, name: &str) -> String {
    spire::spiffe_id(trust_domain, NAMESPACE, name)
}

/// One schedule to write, from the flags of `schedule add` or from a harness file.
pub struct Wanted<'a> {
    pub name: &'a str,
    pub agent: &'a str,
    pub grant: Option<&'a str>,
    pub cron: &'a str,
    pub time_zone: Option<&'a str>,
    /// `None` leaves `spec.suspend` unset, as `schedule add` always did.
    pub suspend: Option<bool>,
    pub input: &'a str,
    /// The harness's agent for a schedule of a harness file.
    pub harness: Option<&'a str>,
}

/// What was written, for whoever says something about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    pub agent_id: String,
    pub own_id: String,
    pub grant: bool,
}

fn word(outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::Created => "created",
        Outcome::Updated => "updated",
        Outcome::Unchanged => "unchanged",
    }
}

fn namespace_object() -> Value {
    json!({"apiVersion": "v1", "kind": "Namespace", "metadata": {"name": NAMESPACE, "labels": {
        MANAGED_BY: MANAGER,
        "ahornblatt.io/component": "schedules",
        "pod-security.kubernetes.io/enforce": "restricted",
    }}})
}

fn object_labels(name: &str) -> Value {
    json!({MANAGED_BY: MANAGER, SCHEDULE_LABEL: name})
}

fn cluster_spiffe_id_name(name: &str) -> String {
    format!("ahornblatt-schedule-{name}")
}

/// The schedule's own identity: pods with its label in namespace `schedules`.
fn cluster_spiffe_id_object(name: &str) -> Value {
    json!({"apiVersion": "spire.spiffe.io/v1alpha1", "kind": "ClusterSPIFFEID",
        "metadata": {"name": cluster_spiffe_id_name(name), "labels": object_labels(name)},
        "spec": {"spiffeIDTemplate": SPIFFE_ID_TEMPLATE,
            "namespaceSelector": {"matchLabels": {NAMESPACE_NAME_LABEL: NAMESPACE}},
            "podSelector": {"matchLabels": {SCHEDULE_LABEL: name}}}})
}

fn network_policy_name(name: &str) -> String {
    format!("ahornblatt-schedule-{name}")
}

/// Egress of the schedule's pods: DNS and the agent's mTLS port, nothing else; no ingress.
fn network_policy_object(name: &str, agent: &str, agent_namespace: &str, mtls_port: u16) -> Value {
    let (dns_key, dns_value) = DEFAULT_DNS_SELECTOR
        .split_once('=')
        .unwrap_or((DEFAULT_DNS_SELECTOR, ""));
    json!({"apiVersion": "networking.k8s.io/v1", "kind": "NetworkPolicy",
        "metadata": {"name": network_policy_name(name), "namespace": NAMESPACE,
            "labels": object_labels(name)},
        "spec": {"podSelector": {"matchLabels": {SCHEDULE_LABEL: name}},
            "policyTypes": ["Ingress", "Egress"],
            "ingress": [],
            "egress": [
                {"to": [{
                    "namespaceSelector": {"matchLabels": {NAMESPACE_NAME_LABEL: DEFAULT_DNS_NAMESPACE}},
                    "podSelector": {"matchLabels": {dns_key: dns_value}}}],
                 "ports": [{"protocol": "UDP", "port": 53}, {"protocol": "TCP", "port": 53}]},
                {"to": [{
                    "namespaceSelector": {"matchLabels": {NAMESPACE_NAME_LABEL: agent_namespace}},
                    "podSelector": {"matchLabels": {AGENT_LABEL: agent}}}],
                 "ports": [{"protocol": "TCP", "port": mtls_port}]}]}})
}

/// The input as a command argument: Kubernetes expands `$(NAME)` in a command and reads `$$` as
/// `$`; the CLI reads a value that starts with `-` as a flag unless it is attached to its own.
fn input_arguments(input: &str) -> Vec<String> {
    let input = input.replace('$', "$$");
    if input.starts_with('-') {
        vec![format!("--input={input}")]
    } else {
        vec!["--input".to_owned(), input]
    }
}

/// The CronJob: `ahornblatt call` with the schedule's workload identity, one run at a time.
fn cron_job_object(wanted: &Wanted<'_>, image: &str, url: &str, agent_id: &str) -> Value {
    let name = wanted.name;
    let mut command = vec![
        "ahornblatt".to_owned(),
        "call".to_owned(),
        url.to_owned(),
        "--spiffe-id".to_owned(),
        agent_id.to_owned(),
    ];
    if let Some(grant) = wanted.grant {
        command.extend(["--grant".to_owned(), grant.to_owned()]);
    }
    command.extend(input_arguments(wanted.input));
    let pod = json!({
    "metadata": {"labels": {SCHEDULE_LABEL: name}},
    "spec": {
        "restartPolicy": "Never",
        "serviceAccountName": name,
        "automountServiceAccountToken": false,
        "securityContext": {"runAsNonRoot": true, "runAsUser": 65532, "runAsGroup": 65532,
            "seccompProfile": {"type": "RuntimeDefault"}},
        "containers": [{
            "name": "call",
            "image": image,
            "command": command,
            "securityContext": {"allowPrivilegeEscalation": false,
                "capabilities": {"drop": ["ALL"]}},
            "env": [
                {"name": "SPIFFE_ENDPOINT_SOCKET",
                    "value": "unix:///spiffe-workload-api/agent.sock"},
                // The identity may be issued a while after the pod starts (ADR-0120).
                {"name": "SPIFFE_FETCH_TIMEOUT", "value": "2m"}],
            "volumeMounts": [{"name": "spiffe-workload-api",
                "mountPath": "/spiffe-workload-api", "readOnly": true}],
        }],
        "volumes": [{"name": "spiffe-workload-api",
            "csi": {"driver": "csi.spiffe.io", "readOnly": true}}],
    }});
    let mut job = json!({"apiVersion": "batch/v1", "kind": "CronJob",
        "metadata": {"name": name, "namespace": NAMESPACE,
            "labels": {MANAGED_BY: MANAGER, SCHEDULE_LABEL: name, AGENT_LABEL: wanted.agent}},
        "spec": {"schedule": wanted.cron, "concurrencyPolicy": "Forbid",
            "successfulJobsHistoryLimit": 3, "failedJobsHistoryLimit": 3,
            "jobTemplate": {"metadata": {"labels": {MANAGED_BY: MANAGER, SCHEDULE_LABEL: name}},
                "spec": {"backoffLimit": 0, "ttlSecondsAfterFinished": 86_400,
                    "template": pod}}}});
    if let Some(grant) = wanted.grant {
        job["metadata"]["annotations"][GRANT_ANNOTATION] = json!(grant);
    }
    if let Some(harness) = wanted.harness {
        job["metadata"]["labels"][HARNESS_LABEL] = json!(harness);
    }
    if let Some(zone) = wanted.time_zone {
        job["spec"]["timeZone"] = json!(zone);
    }
    if let Some(suspend) = wanted.suspend {
        job["spec"]["suspend"] = json!(suspend);
    }
    job
}

/// The user a schedule is in its agent's callers file (the grant's person replaces it in runs).
fn caller_user(name: &str) -> String {
    format!("schedule-{name}")
}

/// Writes the objects of one schedule and admits it as a caller of its agent; every line says
/// what happened to one object.
pub async fn write(
    cluster: &Cluster,
    settings: &Settings,
    wanted: &Wanted<'_>,
    image: &str,
    pull_secret: Option<&str>,
    on_line: &mut impl FnMut(&str),
) -> Result<Written, String> {
    let agent = wanted.agent;
    let agent_ns = agent::find_namespace(cluster, agent)
        .await?
        .ok_or_else(|| format!("agent {agent} not found"))?;
    let domain = spire::trust_domain(cluster, settings).await?;
    if let Some(existing) = cluster
        .get(&kinds::NAMESPACE, None, NAMESPACE)
        .await
        .map_err(|error| format!("namespace {NAMESPACE}: {error}"))?
        && existing["metadata"]["labels"][MANAGED_BY] != MANAGER
    {
        return Err(format!(
            "namespace {NAMESPACE} exists and is not managed by {MANAGER}"
        ));
    }
    let name = wanted.name;
    let (_, mtls_port) = callers::ports_of(cluster, &agent_ns, agent).await;
    let agent_id = spire::spiffe_id(&domain, &agent_ns, agent);
    let own_id = spiffe_id(&domain, name);
    let url = format!("https://{agent}.{agent_ns}.svc:{mtls_port}/run");

    let outcome = cluster
        .ensure(&kinds::NAMESPACE, None, &namespace_object())
        .await
        .map_err(|error| format!("namespace {NAMESPACE}: {error}"))?;
    on_line(&format!(
        "namespace {NAMESPACE} (restricted): {}",
        word(outcome)
    ));
    let pull_secret = match pull_secret {
        Some(reference) => Some(
            copy_pull_secret(
                cluster,
                &mut |step: Step| on_line(&step.line),
                reference,
                NAMESPACE,
            )
            .await?,
        ),
        None => None,
    };
    let mut account = agent::service_account_object(name, NAMESPACE, pull_secret.as_deref());
    account["metadata"]["labels"][SCHEDULE_LABEL] = json!(name);
    let outcome = cluster
        .ensure(&kinds::SERVICE_ACCOUNT, Some(NAMESPACE), &account)
        .await
        .map_err(|error| format!("ServiceAccount {NAMESPACE}/{name}: {error}"))?;
    on_line(&format!(
        "ServiceAccount {NAMESPACE}/{name}: {}",
        word(outcome)
    ));
    let outcome = cluster
        .ensure(
            &kinds::CLUSTER_SPIFFE_ID,
            None,
            &cluster_spiffe_id_object(name),
        )
        .await
        .map_err(|error| format!("ClusterSPIFFEID {}: {error}", cluster_spiffe_id_name(name)))?;
    on_line(&format!(
        "ClusterSPIFFEID {} ({own_id}): {}",
        cluster_spiffe_id_name(name),
        word(outcome)
    ));
    let outcome = cluster
        .ensure(
            &kinds::NETWORK_POLICY,
            Some(NAMESPACE),
            &network_policy_object(name, agent, &agent_ns, mtls_port),
        )
        .await
        .map_err(|error| format!("NetworkPolicy {}: {error}", network_policy_name(name)))?;
    on_line(&format!(
        "NetworkPolicy {NAMESPACE}/{} (egress: DNS and {}.{agent_ns} port {mtls_port}): {}",
        network_policy_name(name),
        agent,
        word(outcome)
    ));
    let outcome = cluster
        .ensure(
            &kinds::CRON_JOB,
            Some(NAMESPACE),
            &cron_job_object(wanted, image, &url, &agent_id),
        )
        .await
        .map_err(|error| format!("CronJob {NAMESPACE}/{name}: {error}"))?;
    // `ensure` trusts its hash annotation, which survives a change in the cluster: whether a
    // schedule runs matters too much to leave a deviation in place.
    if let Some(suspend) = wanted.suspend
        && outcome == Outcome::Unchanged
    {
        set_suspend(cluster, &existing(cluster, name).await?, suspend).await?;
    }
    let grant = match wanted.grant {
        Some(grant) => format!(" --grant {grant}"),
        None => String::new(),
    };
    on_line(&format!(
        "CronJob {NAMESPACE}/{name} (\"{}\", ahornblatt call {url}{grant}): {}",
        wanted.cron,
        word(outcome)
    ));
    // The agent admits the schedule as a caller.
    callers::admit(
        cluster,
        agent,
        &agent_ns,
        &own_id,
        &caller_user(name),
        on_line,
    )
    .await?;
    Ok(Written {
        agent_id,
        own_id,
        grant: wanted.grant.is_some(),
    })
}

/// The CronJob of the schedule `name`, if this tool made one.
pub async fn existing(cluster: &Cluster, name: &str) -> Result<Value, String> {
    agent::validate_name(name)?;
    cluster
        .get(&kinds::CRON_JOB, Some(NAMESPACE), name)
        .await
        .map_err(|error| format!("CronJob {NAMESPACE}/{name}: {error}"))?
        .filter(|job| job["metadata"]["labels"][MANAGED_BY] == MANAGER)
        .ok_or_else(|| format!("schedule {name} not found (`ahornblatt-k8-ops schedule list`)"))
}

/// The CronJobs of this tool in namespace `schedules` with the label `<key>=<value>`.
async fn labelled(cluster: &Cluster, key: &str, value: &str) -> Result<Vec<Value>, String> {
    cluster
        .list(
            &kinds::CRON_JOB,
            Some(NAMESPACE),
            Some(&format!("{key}={value}")),
        )
        .await
        .map_err(|error| format!("CronJobs in {NAMESPACE}: {error}"))
}

fn names(jobs: &[Value]) -> Vec<String> {
    jobs.iter()
        .filter_map(|job| job["metadata"]["name"].as_str().map(str::to_owned))
        .collect()
}

/// The names of every CronJob of this tool.
pub async fn all(cluster: &Cluster) -> Result<Vec<Value>, String> {
    labelled(cluster, MANAGED_BY, MANAGER).await
}

/// The names of the schedules that call `agent`, from a harness or made by hand.
pub async fn of_agent(cluster: &Cluster, agent: &str) -> Result<Vec<String>, String> {
    Ok(names(&labelled(cluster, AGENT_LABEL, agent).await?))
}

/// The names of the schedules that the harness of `agent` made.
pub async fn of_harness(cluster: &Cluster, agent: &str) -> Result<Vec<String>, String> {
    Ok(names(&labelled(cluster, HARNESS_LABEL, agent).await?))
}

/// Removes the CronJob, its NetworkPolicy, identity and service account, and the schedule's
/// entry in its agent's callers.
pub async fn remove(
    cluster: &Cluster,
    name: &str,
    on_line: &mut impl FnMut(&str),
) -> Result<(), String> {
    let job = existing(cluster, name).await?;
    let agent = job["metadata"]["labels"][AGENT_LABEL]
        .as_str()
        .map(str::to_owned);
    for (kind, namespace, object) in [
        (&kinds::CRON_JOB, Some(NAMESPACE), name.to_owned()),
        (
            &kinds::NETWORK_POLICY,
            Some(NAMESPACE),
            network_policy_name(name),
        ),
        (
            &kinds::CLUSTER_SPIFFE_ID,
            None,
            cluster_spiffe_id_name(name),
        ),
        (&kinds::SERVICE_ACCOUNT, Some(NAMESPACE), name.to_owned()),
    ] {
        let deleted = cluster
            .delete(kind, namespace, &object)
            .await
            .map_err(|error| format!("{} {object}: {error}", kind.kind))?;
        on_line(&format!(
            "{} {object}: {}",
            kind.kind,
            if deleted { "deleted" } else { "not there" }
        ));
    }
    if let Some(agent) = agent
        && let Some(agent_ns) = agent::find_namespace(cluster, &agent).await?
    {
        // The ID of a schedule ends the same under every trust domain.
        let suffix = format!("/ns/{NAMESPACE}/sa/{name}");
        let id = callers::read_callers(cluster, &agent_ns)
            .await?
            .and_then(|map| map.keys().find(|id| id.ends_with(&suffix)).cloned());
        if let Some(id) = id {
            callers::release(cluster, &agent, &agent_ns, &id, on_line).await?;
        }
    }
    Ok(())
}

/// Starts one run now: a Job from the CronJob's template. The name of the Job.
pub async fn run_now(cluster: &Cluster, name: &str) -> Result<String, String> {
    let job = existing(cluster, name).await?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0);
    // A Job's name is also a label value: at most 63 characters.
    let suffix = format!("-manual-{stamp}");
    let kept = name.len().min(63 - suffix.len());
    let job_name = format!("{}{suffix}", name[..kept].trim_end_matches('-'));
    let template = &job["spec"]["jobTemplate"];
    let object = json!({"apiVersion": "batch/v1", "kind": "Job",
        "metadata": {"name": job_name, "namespace": NAMESPACE,
            "labels": template["metadata"]["labels"],
            "annotations": {"cronjob.kubernetes.io/instantiate": "manual"}},
        "spec": template["spec"]});
    cluster
        .ensure(&kinds::JOB, Some(NAMESPACE), &object)
        .await
        .map_err(|error| format!("Job {NAMESPACE}/{job_name}: {error}"))?;
    Ok(job_name)
}

/// Sets `spec.suspend` of the CronJob `job` unless it has that value already.
async fn set_suspend(cluster: &Cluster, job: &Value, suspend: bool) -> Result<(), String> {
    let name = job["metadata"]["name"].as_str().unwrap_or_default();
    if job["spec"]["suspend"].as_bool().unwrap_or(false) == suspend {
        return Ok(());
    }
    cluster
        .patch(
            &kinds::CRON_JOB,
            Some(NAMESPACE),
            name,
            &json!({"spec": {"suspend": suspend}}),
        )
        .await
        .map_err(|error| format!("CronJob {NAMESPACE}/{name}: {error}"))
}

/// Whether `agent` is paused: its Deployment is scaled to zero and marked.
pub async fn is_paused(cluster: &Cluster, agent: &str) -> Result<bool, String> {
    let Some(namespace) = agent::find_namespace(cluster, agent).await? else {
        return Ok(false);
    };
    let deployment = cluster
        .get(&kinds::DEPLOYMENT, Some(&namespace), agent)
        .await
        .map_err(|error| format!("Deployment {namespace}/{agent}: {error}"))?;
    Ok(deployment.is_some_and(|deployment| {
        deployment["metadata"]["annotations"][PAUSED_ANNOTATION] == "true"
            && deployment["spec"]["replicas"] == 0
    }))
}

/// Suspends every schedule of the harness of `agent`: a paused agent runs nothing.
pub async fn suspend(cluster: &Cluster, agent: &str) -> Result<(), String> {
    for job in labelled(cluster, HARNESS_LABEL, agent).await? {
        set_suspend(cluster, &job, true).await?;
    }
    Ok(())
}

/// Gives every schedule of the harness of `agent` the `suspend` its entry says. One the file no
/// longer lists stays suspended until the harness is applied, which removes it.
pub async fn restore(cluster: &Cluster, agent: &str, harness: &Harness) -> Result<(), String> {
    for job in labelled(cluster, HARNESS_LABEL, agent).await? {
        let name = job["metadata"]["name"].as_str().unwrap_or_default();
        if let Some(entry) = harness.schedules.iter().find(|entry| entry.name == name) {
            set_suspend(cluster, &job, entry.suspend).await?;
        }
    }
    Ok(())
}

/// Whether the CronJob `job` does what `entry` of the harness says, with the image `image`;
/// `paused`: the agent is paused, so it has to be suspended.
pub fn is_applied(job: &Value, entry: &HarnessSchedule, image: &str, paused: bool) -> bool {
    let spec = &job["spec"];
    let container = &spec["jobTemplate"]["spec"]["template"]["spec"]["containers"][0];
    let command: Vec<&str> = container["command"]
        .as_array()
        .map(|items| items.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let input = input_arguments(&entry.input);
    spec["schedule"] == entry.cron.as_str()
        && spec["timeZone"].as_str() == entry.time_zone.as_deref()
        && spec["suspend"].as_bool().unwrap_or(false) == (entry.suspend || paused)
        && job["metadata"]["annotations"][GRANT_ANNOTATION].as_str() == entry.grant.as_deref()
        && container["image"] == image
        && command.len() >= input.len()
        && command[command.len() - input.len()..] == input
}

/// Refuses a name that a hand-made schedule or another harness already has.
async fn check_names(cluster: &Cluster, agent: &str, harness: &Harness) -> Result<(), String> {
    for name in harness.schedules.iter().map(|entry| &entry.name) {
        let Some(job) = cluster
            .get(&kinds::CRON_JOB, Some(NAMESPACE), name)
            .await
            .map_err(|error| format!("CronJob {NAMESPACE}/{name}: {error}"))?
        else {
            continue;
        };
        let owner = match job["metadata"]["labels"][HARNESS_LABEL].as_str() {
            Some(owner) if owner == agent => continue,
            Some(owner) => format!("belongs to the harness of agent {owner}"),
            None => "was made by hand".to_owned(),
        };
        return Err(format!(
            "schedule {name} {owner}: choose another name in the harness file, or remove it first \
             (`ahornblatt-k8-ops schedule remove {name}`)"
        ));
    }
    Ok(())
}

/// Every check of applying a harness's schedules that needs no write: the image (`image_flag`
/// names where it is set), the time zones, the agent and the names.
pub async fn check(
    cluster: &Cluster,
    agent: &str,
    harness: &Harness,
    image: Option<&str>,
    image_flag: &str,
) -> Result<(), String> {
    if !harness.schedules.is_empty() && image.is_none() {
        return Err(format!(
            "the harness has schedules: give {image_flag}, the ahornblatt CLI image their \
             CronJobs run"
        ));
    }
    ahornblatt_agent_deploy::schedules::check_time_zones(harness)?;
    if !harness.schedules.is_empty() && agent::find_namespace(cluster, agent).await?.is_none() {
        return Err(format!(
            "agent {agent} not found (create it with `ahornblatt-k8-ops agent add {agent}`)"
        ));
    }
    check_names(cluster, agent, harness).await
}

/// Makes the CronJobs of the harness of `agent` match its `schedules`: removes those it no longer
/// lists and writes the listed ones; [`check`] first.
pub async fn reconcile(
    cluster: &Cluster,
    settings: &Settings,
    agent: &str,
    harness: &Harness,
    image: Option<&str>,
    pull_secret: Option<&str>,
    on_line: &mut impl FnMut(&str),
) -> Result<Vec<Written>, String> {
    for name in of_harness(cluster, agent).await? {
        if !harness.schedules.iter().any(|entry| entry.name == name) {
            remove(cluster, &name, on_line).await?;
        }
    }
    let paused = !harness.schedules.is_empty() && is_paused(cluster, agent).await?;
    // `check` has seen to it that there is an image if there are entries.
    let image = image.unwrap_or_default();
    let mut written = Vec::new();
    for entry in &harness.schedules {
        let wanted = Wanted {
            name: &entry.name,
            agent,
            grant: entry.grant.as_deref(),
            cron: &entry.cron,
            time_zone: entry.time_zone.as_deref(),
            suspend: Some(entry.suspend || paused),
            input: &entry.input,
            harness: Some(agent),
        };
        written.push(write(cluster, settings, &wanted, image, pull_secret, on_line).await?);
    }
    Ok(written)
}
