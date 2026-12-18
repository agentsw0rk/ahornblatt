//! Automatic call grants (ADR-0128 H13, stage 2): deploying a harness that calls other harnesses
//! (`"url": "harness:<name>"` in `agent_tools`) admits it at every target the way `agent allow`
//! does – the target's `ahornblatt-callers` gets the caller's SPIFFE ID (user: the caller's name) and
//! its NetworkPolicy the caller's namespace. Nothing here prints: every target yields one [`Grant`].
//!
//! - **Owner (H12).** The caller and the target must belong to the same project repository (the
//!   part of the owner annotation before `#`); a target without an owner is granted too and the
//!   line says so; a target of another owner is never changed ([`GrantOutcome::RefusedOwner`]).
//! - **Pending.** A target without a namespace with the agent labels is not touched
//!   ([`GrantOutcome::Pending`]); [`admit_callers`] admits the callers that reference a target
//!   once it is prepared or deployed.
//! - **Marks.** An automatic entry carries a mark in the annotation [`GRANTED_BY`] of the
//!   target's `ahornblatt-callers`; [`grant_callees`] withdraws the marked entries of the caller at
//!   targets (of the same owner) that its harness no longer references. Entries made with
//!   `agent allow` have no mark and are never withdrawn.

use std::collections::BTreeSet;
use std::path::Path;

use ahornblatt_agent_deploy::gather::find_agent_namespace;
use ahornblatt_agent_tree::{HarnessLinks, harness_references, worker_source};
use ahornblatt_k8s::{Cluster, Outcome};
use ahornblatt_spec::Harness;

use crate::agent::agents;
use crate::callers::{
    CALLERS_MAP, Callers, NETWORK_POLICY, ensure_policy, ports_of, read_callers, read_marks,
    write_callers,
};
use crate::settings::Settings;
use crate::spire;

/// What happened at one target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrantOutcome {
    /// The caller was admitted.
    Granted,
    /// The caller was admitted before (automatically or by hand).
    Unchanged,
    /// The target is not prepared yet: nothing was recorded.
    Pending,
    /// The target belongs to another owner: not changed.
    RefusedOwner,
    /// The caller's automatic entry was removed (the harness does not reference the target any more).
    Withdrawn,
}

impl GrantOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Granted => "granted",
            Self::Unchanged => "unchanged",
            Self::Pending => "pending",
            Self::RefusedOwner => "refused_owner",
            Self::Withdrawn => "withdrawn",
        }
    }
}

/// One grant: `target` is the agent whose callers were looked at; `line` is what the CLI prints
/// and the studio shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grant {
    pub target: String,
    pub outcome: GrantOutcome,
    pub line: String,
}

/// The project repository of an owner value `<repository>#<harness path>`.
fn project_of(owner: &str) -> &str {
    owner.split_once('#').map_or(owner, |(project, _)| project)
}

/// Whether an agent of `caller`'s owner may be changed for it: same project, or the agent has no
/// owner. A caller without an owner only reaches agents without one.
fn may_change(caller: Option<&str>, target: Option<&str>) -> bool {
    match (caller, target) {
        (_, None) => true,
        (Some(caller), Some(target)) => project_of(caller) == project_of(target),
        (None, Some(_)) => false,
    }
}

fn word(outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::Created => "created",
        Outcome::Updated => "updated",
        Outcome::Unchanged => "unchanged",
    }
}

/// An agent of the cluster: where it lives and who owns it.
struct Placed {
    agent: String,
    namespace: String,
    owner: Option<String>,
}

async fn placed(cluster: &Cluster, agent: &str) -> Result<Option<Placed>, String> {
    Ok(find_agent_namespace(cluster, agent)
        .await?
        .map(|(namespace, owner)| Placed {
            agent: agent.to_owned(),
            namespace,
            owner,
        }))
}

/// The caller: its harness file, its identity and where it lives in the cluster.
struct Caller {
    links: HarnessLinks,
    harness: Harness,
    placed: Placed,
    mark: String,
}

async fn caller_of(cluster: &Cluster, harness_file: &Path) -> Result<Option<Caller>, String> {
    let links = HarnessLinks::for_harness_file(harness_file)?;
    let text = std::fs::read_to_string(harness_file)
        .map_err(|error| format!("{}: {error}", harness_file.display()))?;
    let harness = Harness::parse_named(&harness_file.display().to_string(), &text)?;
    let identity = links
        .identity_of(&harness)
        .map_err(|message| format!("{}: {message}", harness_file.display()))?;
    let mark = format!("harness {}", links.relative(harness_file));
    Ok(placed(cluster, &identity.name).await?.map(|placed| Caller {
        links,
        harness,
        placed,
        mark,
    }))
}

