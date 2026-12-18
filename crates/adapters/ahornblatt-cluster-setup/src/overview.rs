//! What is deployed in a cluster, for the studio's KUBERNETES tab and the CLI's `agent undeploy`
//! (ADR-0128 H11/H12, owner's request 2026-11-22): [`list`] reads every agent (a namespace with the
//! agent labels) with its Deployment, pods, Service, Ingress and egress policy; [`logs`] and
//! [`logs_stream`] read a pod's log; [`plan_undeploy`] and [`undeploy`] remove what `agent
//! deploy` made. Nothing here prints and nothing here writes except `undeploy`.

use crate::schedules;
use ahornblatt_agent_deploy::agent_files::AGENT_MAP;
use ahornblatt_agent_deploy::egress::EGRESS_POLICY;
use ahornblatt_agent_deploy::names::data_claim;
use ahornblatt_agent_deploy::owner::owner_of;
use ahornblatt_agent_deploy::rollout::{self, pod_info, rolled_out};
use ahornblatt_k8s::{Cluster, Kind, kinds};
use serde_json::Value;

/// The annotation of a Deployment the studio scaled to zero on purpose (ADR-0140 pause).
pub const PAUSED_ANNOTATION: &str = "ahornblatt.io/paused";

use crate::agent::{AGENT_LABEL, MANAGED_BY, MANAGER};
use crate::callers::{CALLERS_KEY, CALLERS_MAP, marks_of, namespace_of_id, parse_callers};

/// One pod of an agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PodRow {
    pub name: String,
    pub phase: String,
    pub ready: bool,
    pub restarts: u64,
    /// The reason the container waits or ended with (`CrashLoopBackOff`, `ImagePullBackOff`,
    /// `OOMKilled`, …); `None` while it runs.
    pub reason: Option<String>,
    /// `status.startTime` as the API server gives it.
    pub started_at: Option<String>,
    /// The containers with their resources, usage and last termination.
    pub containers: Vec<ContainerRow>,
}

/// CPU and memory as Kubernetes quantities (`50m`, `64Mi`), each only when set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Quantities {
    pub cpu: Option<String>,
    pub memory: Option<String>,
}

/// Why a container ended last (`OOMKilled`, `Error`, …) and when.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Termination {
    pub reason: String,
    pub finished_at: Option<String>,
}

/// One container of a pod: the requests and limits of its spec, its current usage from the
/// metrics API (`None` when that is not available or has no sample yet) and its history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerRow {
    pub name: String,
    pub restarts: u64,
    pub requests: Quantities,
    pub limits: Quantities,
    pub usage: Option<Quantities>,
    pub last_termination: Option<Termination>,
}

/// The Deployment of an agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeploymentRow {
    /// The Deployment carries the annotation [`PAUSED_ANNOTATION`] (the studio paused the agent, ADR-0140).
    pub paused: bool,
    pub image: String,
    /// `sha256:…` – from the image reference, else from the image ID a pod reports.
    pub digest: Option<String>,
    pub wanted: u64,
    pub ready: u64,
    pub updated: u64,
    /// `Recreate` or `RollingUpdate`.
    pub strategy: Option<String>,
    /// The rollout of the current generation is complete and ready.
    pub rolled_out: bool,
    /// The message of the Deployment's latest condition (`ReplicaSet … has successfully
    /// progressed.`, `Deployment does not have minimum availability.`).
    pub message: Option<String>,
    pub created: Option<String>,
}

/// One port of the agent's Service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServicePortRow {
    pub name: Option<String>,
    pub port: u64,
}

/// The agent's Ingress.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IngressRow {
    pub hosts: Vec<String>,
    /// The Ingress has a `tls` section.
    pub tls: bool,
}

/// Someone who may call an agent: one entry of its `ahornblatt-callers` ConfigMap.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallerRow {
    pub spiffe_id: String,
    pub user: String,
    /// The agent whose namespace the ID names (an exact `ns/<ns>/sa/<sa>` ID of an agent
    /// namespace of the cluster); `None` for a foreign ID or a prefix.
    pub agent: Option<String>,
    /// The harness path that granted the entry automatically (ADR-0128 H13 stage 2); `None` for
    /// an entry made by hand with `agent allow`.
    pub granted_by: Option<String>,
}

