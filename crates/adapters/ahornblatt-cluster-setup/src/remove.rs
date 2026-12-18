//! `agent remove` as library code (F14.43): what is removed with an agent – the schedules that
//! call it, its namespace with
//! everything in it, its entry in the callers of the agents that allow it, its OpenBao role and
//! policy and, on request, its secrets – read first by [`plan`], done by [`execute`]. The
//! CLI prints and asks, the studio shows the plan as a confirmation.

use ahornblatt_k8s::{Cluster, Outcome, kinds};

use crate::agent::{self, kv_prefix, role_name};
use crate::callers::{
    CALLERS_MAP, NETWORK_POLICY, describe_namespaces, ensure_policy, ports_of, read_callers,
    read_marks, write_callers,
};
use crate::schedules;
use crate::services::Services;

/// What removing an agent would delete and keep.
#[derive(Debug, Clone)]
pub struct RemovePlan {
    pub agent: String,
    /// The agent's namespace; `None` when only OpenBao remnants are left.
    pub namespace: Option<String>,
    /// The namespace holds the agent's Deployment.
    pub deployed: bool,
    /// The name of the OpenBao role and policy.
    pub role: String,
    pub jwt_mount: String,
    pub role_exists: bool,
    pub policy_exists: bool,
    /// `<kv>/agents/<agent>/`.
    pub secrets_path: String,
    /// The keys under `secrets_path`.
    pub secrets: Vec<String>,
    /// The other agents (`(agent, namespace)`) that allow this one to call them: they keep an
    /// entry that would dangle.
    pub allowing: Vec<(String, String)>,
    /// The schedules that call the agent, from its harness or made by hand: they go with it.
    pub schedules: Vec<String>,
}

/// One thing `execute` did; `line` is what the CLI prints.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoveStep {
    /// `Schedule`, `Namespace`, `ConfigMap`, `NetworkPolicy`, `OpenBao role`, `OpenBao policy` or
    /// `OpenBao secrets`.
    pub kind: String,
    pub name: String,
    pub line: String,
}

/// Reads what exists of `agent` (needs the OpenBao token). `Err` when nothing of it exists.
pub async fn plan(services: &Services, agent: &str) -> Result<RemovePlan, String> {
    agent::validate_name(agent)?;
    let settings = &services.settings;
    let bao = services.admin()?;
    let namespace = agent::find_namespace(&services.cluster, agent).await?;
    let role = role_name(agent);
    let role_exists = bao
        .read_jwt_role(&settings.jwt_mount, &role)
        .await
        .map_err(|error| error.to_string())?
        .is_some();
    let policy_exists = bao
        .read_policy(&role)
        .await
        .map_err(|error| error.to_string())?
        .is_some();
    let secrets = bao
        .kv_list(&settings.kv_mount, &kv_prefix(agent))
        .await
        .map_err(|error| error.to_string())?;
    let allowing = match &namespace {
        Some(namespace) => allowing(&services.cluster, agent, namespace).await?,
        None => Vec::new(),
    };
    let schedules = schedules::of_agent(&services.cluster, agent).await?;
    if namespace.is_none()
        && !role_exists
        && !policy_exists
        && secrets.is_empty()
        && schedules.is_empty()
    {
        return Err(format!("agent {agent} not found"));
    }
    let deployed = match &namespace {
        Some(namespace) => matches!(
            services
                .cluster
                .get(&kinds::DEPLOYMENT, Some(namespace), agent)
                .await,
            Ok(Some(_))
        ),
        None => false,
    };
    Ok(RemovePlan {
        agent: agent.to_owned(),
        namespace,
        deployed,
        role,
        jwt_mount: settings.jwt_mount.clone(),
        role_exists,
        policy_exists,
        secrets_path: format!("{}/{}/", settings.kv_mount, kv_prefix(agent)),
        secrets,
        allowing,
        schedules,
    })
}