fn spec_file_of(harness_file: &Path, harness: &Harness) -> std::path::PathBuf {
    harness_file
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(&harness.spec)
}

/// The harnesses `harness` calls: those its spec tree references, or for a worker (it has no
/// spec) the `harness:` targets in `agent_tools` of its envelope, a pool's members included
/// (ADR-0142 stage 5). `None`: there is no spec to read.
fn references_of(
    file: &Path,
    harness: &Harness,
    links: &HarnessLinks,
) -> Result<Option<Vec<String>>, String> {
    if harness.is_worker() {
        let source = worker_source(file, harness, links)?;
        let mut names = Vec::new();
        for member in &source.members {
            for target in &member.envelope.agent_tools {
                if let Some(name) = target.strip_prefix("harness:")
                    && !names.iter().any(|known| known == name)
                {
                    names.push(name.to_owned());
                }
            }
        }
        return Ok(Some(names));
    }
    let spec_file = spec_file_of(file, harness);
    if !spec_file.is_file() {
        return Ok(None);
    }
    Ok(Some(harness_references(&spec_file)?))
}

/// Admits `id` (user `user`) at `target`: the entry, the mark if the entry is new, the policy.
async fn admit(
    cluster: &Cluster,
    target: &Placed,
    id: &str,
    user: &str,
    mark: &str,
) -> Result<(GrantOutcome, String), String> {
    let namespace = target.namespace.as_str();
    let mut callers = read_callers(cluster, namespace).await?.unwrap_or_default();
    let mut marks = read_marks(cluster, namespace).await?;
    let outcome = if callers.contains_key(id) {
        // Refresh the mark of an automatic entry; an entry by hand stays without one.
        if marks.contains_key(id) {
            marks.insert(id.to_owned(), mark.to_owned());
        }
        GrantOutcome::Unchanged
    } else {
        callers.insert(id.to_owned(), user.to_owned());
        marks.insert(id.to_owned(), mark.to_owned());
        GrantOutcome::Granted
    };
    let map = write_callers(cluster, namespace, &callers, &marks).await?;
    let ports = ports_of(cluster, namespace, &target.agent).await;
    let policy = ensure_policy(cluster, &target.agent, namespace, &callers, ports).await?;
    let agent = &target.agent;
    let line = match outcome {
        GrantOutcome::Granted => format!(
            "granted: {agent} allows {id} as user {user} (ConfigMap {namespace}/{CALLERS_MAP}: {}; NetworkPolicy {namespace}/{NETWORK_POLICY}: {}){}",
            word(map),
            word(policy),
            if target.owner.is_none() {
                format!("; note: namespace {namespace} has no owner")
            } else {
                String::new()
            }
        ),
        _ if marks.contains_key(id) => format!("unchanged: {agent} already allows {id}"),
        _ => format!("unchanged: {agent} already allows {id} (allowed by hand)"),
    };
    Ok((outcome, line))
}

/// The grants of `caller` at `target`, the owner rule applied; `for_caller` names the caller
/// in the refusal when the target is the one being prepared.
async fn grant_at(
    cluster: &Cluster,
    caller: &Placed,
    mark: &str,
    id: &str,
    target: &Placed,
    for_caller: bool,
) -> Result<Grant, String> {
    if !may_change(caller.owner.as_deref(), target.owner.as_deref()) {
        let owner = target.owner.as_deref().unwrap_or_default();
        return Ok(Grant {
            target: target.agent.clone(),
            outcome: GrantOutcome::RefusedOwner,
            line: format!(
                "not granted: {} belongs to {owner}{}",
                target.agent,
                if for_caller {
                    format!(" (caller {})", caller.agent)
                } else {
                    String::new()
                }
            ),
        });
    }
    let (outcome, line) = admit(cluster, target, id, &caller.agent, mark).await?;
    Ok(Grant {
        target: target.agent.clone(),
        outcome,
        line,
    })
}