/// An agent of the cluster: its namespace (with the agent labels) and what runs in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentRow {
    pub agent: String,
    pub namespace: String,
    /// The `ahornblatt.io/owner` annotation of the namespace (ADR-0128 H12).
    pub owner: Option<String>,
    /// When the namespace was created.
    pub created: Option<String>,
    pub deployment: Option<DeploymentRow>,
    pub pods: Vec<PodRow>,
    /// The metrics API answered (the usage of the containers is filled where it has a sample).
    pub metrics_available: bool,
    pub service_ports: Vec<ServicePortRow>,
    pub ingress: Option<IngressRow>,
    /// The NetworkPolicy `ahornblatt-egress` exists.
    pub egress_policy: bool,
    /// Traces of the Deployment (`--otel`); `None` when off or without a Deployment.
    pub tracing: Option<crate::workload::Tracing>,
    /// The Deployment has the events on (`--events`).
    pub events: bool,
    /// Who may call the agent, sorted by SPIFFE ID; empty without a `ahornblatt-callers` map.
    pub callers: Vec<CallerRow>,
    /// Why `callers` could not be read (the list is empty then).
    pub callers_note: Option<String>,
}

fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

fn digest_of(reference: &str) -> Option<String> {
    reference
        .split_once('@')
        .map(|(_, digest)| digest.to_owned())
}

fn quantities(value: &Value) -> Quantities {
    Quantities {
        cpu: text(&value["cpu"]),
        memory: text(&value["memory"]),
    }
}

/// The containers of a pod; `usage` is the PodMetrics object of the pod, if there is one.
fn container_rows(pod: &Value, metrics: Option<&Value>) -> Vec<ContainerRow> {
    pod["spec"]["containers"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|container| {
            let name = container["name"].as_str().unwrap_or("");
            let status = pod["status"]["containerStatuses"]
                .as_array()
                .and_then(|all| all.iter().find(|status| status["name"] == name));
            let usage = metrics
                .and_then(|metrics| metrics["containers"].as_array())
                .and_then(|all| all.iter().find(|used| used["name"] == name))
                .map(|used| quantities(&used["usage"]));
            let ended = status.map(|status| &status["lastState"]["terminated"]);
            ContainerRow {
                name: name.to_owned(),
                restarts: status
                    .and_then(|status| status["restartCount"].as_u64())
                    .unwrap_or(0),
                requests: quantities(&container["resources"]["requests"]),
                limits: quantities(&container["resources"]["limits"]),
                usage,
                last_termination: ended.and_then(|ended| {
                    Some(Termination {
                        reason: text(&ended["reason"])?,
                        finished_at: text(&ended["finishedAt"]),
                    })
                }),
            }
        })
        .collect()
}

fn pod_row(pod: &Value, metrics: Option<&Value>) -> PodRow {
    let info = pod_info(pod);
    let status = &pod["status"]["containerStatuses"][0];
    let reason = info
        .waiting
        .or_else(|| text(&status["state"]["terminated"]["reason"]));
    PodRow {
        name: info.name,
        phase: info.phase,
        ready: info.ready,
        restarts: info.restarts,
        reason,
        started_at: text(&pod["status"]["startTime"]),
        containers: container_rows(pod, metrics),
    }
}

fn deployment_row(deployment: &Value, pods: &[Value]) -> DeploymentRow {
    let image = deployment["spec"]["template"]["spec"]["containers"][0]["image"]
        .as_str()
        .unwrap_or("")
        .to_owned();
    let digest = digest_of(&image).or_else(|| {
        pods.iter()
            .find_map(|pod| digest_of(pod["status"]["containerStatuses"][0]["imageID"].as_str()?))
    });
    let status = &deployment["status"];
    let message = deployment["status"]["conditions"]
        .as_array()
        .and_then(|conditions| {
            conditions
                .iter()
                .filter(|condition| condition["message"].is_string())
                .max_by_key(|condition| {
                    condition["lastUpdateTime"]
                        .as_str()
                        .or_else(|| condition["lastTransitionTime"].as_str())
                        .unwrap_or("")
                        .to_owned()
                })
        })
        .and_then(|condition| text(&condition["message"]));
    DeploymentRow {
        paused: deployment["metadata"]["annotations"][PAUSED_ANNOTATION].is_string(),
        image,
        digest,
        wanted: deployment["spec"]["replicas"].as_u64().unwrap_or(1),
        ready: status["readyReplicas"].as_u64().unwrap_or(0),
        updated: status["updatedReplicas"].as_u64().unwrap_or(0),
        strategy: text(&deployment["spec"]["strategy"]["type"]),
        rolled_out: rolled_out(deployment),
        message,
        created: text(&deployment["metadata"]["creationTimestamp"]),
    }
}

