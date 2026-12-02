//! Waiting for the rollout of an agent's Deployment (ADR-0128 addendum H11, step 4): ready
//! replicas, the pods (phase, restarts, waiting reason), fatal waiting states and the recent
//! Events of the pods, reported through a callback while it waits. Shared by `agent deploy` and
//! the studio's Deploy.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use ahornblatt_k8s::{Cluster, kinds};
use serde_json::Value;

use crate::names::AGENT_LABEL;

/// The waiting reasons that will not go away by waiting.
pub const FATAL: &[&str] = &[
    "CrashLoopBackOff",
    "ImagePullBackOff",
    "ErrImagePull",
    "InvalidImageName",
    "CreateContainerConfigError",
    "CreateContainerError",
];
const POLL: Duration = Duration::from_millis(250);
/// The Events kept for the pods of one wait.
const EVENT_LINES: usize = 8;

pub fn selector(agent: &str) -> String {
    format!("app.kubernetes.io/name=ahornblatt,{AGENT_LABEL}={agent}")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PodInfo {
    pub name: String,
    pub phase: String,
    pub ready: bool,
    pub restarts: u64,
    pub waiting: Option<String>,
}

pub fn pod_info(pod: &Value) -> PodInfo {
    let status = &pod["status"]["containerStatuses"][0];
    PodInfo {
        name: pod["metadata"]["name"].as_str().unwrap_or("").to_owned(),
        phase: pod["status"]["phase"]
            .as_str()
            .unwrap_or("Unknown")
            .to_owned(),
        ready: status["ready"].as_bool().unwrap_or(false),
        restarts: status["restartCount"].as_u64().unwrap_or(0),
        waiting: status["state"]["waiting"]["reason"]
            .as_str()
            .map(str::to_owned),
    }
}

/// The Deployment has rolled out its generation and its pod is ready.
pub fn rolled_out(deployment: &Value) -> bool {
    let status = &deployment["status"];
    let wanted = deployment["spec"]["replicas"].as_u64().unwrap_or(1);
    status["observedGeneration"].as_u64().unwrap_or(0)
        >= deployment["metadata"]["generation"].as_u64().unwrap_or(0)
        && status["updatedReplicas"].as_u64().unwrap_or(0) >= wanted
        && status["readyReplicas"].as_u64().unwrap_or(0) >= wanted
        && status["replicas"].as_u64().unwrap_or(0)
            == status["updatedReplicas"].as_u64().unwrap_or(0)
}

/// The pods of the agent, oldest first.
pub async fn pods(cluster: &Cluster, namespace: &str, agent: &str) -> Result<Vec<Value>, String> {
    let mut pods = cluster
        .list(&kinds::POD, Some(namespace), Some(&selector(agent)))
        .await
        .map_err(|error| error.to_string())?;
    pods.sort_by_key(|pod| {
        pod["metadata"]["creationTimestamp"]
            .as_str()
            .unwrap_or("")
            .to_owned()
    });
    Ok(pods)
}

/// The pod of the Deployment that was made last.
pub async fn current_pod(
    cluster: &Cluster,
    namespace: &str,
    agent: &str,
) -> Result<Option<Value>, String> {
    Ok(pods(cluster, namespace, agent).await?.pop())
}

/// One pod as the studio shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PodState {
    pub name: String,
    pub phase: String,
    pub restarts: u64,
    pub reason: Option<String>,
}

/// The state of the rollout at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rollout {
    pub ready: u64,
    pub wanted: u64,
    pub pods: Vec<PodState>,
}

/// What the wait reports while it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// The state changed.
    State(Rollout),
    /// A recent Event of a pod, as one line (each is reported once).
    Event(String),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Waited {
    Ready,
    /// A fatal waiting state of the pod, or `/health` never answered ok: the reason.
    Failed(String),
    /// Not ready in time: the last state.
    TimedOut(String),
}