/// Deploying `harness_file` (its agent is prepared in the cluster): grants the caller at every
/// harness its spec tree references and withdraws the automatic grants of references that are
/// gone. `on_grant` hears of each grant right after it was written. `Err` means nothing could
/// be decided (the tree or a reference cannot be read, the trust domain is unknown): nothing is
/// withdrawn then. A failure while writing stops there; what was granted stays.
pub async fn grant_callees(
    cluster: &Cluster,
    settings: &Settings,
    harness_file: &Path,
    on_grant: &mut impl FnMut(&Grant),
) -> Result<Vec<Grant>, String> {
    let Some(caller) = caller_of(cluster, harness_file).await? else {
        return Ok(Vec::new());
    };
    // Without the spec nothing is known about the references: grant nothing, withdraw nothing.
    let Some(references) = references_of(harness_file, &caller.harness, &caller.links)? else {
        return Ok(Vec::new());
    };
    let identities = references
        .iter()
        .map(|name| caller.links.resolve_identity(name))
        .collect::<Result<Vec<_>, _>>()?;
    let referenced: BTreeSet<&str> = identities.iter().map(|i| i.name.as_str()).collect();
    let mut grants = Vec::new();
    let mut report = |grant: Grant, grants: &mut Vec<Grant>| {
        on_grant(&grant);
        grants.push(grant);
    };
    let others = agents(cluster).await?;
    // Without references there is nothing to grant: look for marks to withdraw only then, so a
    // harness that calls nobody does not need the trust domain.
    if references.is_empty() {
        let mut any = false;
        for (agent, namespace) in &others {
            if *agent != caller.placed.agent && !read_marks(cluster, namespace).await?.is_empty() {
                any = true;
                break;
            }
        }
        if !any {
            return Ok(grants);
        }
    }
    let domain = spire::trust_domain(cluster, settings).await?;
    let id = spire::spiffe_id(&domain, &caller.placed.namespace, &caller.placed.agent);
    for identity in &identities {
        let grant = match placed(cluster, &identity.name).await? {
            None => Grant {
                target: identity.name.clone(),
                outcome: GrantOutcome::Pending,
                line: format!("pending: {} is not prepared yet", identity.name),
            },
            Some(target) => {
                grant_at(cluster, &caller.placed, &caller.mark, &id, &target, false).await?
            }
        };
        report(grant, &mut grants);
    }
    for (agent, namespace) in others {
        if agent == caller.placed.agent || referenced.contains(agent.as_str()) {
            continue;
        }
        let mut marks = read_marks(cluster, &namespace).await?;
        if !marks.contains_key(&id) {
            continue;
        }
        let target = placed(cluster, &agent).await?;
        let Some(target) = target else { continue };
        if !may_change(caller.placed.owner.as_deref(), target.owner.as_deref()) {
            continue;
        }
        let mut callers: Callers = read_callers(cluster, &namespace).await?.unwrap_or_default();
        callers.remove(&id);
        marks.remove(&id);
        write_callers(cluster, &namespace, &callers, &marks).await?;
        let ports = ports_of(cluster, &namespace, &agent).await;
        ensure_policy(cluster, &agent, &namespace, &callers, ports).await?;
        report(
            Grant {
                target: agent.clone(),
                outcome: GrantOutcome::Withdrawn,
                line: format!(
                    "withdrawn: {agent} no longer allows {id} (its harness does not reference {agent} any more)"
                ),
            },
            &mut grants,
        );
    }
    Ok(grants)
}

/// A target has been prepared or deployed (`harness_file` is its harness): admits every harness
/// of the workspace whose spec tree references it and whose agent is prepared, the owner rule
/// applied. Nothing happens if the target itself is not prepared.
pub async fn admit_callers(
    cluster: &Cluster,
    settings: &Settings,
    harness_file: &Path,
    on_grant: &mut impl FnMut(&Grant),
) -> Result<Vec<Grant>, String> {
    let Some(target_caller) = caller_of(cluster, harness_file).await? else {
        return Ok(Vec::new());
    };
    let target = &target_caller.placed;
    let links = &target_caller.links;
    let mut pending = Vec::new();
    for (file, harness) in links.harnesses() {
        if harness.name == target_caller.harness.name {
            continue;
        }
        let Ok(Some(references)) = references_of(file, harness, links) else {
            continue;
        };
        if !references.contains(&target_caller.harness.name) {
            continue;
        }
        let Ok(identity) = links.identity_of(harness) else {
            continue;
        };
        if let Some(caller) = placed(cluster, &identity.name).await? {
            pending.push((caller, format!("harness {}", links.relative(file))));
        }
    }
    let mut grants = Vec::new();
    if pending.is_empty() {
        return Ok(grants);
    }
    let domain = spire::trust_domain(cluster, settings).await?;
    for (caller, mark) in pending {
        let id = spire::spiffe_id(&domain, &caller.namespace, &caller.agent);
        let grant = grant_at(cluster, &caller, &mark, &id, target, true).await?;
        on_grant(&grant);
        grants.push(grant);
    }
    Ok(grants)
}