fn read_error(what: &str, error: ahornblatt_k8s::K8sError) -> String {
    format!("{what}: {error}")
}

async fn agent_row(cluster: &Cluster, namespace: &Value) -> Result<Option<AgentRow>, String> {
    let (Some(agent), Some(name)) = (
        namespace["metadata"]["labels"][AGENT_LABEL].as_str(),
        namespace["metadata"]["name"].as_str(),
    ) else {
        return Ok(None);
    };
    let deployment = cluster
        .get(&kinds::DEPLOYMENT, Some(name), agent)
        .await
        .map_err(|error| read_error(&format!("Deployment {name}/{agent}"), error))?;
    let pods = rollout::pods(cluster, name, agent).await?;
    // The metrics API is an add-on and may be refused: no usage then, never an error.
    let metrics = cluster
        .list_served(&kinds::POD_METRICS, Some(name))
        .await
        .ok()
        .flatten();
    let service = cluster
        .get(&kinds::SERVICE, Some(name), agent)
        .await
        .map_err(|error| read_error(&format!("Service {name}/{agent}"), error))?;
    let ingress = cluster
        .get(&kinds::INGRESS, Some(name), agent)
        .await
        .map_err(|error| read_error(&format!("Ingress {name}/{agent}"), error))?;
    let egress_policy = cluster
        .get(&kinds::NETWORK_POLICY, Some(name), EGRESS_POLICY)
        .await
        .map_err(|error| read_error(&format!("NetworkPolicy {name}/{EGRESS_POLICY}"), error))?
        .is_some();
    Ok(Some(AgentRow {
        agent: agent.to_owned(),
        namespace: name.to_owned(),
        owner: owner_of(namespace),
        created: text(&namespace["metadata"]["creationTimestamp"]),
        deployment: deployment
            .as_ref()
            .map(|deployment| deployment_row(deployment, &pods)),
        pods: pods
            .iter()
            .map(|pod| {
                let used = metrics.as_ref().and_then(|all| {
                    all.iter()
                        .find(|used| used["metadata"]["name"] == pod["metadata"]["name"])
                });
                pod_row(pod, used)
            })
            .collect(),
        metrics_available: metrics.is_some(),
        service_ports: service
            .iter()
            .flat_map(|service| service["spec"]["ports"].as_array().into_iter().flatten())
            .filter_map(|port| {
                Some(ServicePortRow {
                    name: text(&port["name"]),
                    port: port["port"].as_u64()?,
                })
            })
            .collect(),
        ingress: ingress.map(|ingress| IngressRow {
            hosts: ingress["spec"]["rules"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|rule| text(&rule["host"]))
                .collect(),
            tls: ingress["spec"]["tls"]
                .as_array()
                .is_some_and(|tls| !tls.is_empty()),
        }),
        egress_policy,
        tracing: deployment.as_ref().and_then(crate::workload::tracing_of),
        events: deployment.as_ref().is_some_and(crate::workload::events_of),
        callers: Vec::new(),
        callers_note: None,
    }))
}

/// Every agent of the cluster – each namespace with the agent label and `managed-by`, one
/// that is being deleted left out – sorted by agent name and namespace.
pub async fn list(cluster: &Cluster) -> Result<Vec<AgentRow>, String> {
    let selector = format!("{AGENT_LABEL},{MANAGED_BY}={MANAGER}");
    let namespaces = cluster
        .list(&kinds::NAMESPACE, None, Some(&selector))
        .await
        .map_err(|error| error.to_string())?;
    let mut rows = Vec::new();
    for namespace in namespaces
        .iter()
        .filter(|namespace| namespace["metadata"].get("deletionTimestamp").is_none())
    {
        rows.extend(agent_row(cluster, namespace).await?);
    }
    rows.sort_by(|a, b| (&a.agent, &a.namespace).cmp(&(&b.agent, &b.namespace)));
    fill_callers(cluster, &mut rows).await;
    Ok(rows)
}