/// The recent Events of the pods `names`, oldest first, as `Type Reason: message (pod name)`.
pub async fn pod_events(cluster: &Cluster, namespace: &str, names: &[String]) -> Vec<String> {
    let Ok(mut events) = cluster.list(&kinds::EVENT, Some(namespace), None).await else {
        return Vec::new();
    };
    events.retain(|event| {
        event["involvedObject"]["kind"].as_str().unwrap_or("Pod") == "Pod"
            && event["involvedObject"]["name"]
                .as_str()
                .is_some_and(|name| names.iter().any(|pod| pod == name))
    });
    events.sort_by_key(|event| {
        event["lastTimestamp"]
            .as_str()
            .or(event["eventTime"].as_str())
            .unwrap_or("")
            .to_owned()
    });
    let skip = events.len().saturating_sub(EVENT_LINES);
    events
        .iter()
        .skip(skip)
        .map(|event| {
            format!(
                "{} {}: {} (pod {})",
                event["type"].as_str().unwrap_or("Normal"),
                event["reason"].as_str().unwrap_or(""),
                event["message"].as_str().unwrap_or("").trim(),
                event["involvedObject"]["name"].as_str().unwrap_or("")
            )
        })
        .collect()
}

/// Waits for the rollout, then for `/health` through the API server's service proxy (`port`).
/// `on_step` hears of every change of the state and of new Events of the pods.
pub async fn wait(
    cluster: &Cluster,
    namespace: &str,
    agent: &str,
    port: u16,
    timeout: Duration,
    on_step: &mut impl FnMut(Step),
) -> Result<Waited, String> {
    let started = Instant::now();
    let health =
        format!("/api/v1/namespaces/{namespace}/services/http:{agent}:{port}/proxy/health");
    let mut state = "no pod yet".to_owned();
    let mut last: Option<Rollout> = None;
    let mut seen = BTreeSet::new();
    loop {
        let deployment = cluster
            .get(&kinds::DEPLOYMENT, Some(namespace), agent)
            .await
            .map_err(|error| format!("Deployment {agent}: {error}"))?
            .ok_or_else(|| format!("Deployment {agent} disappeared"))?;
        let all = pods(cluster, namespace, agent).await?;
        let infos: Vec<PodInfo> = all.iter().map(pod_info).collect();
        let rollout = Rollout {
            ready: deployment["status"]["readyReplicas"].as_u64().unwrap_or(0),
            wanted: deployment["spec"]["replicas"].as_u64().unwrap_or(1),
            pods: infos
                .iter()
                .map(|info| PodState {
                    name: info.name.clone(),
                    phase: info.phase.clone(),
                    restarts: info.restarts,
                    reason: info.waiting.clone(),
                })
                .collect(),
        };
        let changed = last.as_ref() != Some(&rollout);
        let names: Vec<String> = infos.iter().map(|info| info.name.clone()).collect();
        let events = if changed && !names.is_empty() {
            pod_events(cluster, namespace, &names).await
        } else {
            Vec::new()
        };
        let newest = infos.last();
        let fatal = newest
            .and_then(|info| {
                info.waiting
                    .as_deref()
                    .filter(|r| FATAL.contains(r))
                    .map(|r| (info, r))
            })
            .map(|(info, reason)| {
                format!("pod {}: {reason} ({} restart(s))", info.name, info.restarts)
            });
        if let Some(info) = newest {
            state = format!(
                "pod {}: {}, {}ready, {} restart(s){}",
                info.name,
                info.phase,
                if info.ready { "" } else { "not " },
                info.restarts,
                info.waiting
                    .as_ref()
                    .map(|reason| format!(", waiting: {reason}"))
                    .unwrap_or_default()
            );
        }
        for line in events {
            if seen.insert(line.clone()) {
                on_step(Step::Event(line));
            }
        }
        if changed {
            last = Some(rollout.clone());
            on_step(Step::State(rollout));
        }
        if let Some(reason) = fatal {
            return Ok(Waited::Failed(reason));
        }
        if rolled_out(&deployment) {
            match cluster.raw("GET", &health, &[], None).await {
                Ok((200, _)) => return Ok(Waited::Ready),
                Ok((status, _)) => state = format!("/health answers HTTP {status}"),
                Err(error) => state = format!("/health is not reachable: {error}"),
            }
        }
        if started.elapsed() >= timeout {
            return Ok(Waited::TimedOut(format!(
                "not ready after {} s ({state})",
                timeout.as_secs()
            )));
        }
        tokio::time::sleep(POLL).await;
    }
}