/// Deletes what `plan` found, each step reported to `on_step` as it happens: the namespace, the
/// removed agent's entry at the agents that allow it, the OpenBao role and policy and, with
/// `purge_secrets`, every version of the agent's secrets.
pub async fn execute(
    services: &Services,
    plan: &RemovePlan,
    purge_secrets: bool,
    mut on_step: impl FnMut(&RemoveStep),
) -> Result<Vec<RemoveStep>, String> {
    let mut steps = Vec::new();
    let mut report = |kind: &str, name: String, line: String| {
        let step = RemoveStep {
            kind: kind.to_owned(),
            name,
            line,
        };
        on_step(&step);
        steps.push(step);
    };
    let agent = plan.agent.as_str();
    // Before the namespace: releasing a schedule's caller entry needs it.
    for name in &plan.schedules {
        schedules::remove(&services.cluster, name, &mut |_| {}).await?;
        report(
            "Schedule",
            name.clone(),
            format!("schedule {name}: deleted"),
        );
    }
    if let Some(namespace) = &plan.namespace {
        services
            .cluster
            .delete(&kinds::NAMESPACE, None, namespace)
            .await
            .map_err(|error| format!("namespace {namespace}: {error}"))?;
        report(
            "Namespace",
            namespace.clone(),
            format!("namespace {namespace}: deleted"),
        );
        for (other, other_ns) in &plan.allowing {
            for (kind, name, line) in
                forget(&services.cluster, (agent, namespace), (other, other_ns)).await?
            {
                report(kind, name, line);
            }
        }
    }
    let bao = services.admin()?;
    if plan.role_exists {
        bao.delete_jwt_role(&plan.jwt_mount, &plan.role)
            .await
            .map_err(|error| format!("OpenBao role {}: {error}", plan.role))?;
        report(
            "OpenBao role",
            plan.role.clone(),
            format!("OpenBao role {}: deleted", plan.role),
        );
    }
    if plan.policy_exists {
        bao.delete_policy(&plan.role)
            .await
            .map_err(|error| format!("OpenBao policy {}: {error}", plan.role))?;
        report(
            "OpenBao policy",
            plan.role.clone(),
            format!("OpenBao policy {}: deleted", plan.role),
        );
    }
    if purge_secrets {
        let removed = bao
            .kv_delete_tree(&services.settings.kv_mount, &kv_prefix(agent))
            .await
            .map_err(|error| format!("secrets of {agent}: {error}"))?;
        report(
            "OpenBao secrets",
            plan.secrets_path.clone(),
            format!("secrets of {agent}: {} deleted", removed.len()),
        );
    }
    Ok(steps)
}

/// The other agents that allow `removed` to call them: `(agent, namespace)`.
pub async fn allowing(
    cluster: &Cluster,
    removed: &str,
    removed_ns: &str,
) -> Result<Vec<(String, String)>, String> {
    let suffix = format!("/ns/{removed_ns}/sa/{removed}");
    let mut found = Vec::new();
    for (name, namespace) in agent::agents(cluster).await? {
        if name != removed
            && let Some(callers) = read_callers(cluster, &namespace).await?
            && callers.keys().any(|id| id.ends_with(&suffix))
        {
            found.push((name, namespace));
        }
    }
    Ok(found)
}

/// Drops the entries of the removed agent from the callers of `agent` and fits its NetworkPolicy:
/// `(kind, name, line)` of the two writes.
async fn forget(
    cluster: &Cluster,
    removed: (&str, &str),
    (agent, namespace): (&str, &str),
) -> Result<Vec<(&'static str, String, String)>, String> {
    let suffix = format!("/ns/{}/sa/{}", removed.1, removed.0);
    let Some(mut callers) = read_callers(cluster, namespace).await? else {
        return Ok(Vec::new());
    };
    callers.retain(|id, _| !id.ends_with(&suffix));
    let marks = read_marks(cluster, namespace).await?;
    write_callers(cluster, namespace, &callers, &marks).await?;
    let (http, mtls) = ports_of(cluster, namespace, agent).await;
    let outcome = ensure_policy(cluster, agent, namespace, &callers, (http, mtls)).await?;
    let word = match outcome {
        Outcome::Created => "created",
        Outcome::Updated => "updated",
        Outcome::Unchanged => "unchanged",
    };
    Ok(vec![
        (
            "ConfigMap",
            format!("{namespace}/{CALLERS_MAP}"),
            format!(
                "ConfigMap {namespace}/{CALLERS_MAP}: {} removed from the callers of {agent}",
                removed.0
            ),
        ),
        (
            "NetworkPolicy",
            format!("{namespace}/{NETWORK_POLICY}"),
            format!(
                "NetworkPolicy {namespace}/{NETWORK_POLICY} (port {mtls} from {}; port {http} from anywhere): {word}",
                describe_namespaces(&callers)
            ),
        ),
    ])
}