/// Reads the `ahornblatt-callers` maps of all agent namespaces with one cluster-wide list (the maps
/// carry the `managed-by` label) and keeps only those of the namespaces in `rows`. A failure or
/// a map that cannot be read becomes a note on the rows concerned, never an error of the list.
async fn fill_callers(cluster: &Cluster, rows: &mut [AgentRow]) {
    if rows.is_empty() {
        return;
    }
    let selector = format!("{MANAGED_BY}={MANAGER}");
    let maps = match cluster
        .list(&kinds::CONFIG_MAP, None, Some(&selector))
        .await
    {
        Ok(maps) => maps,
        Err(error) => {
            for row in rows.iter_mut() {
                row.callers_note = Some(format!("callers: {error}"));
            }
            return;
        }
    };
    let agents: Vec<(String, String)> = rows
        .iter()
        .map(|row| (row.namespace.clone(), row.agent.clone()))
        .collect();
    for row in rows.iter_mut() {
        let Some(map) = maps.iter().find(|map| {
            map["metadata"]["name"] == CALLERS_MAP
                && map["metadata"]["namespace"] == row.namespace.as_str()
        }) else {
            continue;
        };
        match caller_rows(map, &agents) {
            Ok(callers) => row.callers = callers,
            Err(error) => {
                row.callers_note = Some(format!(
                    "callers: ConfigMap {}/{CALLERS_MAP} {error}",
                    row.namespace
                ));
            }
        }
    }
}

fn caller_rows(map: &Value, agents: &[(String, String)]) -> Result<Vec<CallerRow>, String> {
    let mapping = map["data"][CALLERS_KEY]
        .as_str()
        .ok_or_else(|| format!("has no key {CALLERS_KEY}"))?;
    let marks = marks_of(map);
    Ok(parse_callers(mapping)?
        .into_iter()
        .map(|(spiffe_id, user)| {
            let agent = (!spiffe_id.ends_with("/*"))
                .then(|| namespace_of_id(&spiffe_id))
                .flatten()
                .and_then(|namespace| agents.iter().find(|(known, _)| known == namespace))
                .map(|(_, agent)| agent.clone());
            let granted_by = marks
                .get(&spiffe_id)
                .map(|mark| mark.strip_prefix("harness ").unwrap_or(mark).to_owned());
            CallerRow {
                spiffe_id,
                user,
                agent,
                granted_by,
            }
        })
        .collect())
}

/// The agent of `namespace` and the namespace's owner – `None` when the namespace does not
/// exist or has no agent labels (then nothing in it is ours to read or remove).
pub async fn find_agent(
    cluster: &Cluster,
    namespace: &str,
) -> Result<Option<(String, Option<String>)>, String> {
    let Some(object) = cluster
        .get(&kinds::NAMESPACE, None, namespace)
        .await
        .map_err(|error| error.to_string())?
    else {
        return Ok(None);
    };
    let labels = &object["metadata"]["labels"];
    if labels[MANAGED_BY] != MANAGER || object["metadata"].get("deletionTimestamp").is_some() {
        return Ok(None);
    }
    Ok(labels[AGENT_LABEL]
        .as_str()
        .map(|agent| (agent.to_owned(), owner_of(&object))))
}

/// The last `tail` lines of the log of `pod`; with `previous` the log of the container's earlier
/// run (empty if there was none).
pub async fn logs(
    cluster: &Cluster,
    namespace: &str,
    pod: &str,
    tail: u32,
    previous: bool,
) -> Result<String, String> {
    let log = if previous {
        cluster.pod_log_previous(namespace, pod, tail).await
    } else {
        cluster.pod_log(namespace, pod, tail).await
    };
    log.map_err(|error| error.to_string())
}

/// Streams the log of `pod` (the last `tail` lines, then new ones while `follow`) to `sink`, one
/// call per chunk of complete lines.
pub async fn logs_stream(
    cluster: &Cluster,
    namespace: &str,
    pod: &str,
    tail: u32,
    follow: bool,
    sink: impl FnMut(&str),
) -> Result<(), String> {
    cluster
        .pod_log_stream(namespace, pod, tail, follow, sink)
        .await
        .map_err(|error| error.to_string())
}

/// One object `agent undeploy` looks at.
#[derive(Debug, Clone)]
pub struct Target {
    pub label: &'static str,
    pub kind: &'static Kind,
    pub name: String,
}

/// What an undeploy of an agent would remove and keep.
#[derive(Debug, Clone)]
pub struct UndeployPlan {
    pub namespace: String,
    /// Objects that exist and are removed.
    pub found: Vec<Target>,
    /// Objects of the list that do not exist.
    pub absent: Vec<Target>,
    /// The data volume claim (`<agent>-data`) and whether it exists.
    pub claim: String,
    pub claim_exists: bool,
    /// The claim exists and stays (no `purge_data`).
    pub kept_claim: bool,
    /// The schedules the agent's harness made: they go with it, or they would call nothing.
    pub schedules: Vec<String>,
    /// Schedules calling the agent that somebody made by hand; they stay.
    pub kept_schedules: Vec<String>,
}

/// One step of an undeploy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndeployStep {
    pub kind: String,
    pub name: String,
    /// `deleted` or `absent`.
    pub outcome: &'static str,
}

/// Reads which of the objects of `agent deploy` exist in `namespace`: Deployment, Service, Ingress,
/// the ConfigMaps `ahornblatt-agent` and `ahornblatt-worker`, the NetworkPolicy `ahornblatt-egress` and, with `purge_data`,
/// the claim, and the schedules of the harness. The identity, the OpenBao role and secrets, the namespace and the callers are never
/// part of it.
pub async fn plan_undeploy(
    cluster: &Cluster,
    agent: &str,
    namespace: &str,
    purge_data: bool,
) -> Result<UndeployPlan, String> {
    const KINDS: [(&str, &Kind); 6] = [
        ("Deployment", &kinds::DEPLOYMENT),
        ("Service", &kinds::SERVICE),
        ("Ingress", &kinds::INGRESS),
        ("ConfigMap", &kinds::CONFIG_MAP),
        ("ConfigMap", &kinds::CONFIG_MAP),
        ("NetworkPolicy", &kinds::NETWORK_POLICY),
    ];
    let claim = data_claim(agent);
    let mut plan = UndeployPlan {
        namespace: namespace.to_owned(),
        found: Vec::new(),
        absent: Vec::new(),
        claim: claim.clone(),
        claim_exists: false,
        kept_claim: false,
        schedules: schedules::of_harness(cluster, agent).await?,
        kept_schedules: Vec::new(),
    };
    plan.kept_schedules = schedules::of_agent(cluster, agent)
        .await?
        .into_iter()
        .filter(|name| !plan.schedules.contains(name))
        .collect();
    let names = [
        agent.to_owned(),
        agent.to_owned(),
        agent.to_owned(),
        AGENT_MAP.to_owned(),
        ahornblatt_agent_deploy::worker::WORKER_MAP.to_owned(),
        EGRESS_POLICY.to_owned(),
    ];
    let mut targets: Vec<Target> = KINDS
        .iter()
        .zip(names)
        .map(|((label, kind), name)| Target { label, kind, name })
        .collect();
    targets.push(Target {
        label: "PersistentVolumeClaim",
        kind: &kinds::PERSISTENT_VOLUME_CLAIM,
        name: claim,
    });
    for target in targets {
        let exists = cluster
            .get(target.kind, Some(namespace), &target.name)
            .await
            .map_err(|error| format!("{} {}: {error}", target.label, target.name))?
            .is_some();
        if target.label == "PersistentVolumeClaim" {
            plan.claim_exists = exists;
            plan.kept_claim = exists && !purge_data;
            if !purge_data {
                continue;
            }
        }
        if exists {
            plan.found.push(target);
        } else {
            plan.absent.push(target);
        }
    }
    Ok(plan)
}

/// Deletes what `plan` found, each reported to `on_step` as it happens; the objects of the plan
/// that are absent are reported `absent` first.
pub async fn execute_undeploy(
    cluster: &Cluster,
    plan: &UndeployPlan,
    mut on_step: impl FnMut(&UndeployStep),
) -> Result<Vec<UndeployStep>, String> {
    let mut steps = Vec::new();
    let mut report = |step: UndeployStep| {
        on_step(&step);
        steps.push(step);
    };
    // First, so none fires at an agent that is going.
    for name in &plan.schedules {
        schedules::remove(cluster, name, &mut |_| {}).await?;
        report(UndeployStep {
            kind: "Schedule".to_owned(),
            name: name.clone(),
            outcome: "deleted",
        });
    }
    for target in &plan.absent {
        report(UndeployStep {
            kind: target.label.to_owned(),
            name: target.name.clone(),
            outcome: "absent",
        });
    }
    for target in &plan.found {
        let existed = cluster
            .delete(target.kind, Some(&plan.namespace), &target.name)
            .await
            .map_err(|error| format!("{} {}: {error}", target.label, target.name))?;
        report(UndeployStep {
            kind: target.label.to_owned(),
            name: target.name.clone(),
            outcome: if existed { "deleted" } else { "absent" },
        });
    }
    Ok(steps)
}

/// `plan_undeploy` and `execute_undeploy` in one: what the studio does.
pub async fn undeploy(
    cluster: &Cluster,
    agent: &str,
    namespace: &str,
    purge_data: bool,
) -> Result<Vec<UndeployStep>, String> {
    let plan = plan_undeploy(cluster, agent, namespace, purge_data).await?;
    execute_undeploy(cluster, &plan, |_| {}).await
}
