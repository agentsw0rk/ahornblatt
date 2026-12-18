//! The objects of a harness (ADR-0128 addendum H11): what `agent deploy --harness` renders, for a
//! caller that must not talk to OpenBao – the studio. The harness's settings and the facts read
//! from the cluster become a [`DeployInput`]; an agent that is not prepared yet is rendered with
//! the defaults that are well defined, and the notes say so.

use ahornblatt_k8s::Cluster;
use serde_json::Value;

use crate::callers::{Callers, read_callers};
use crate::config::{OpenBaoSettings, default_config, token_mapping, variables_of};
use crate::env::parse_env;
use crate::gather::{current_config, find_agent_namespace};
use crate::names::TOKEN_VARIABLE;
use crate::worker::{WorkerDeploy, WorkerMember, worker_deploy};
use crate::{DeployInput, DeploySettings, render};
use ahornblatt_spec::{ClusterIdentity, Harness};

/// The service's port without a `port` in the harness (`SERVER_PORT` of a generated service).
pub const DEFAULT_PORT: u16 = 8080;
/// The port of the SPIFFE mTLS listener.
pub const DEFAULT_MTLS_PORT: u16 = 8443;

/// What the cluster says about the agent; every field is "unknown" without a cluster.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClusterFacts {
    /// The namespace with the agent's labels (`agent add` made it); `None`: not prepared.
    pub namespace: Option<String>,
    /// The owner the namespace names (`ahornblatt.io/owner`, ADR-0128 H12), if it has one.
    pub owner: Option<String>,
    /// The text of the agent's `ahornblatt.toml` in the cluster.
    pub config: Option<String>,
    /// The current `ahornblatt-callers`; `None` if the ConfigMap does not exist (or is unknown).
    pub callers: Option<Callers>,
    /// The current `ahornblatt-users`; `None` if the ConfigMap does not exist (or is unknown).
    pub users: Option<crate::users::Users>,
    /// The identity service: `(AHORNBLATT_IDENTITY_URL, its SPIFFE ID)`, if it is installed.
    /// Not read by [`read_facts`] (the SPIFFE ID needs the trust domain): the caller sets it.
    pub identity: Option<(String, String)>,
    /// The agent's spec lists tools that need an approval (`approval.tools`, ADR-0149), so the pod
    /// gets a checkpoint store. Not read from the cluster: the caller sets it ([`needs_checkpoints`]).
    pub checkpoints: bool,
    /// Why the cluster could not be read, if it could not.
    pub problem: Option<String>,
}

/// Does the spec at `spec_file` list tools that need an approval (`approval.tools`, ADR-0149)?
/// An unreadable or invalid spec says no: the deploy reports such a spec elsewhere.
pub fn needs_checkpoints(spec_file: &std::path::Path) -> bool {
    use ahornblatt_spec::{AgentSpec, AgentSpecExt};
    std::fs::read_to_string(spec_file)
        .ok()
        .and_then(|text| AgentSpec::from_json(&text).ok())
        .is_some_and(|spec| !spec.approval_tools().is_empty())
}

/// Reads what the render depends on. Never fails: a cluster that cannot be read is a `problem`.
pub async fn read_facts(cluster: &Cluster, agent: &str) -> ClusterFacts {
    let mut facts = ClusterFacts::default();
    match find_agent_namespace(cluster, agent).await {
        Ok(Some((namespace, owner))) => {
            facts.owner = owner;
            match current_config(cluster, &namespace).await {
                Ok(config) => facts.config = config,
                Err(error) => facts.problem = Some(error),
            }
            match read_callers(cluster, &namespace).await {
                Ok(callers) => facts.callers = callers,
                Err(error) => {
                    facts.problem.get_or_insert(error);
                }
            }
            match crate::users::read_users(cluster, &namespace).await {
                Ok(users) => facts.users = users,
                Err(error) => {
                    facts.problem.get_or_insert(error);
                }
            }
            facts.namespace = Some(namespace);
        }
        Ok(None) => {}
        Err(error) => facts.problem = Some(error),
    }
    facts
}

/// Whether `agent add` has prepared the agent: the namespace with the agent labels, its
/// configuration and the mapping of `AHORNBLATT_SERVER_TOKEN` in it. The error says what is missing.
pub fn prepared(facts: &ClusterFacts) -> Result<(), String> {
    if facts.namespace.is_none() {
        return Err("no namespace with the agent labels".to_owned());
    }
    let Some(config) = &facts.config else {
        return Err("no configuration".to_owned());
    };
    if !variables_of(config).contains_key(TOKEN_VARIABLE) {
        return Err(format!(
            "{TOKEN_VARIABLE} is not mapped in the configuration"
        ));
    }
    Ok(())
}

/// The rendered objects and what to tell about them.
#[derive(Debug, Clone)]
pub struct Rendered {
    pub objects: Vec<Value>,
    pub namespace: String,
    /// The agent is prepared in the cluster (namespace, configuration).
    pub prepared: bool,
    /// What is worth saying: defaults that were used, objects that are left out.
    pub notes: Vec<String>,
}

impl Rendered {
    /// Adds the NetworkPolicy `ahornblatt-egress` of `plan` (from [`gather_egress`]) as the last
    /// object, as `render` puts it, and the plan's warnings and notes to `notes`.
    pub fn add_egress(&mut self, plan: crate::egress::Plan) {
        self.notes.extend(plan.warnings);
        self.notes.extend(plan.notes);
        self.objects.push(plan.policy);
    }
}

/// The spec tree of a harness whose egress is derived: the root spec file and, to resolve its
/// `harness:<name>` references, the links of the harness file (ADR-0128 H13).
pub struct EgressSource<'a> {
    /// Strict mode, the cluster's ranges and DNS pods ([`egress_options`]).
    pub options: crate::egress::EgressOptions,
    /// The root spec.
    pub spec_file: &'a std::path::Path,
    /// The workspace's harnesses; `None` leaves references unresolved (an error if there are any).
    pub links: Option<ahornblatt_agent_tree::HarnessLinks>,
}

/// The egress policy of a harness with `egress: true` – what `agent deploy --egress` derives:
/// the destinations of the agent tree at `source.spec_file` (the harness's `spec`, resolved by the
/// caller), the harness's `env` and the OpenBao address of the agent's configuration, then the
/// policy with what the cluster says about services and the `resolver`'s addresses, with the
/// default settings of `agent deploy --egress`. `None` when the harness has no `egress`. An error
/// (the tree cannot be read, `env` is invalid) means the policy cannot be made.
pub async fn gather_egress(
    cluster: &Cluster,
    resolver: &crate::egress::Resolver,
    harness: &Harness,
    source: EgressSource<'_>,
    identity: &ClusterIdentity,
    facts: &ClusterFacts,
    openbao: &OpenBaoSettings,
) -> Result<Option<crate::egress::Plan>, String> {
    if !harness.egress {
        return Ok(None);
    }
    let derived = derive_destinations(
        harness,
        source.spec_file,
        source.links,
        identity,
        facts,
        openbao,
    )?;
    let mut plan = crate::egress::plan(
        cluster,
        resolver,
        identity.name.as_str(),
        &derived.namespace,
        &derived.destinations,
        &source.options,
    )
    .await;
    plan.warnings.splice(0..0, derived.warnings);
    Ok(Some(plan))
}

/// The destinations of a harness's spec tree as the policy is made from them.
struct Derived {
    destinations: Vec<ahornblatt_egress::Destination>,
    warnings: Vec<String>,
    /// The agent's namespace (what a bare service name is relative to).
    namespace: String,
}

/// The destinations of the agent tree at `spec_file`, the harness's `env`, the OpenBao address of
/// the agent's configuration and the trace collector: what `gather_egress` and `egress_view` share.
fn derive_destinations(
    harness: &Harness,
    spec_file: &std::path::Path,
    links: Option<ahornblatt_agent_tree::HarnessLinks>,
    identity: &ClusterIdentity,
    facts: &ClusterFacts,
    openbao: &OpenBaoSettings,
) -> Result<Derived, String> {
    let agent = identity.name.as_str();
    let current = match &facts.config {
        Some(config) => config.clone(),
        None => default_config(openbao, agent),
    };
    let mapping = token_mapping(openbao, agent, &current);
    let env_lines: Vec<String> = harness
        .env
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    let mapped = variables_of(&mapping.config);
    let (env, _) =
        parse_env(&env_lines, &mapped, false, false).map_err(|error| format!("env: {error}"))?;
    let (destinations, warnings) = crate::egress::derive_in_workspace(
        spec_file,
        links,
        &mapping.config,
        otel_of(harness).as_ref().map(|otel| otel.endpoint.as_str()),
        &env,
        &mapped,
    )
    .map_err(|error| format!("egress: {error}"))?;
    let namespace = facts
        .namespace
        .clone()
        .unwrap_or_else(|| identity.namespace.clone());
    let mut destinations = destinations;
    if harness.identity
        && let Some(destination) = facts
            .identity
            .as_ref()
            .and_then(|(url, _)| crate::identity::destination_of(url))
    {
        destinations.push(destination);
    }
    Ok(Derived {
        destinations,
        warnings,
        namespace,
    })
}

/// The targets the egress policy of a harness would open (read only; the studio's *Network*
/// group). It is made whether or not `egress` is on, from the same derivation as
/// `gather_egress` – the destinations of `spec_file`'s tree, the harness's `env` (with the
/// workspace's `OLLAMA_HOST` already added by the caller), the OpenBao address and the trace
/// collector – and does not touch the cluster.
pub fn egress_view(
    harness: &Harness,
    spec_file: &std::path::Path,
    links: Option<ahornblatt_agent_tree::HarnessLinks>,
    options: &crate::egress::EgressOptions,
    identity: &ClusterIdentity,
    facts: &ClusterFacts,
    openbao: &OpenBaoSettings,
) -> Result<EgressView, String> {
    let derived = derive_destinations(harness, spec_file, links, identity, facts, openbao)?;
    Ok(EgressView {
        targets: crate::egress::describe(&derived.destinations, &derived.namespace, options),
        warnings: derived.warnings,
    })
}

/// What [`egress_view`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EgressView {
    pub targets: Vec<crate::egress::Target>,
    /// Things worth a warning (an address that OpenBao supplies is not known to deploy).
    pub warnings: Vec<String>,
}

/// The settings of the egress policy of `harness`: strict from the harness file, the cluster's
/// ranges and DNS pods from `[harness]` of `ahornblatt.toml` (`config`), the k3s defaults for what
/// neither says (ADR-0128 H16). `agent deploy --harness` lets its flags override these.
pub fn egress_options(
    harness: &Harness,
    config: &ahornblatt_agent_tree::HarnessConfig,
) -> crate::egress::EgressOptions {
    let defaults = crate::egress::EgressOptions::default();
    crate::egress::EgressOptions {
        strict: harness.egress_strict,
        cluster_cidrs: if config.egress_cluster_cidr.is_empty() {
            defaults.cluster_cidrs
        } else {
            config.egress_cluster_cidr.clone()
        },
        dns_namespace: config
            .egress_dns_namespace
            .clone()
            .unwrap_or(defaults.dns_namespace),
        dns_selector: config
            .egress_dns_selector
            .clone()
            .unwrap_or(defaults.dns_selector),
    }
}

/// The harness with the workspace's trace default (ADR-0145 D4, `[harness] otel` and
/// `otel_endpoint` of `ahornblatt.toml`): a harness without an `observability` section gets
/// `otel` when the workspace switches it on; one that turns `otel` on without an endpoint gets the
/// workspace's endpoint. A harness with its own `observability` is otherwise taken as it is.
pub fn with_workspace_traces(
    harness: &Harness,
    config: &ahornblatt_agent_tree::HarnessConfig,
) -> Harness {
    let mut effective = harness.clone();
    match &mut effective.observability {
        None if config.otel => {
            effective.observability = Some(ahornblatt_spec::Observability {
                otel: true,
                otel_endpoint: config.otel_endpoint.clone(),
                ..Default::default()
            });
        }
        Some(own) if own.otel && own.otel_endpoint.is_none() => {
            own.otel_endpoint = config.otel_endpoint.clone();
        }
        _ => {}
    }
    effective
}

/// [`with_workspace_traces`] for a harness file: the config is the nearest `ahornblatt.toml`'s.
pub fn for_harness_file(
    harness: &Harness,
    harness_file: &std::path::Path,
) -> Result<Harness, String> {
    Ok(with_workspace_traces(
        harness,
        &ahornblatt_agent_tree::harness_config(harness_file)?,
    ))
}

/// The traces of a harness (`observability`): the endpoint (default
/// [`ahornblatt_spec::DEFAULT_OTEL_ENDPOINT`]) and whether contents are recorded; `None` when off.
pub fn otel_of(harness: &Harness) -> Option<crate::OtelSettings> {
    let observability = harness.observability.as_ref().filter(|o| o.otel)?;
    Some(crate::OtelSettings {
        endpoint: observability
            .otel_endpoint
            .clone()
            .unwrap_or_else(|| ahornblatt_spec::DEFAULT_OTEL_ENDPOINT.to_owned()),
        content: observability.otel_content,
    })
}

fn events_of(harness: &Harness) -> bool {
    harness.observability.as_ref().is_some_and(|o| o.events)
}

fn quantity(field: &str, value: &Option<String>) -> Result<(), String> {
    match value {
        Some(value) if !ahornblatt_spec::is_quantity(value) => Err(format!(
            "{field} '{value}' is not a quantity (examples: 500m, 512Mi, 1Gi)"
        )),
        _ => Ok(()),
    }
}

/// The objects of `harness` as the agent `identity` (ADR-0128 H12: its name and namespace in the
/// cluster, `Harness::cluster_identity`) with `image` (by digest), from the facts of the cluster. Pure.
/// An error means rendering is impossible (a setting the objects cannot carry).
pub fn render_harness(
    harness: &Harness,
    identity: &ClusterIdentity,
    image: &str,
    facts: &ClusterFacts,
    openbao: &OpenBaoSettings,
) -> Result<Rendered, String> {
    if harness.is_worker() {
        return Err(format!(
            "'{}' is a worker harness: its objects come from `render_worker_harness`, which needs the envelopes",
            harness.name
        ));
    }
    render_with(harness, identity, image, facts, openbao, None)
}

/// The objects of a worker harness (ADR-0142 stage 3): `ahornblatt worker serve` of the CLI
/// `image` on `members` – the harness's own envelope, or for a pool the envelopes of the harnesses
/// it names, in the order of `pool.envelopes`. Everything else is as for [`render_harness`]
/// (identity, facts, settings, the notes). The credentials the envelopes ask for must be variables
/// of the agent's configuration; a missing one is a note. Pure.
pub fn render_worker_harness(
    harness: &Harness,
    members: &[WorkerMember],
    identity: &ClusterIdentity,
    image: &str,
    facts: &ClusterFacts,
    openbao: &OpenBaoSettings,
) -> Result<Rendered, String> {
    if !harness.is_worker() {
        return Err(format!("'{}' is not a worker harness", harness.name));
    }
    let namespace = facts
        .namespace
        .clone()
        .unwrap_or_else(|| identity.namespace.clone());
    let worker = worker_deploy(&namespace, members)?;
    render_with(
        harness,
        identity,
        image,
        facts,
        openbao,
        Some((worker, members)),
    )
}

fn render_with(
    harness: &Harness,
    identity: &ClusterIdentity,
    image: &str,
    facts: &ClusterFacts,
    openbao: &OpenBaoSettings,
    worker: Option<(WorkerDeploy, &[WorkerMember])>,
) -> Result<Rendered, String> {
    let agent = identity.name.as_str();
    let port = harness.port.unwrap_or(DEFAULT_PORT);
    if port == 0 {
        return Err("port must not be 0".to_owned());
    }
    if port == DEFAULT_MTLS_PORT {
        return Err(format!(
            "port must differ from the mTLS port {DEFAULT_MTLS_PORT}"
        ));
    }
    let replicas = harness.replicas.unwrap_or(1);
    if replicas == 0 {
        return Err("replicas must be at least 1".to_owned());
    }
    if replicas > 1 && harness.data_size.is_some() {
        return Err(format!(
            "replicas: {replicas} replicas cannot share the volume of `data_size` (ReadWriteOnce): set `replicas` to 1"
        ));
    }
    let cpu = harness.resources.as_ref().and_then(|r| r.cpu.clone());
    let memory = harness.resources.as_ref().and_then(|r| r.memory.clone());
    quantity("resources.cpu", &cpu)?;
    quantity("resources.memory", &memory)?;
    quantity("data_size", &harness.data_size)?;
    let wanted_identity = match (harness.identity, &facts.identity) {
        (false, _) => None,
        (true, Some(identity)) => Some(identity.clone()),
        (true, None) => {
            return Err("identity: the harness needs the identity service, which is not installed: run `ahornblatt-k8-ops identity install` first".to_owned());
        }
    };
    let ingress = harness.ingress.as_ref();
    if let Some(ingress) = ingress
        && !ahornblatt_spec::is_host_name(&ingress.host)
    {
        return Err(format!(
            "ingress.host takes a host name, not '{}'",
            ingress.host
        ));
    }

    let mut notes = Vec::new();
    let prepared = facts.namespace.is_some() && facts.config.is_some();
    let namespace = facts
        .namespace
        .clone()
        .unwrap_or_else(|| identity.namespace.clone());
    let current = match &facts.config {
        Some(config) => config.clone(),
        None => default_config(openbao, agent),
    };
    if let Some(problem) = &facts.problem {
        notes.push(format!(
            "the cluster could not be read completely ({problem}): rendered with defaults – namespace {namespace}, default configuration, callers {{}}"
        ));
    } else if !prepared {
        notes.push(format!(
            "agent {agent} is not prepared in the cluster (no namespace with the agent labels): rendered with defaults – namespace {namespace}, default configuration, callers {{}}; run `ahornblatt-k8-ops agent add {agent}` once"
        ));
    }
    let mapping = token_mapping(openbao, agent, &current);
    if let Some(other) = &mapping.other {
        notes.push(format!(
            "AHORNBLATT_SERVER_TOKEN is mapped to {other} in the agent's configuration, kept as it is"
        ));
    }
    let env_lines: Vec<String> = harness
        .env
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    let otel = otel_of(harness);
    let (env, warnings) = parse_env(
        &env_lines,
        &variables_of(&mapping.config),
        otel.is_some(),
        events_of(harness),
    )
    .map_err(|error| format!("env: {error}"))?;
    notes.extend(warnings);
    if let Some((_, members)) = &worker {
        notes.extend(credential_notes(
            agent,
            members,
            &variables_of(&mapping.config),
            &harness.env,
        ));
    }
    if facts.callers.is_some() {
        notes.push(
            "ahornblatt-callers exists in the cluster and is not rendered: `agent allow` owns it"
                .to_owned(),
        );
    }
    let objects = render(&DeployInput {
        agent: agent.to_owned(),
        namespace: namespace.clone(),
        settings: DeploySettings {
            image: image.to_owned(),
            port,
            mtls_port: DEFAULT_MTLS_PORT,
            replicas,
            cpu,
            memory,
            data_size: harness.data_size.clone(),
            host: ingress.map(|i| i.host.clone()),
            tls_issuer: ingress.and_then(|i| i.tls_issuer.clone()),
            ingress_class: ingress.and_then(|i| i.class.clone()),
            otel,
            events: events_of(harness),
            checkpoints: facts.checkpoints,
        },
        env,
        config: mapping.config,
        tree: None,
        identity: wanted_identity,
        callers: facts.callers.clone(),
        users: facts.users.clone(),
        pull_secret: None,
        egress_policy: None,
        worker: worker.map(|(worker, _)| worker),
    });
    Ok(Rendered {
        objects,
        namespace,
        prepared,
        notes,
    })
}

/// One note per credential an envelope asks for that is neither a variable of the agent's
/// configuration (`mapped`) nor set in the harness's `env`: a task naming it would find nothing.
pub fn credential_notes(
    agent: &str,
    members: &[WorkerMember],
    mapped: &std::collections::BTreeMap<String, String>,
    env: &std::collections::BTreeMap<String, String>,
) -> Vec<String> {
    let mut notes = Vec::new();
    for member in members {
        for name in &member.envelope.credentials {
            if !mapped.contains_key(name) && !env.contains_key(name) {
                notes.push(format!(
                    "credential {name} of the envelope '{}' is not a variable of the agent's configuration: store it with `ahornblatt-k8-ops secret set {agent} <key> --variable {name}` (or give it in `env`); a task naming it would find nothing",
                    member.name
                ));
            }
        }
    }
    notes
}

/// The envelopes of a worker harness whose egress is derived, the links of the harness file that
/// resolve `harness:<name>` entries of `agent_tools`, and the policy settings.
pub struct WorkerEgressSource<'a> {
    pub members: &'a [WorkerMember<'a>],
    pub links: Option<&'a ahornblatt_agent_tree::HarnessLinks>,
    pub options: crate::egress::EgressOptions,
}

/// The egress policy of a worker harness (ADR-0142 stage 3): what the envelopes of `members` reach
/// – the model providers, `network.allowed_hosts`, URL entries of `agent_tools` (`harness:<name>`
/// resolved with `links`), package sources – planned like [`gather_egress`]. `None` when the
/// harness has no `egress`.
pub async fn gather_worker_egress(
    cluster: &Cluster,
    resolver: &crate::egress::Resolver,
    harness: &Harness,
    source: WorkerEgressSource<'_>,
    identity: &ClusterIdentity,
    facts: &ClusterFacts,
    openbao: &OpenBaoSettings,
) -> Result<Option<crate::egress::Plan>, String> {
    if !harness.egress {
        return Ok(None);
    }
    let options = source.options.clone();
    let (destinations, warnings, namespace) =
        worker_destinations(harness, source, identity, facts, openbao)?;
    let mut plan = crate::egress::plan(
        cluster,
        resolver,
        identity.name.as_str(),
        &namespace,
        &destinations,
        &options,
    )
    .await;
    plan.warnings.splice(0..0, warnings);
    Ok(Some(plan))
}

/// The targets the egress policy of a worker harness would open (read only, no cluster access;
/// the studio's *Network* group): the same derivation as [`gather_worker_egress`], whether or
/// not `egress` is on.
pub fn worker_egress_view(
    harness: &Harness,
    source: WorkerEgressSource<'_>,
    identity: &ClusterIdentity,
    facts: &ClusterFacts,
    openbao: &OpenBaoSettings,
) -> Result<EgressView, String> {
    let options = source.options.clone();
    let (destinations, warnings, namespace) =
        worker_destinations(harness, source, identity, facts, openbao)?;
    Ok(EgressView {
        targets: crate::egress::describe(&destinations, &namespace, &options),
        warnings,
    })
}

/// The destinations of the envelopes, the warnings of the derivation and the namespace.
fn worker_destinations(
    harness: &Harness,
    source: WorkerEgressSource<'_>,
    identity: &ClusterIdentity,
    facts: &ClusterFacts,
    openbao: &OpenBaoSettings,
) -> Result<(Vec<ahornblatt_egress::Destination>, Vec<String>, String), String> {
    let WorkerEgressSource { members, links, .. } = source;
    let agent = identity.name.as_str();
    let current = match &facts.config {
        Some(config) => config.clone(),
        None => default_config(openbao, agent),
    };
    let mapping = token_mapping(openbao, agent, &current);
    let env_lines: Vec<String> = harness
        .env
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    let mapped = variables_of(&mapping.config);
    let (env, _) =
        parse_env(&env_lines, &mapped, false, false).map_err(|error| format!("env: {error}"))?;
    let pairs: Vec<(&str, &ahornblatt_spec::WorkerEnvelope)> = members
        .iter()
        .map(|member| (member.name, member.envelope))
        .collect();
    let (mut destinations, warnings) = crate::egress::derive_worker(
        &pairs,
        links,
        &mapping.config,
        otel_of(harness).as_ref().map(|otel| otel.endpoint.as_str()),
        &env,
        &mapped,
    )
    .map_err(|error| format!("egress: {error}"))?;
    if harness.identity
        && let Some(destination) = facts
            .identity
            .as_ref()
            .and_then(|(url, _)| crate::identity::destination_of(url))
    {
        destinations.push(destination);
    }
    let namespace = facts
        .namespace
        .clone()
        .unwrap_or_else(|| identity.namespace.clone());
    Ok((destinations, warnings, namespace))
}

/// Fails with a clear message when the sandbox class of `deploy` (`sandbox.runtime_class`) is not
/// a RuntimeClass of the cluster: a pod naming it would stay `Pending`/fail to start. Nothing to
/// check without a class.
pub async fn check_runtime_class(cluster: &Cluster, deploy: &WorkerDeploy) -> Result<(), String> {
    let Some(class) = &deploy.runtime_class else {
        return Ok(());
    };
    match cluster
        .get(&ahornblatt_k8s::kinds::RUNTIME_CLASS, None, class)
        .await
    {
        Ok(Some(_)) => Ok(()),
        Ok(None) => Err(format!(
            "the sandbox class '{class}' (sandbox.runtime_class) is not a RuntimeClass of this cluster: install the runtime (for example gVisor's `runsc`) on the nodes and create `RuntimeClass {class}`, or remove `sandbox` from the envelope"
        )),
        Err(error) => Err(format!("cannot check the RuntimeClass '{class}': {error}")),
    }
}

#[cfg(test)]
mod tests {
    use ahornblatt_k8s::kinds;
    use ahornblatt_k8s::testing::FakeCluster;
    use serde_json::json;

    use super::*;
    use crate::names::{AGENT_LABEL, MANAGED_BY, MANAGER};

    const IMAGE: &str =
        "ghcr.io/x/bot@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn render_default(
        harness: &Harness,
        image: &str,
        facts: &ClusterFacts,
        openbao: &OpenBaoSettings,
    ) -> Result<Rendered, String> {
        let identity = harness.cluster_identity(None)?;
        render_harness(harness, &identity, image, facts, openbao)
    }

    #[test]
    fn the_agent_is_rendered_under_its_name_and_namespace_in_the_cluster() {
        let harness = harness(json!({"cluster_name": "acme-bot", "namespace": "team-a"}));
        let identity = harness.cluster_identity(None).unwrap();

        let rendered = render_harness(
            &harness,
            &identity,
            IMAGE,
            &ClusterFacts::default(),
            &OpenBaoSettings::default(),
        )
        .unwrap();

        assert_eq!(rendered.namespace, "team-a");
        let deployment = rendered
            .objects
            .iter()
            .find(|o| o["kind"] == "Deployment")
            .unwrap();
        assert_eq!(deployment["metadata"]["name"], "acme-bot");
        assert_eq!(deployment["metadata"]["namespace"], "team-a");
        assert_eq!(deployment["metadata"]["labels"][AGENT_LABEL], "acme-bot");
        assert!(
            rendered
                .notes
                .iter()
                .any(|n| n.contains("agent add acme-bot")),
            "{:?}",
            rendered.notes
        );
    }

    fn deployment_env(rendered: &Rendered) -> Vec<(String, String)> {
        let deployment = rendered
            .objects
            .iter()
            .find(|o| o["kind"] == "Deployment")
            .unwrap();
        deployment["spec"]["template"]["spec"]["containers"][0]["env"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| {
                (
                    e["name"].as_str().unwrap().to_owned(),
                    e["value"].as_str().unwrap_or_default().to_owned(),
                )
            })
            .collect()
    }

    #[test]
    fn observability_of_the_harness_switches_traces_and_events_on_in_the_pod() {
        let render = |harness: &Harness| {
            deployment_env(
                &render_default(
                    harness,
                    IMAGE,
                    &ClusterFacts::default(),
                    &OpenBaoSettings::default(),
                )
                .unwrap(),
            )
        };
        let has = |env: &[(String, String)], name: &str, value: &str| {
            env.iter().any(|(n, v)| n == name && v == value)
        };

        let off = render(&harness(json!({})));
        assert!(
            !off.iter()
                .any(|(n, _)| n.starts_with("AHORNBLATT_OTEL") || n == "AHORNBLATT_EVENTS")
        );

        let default = render(&harness(
            json!({"observability": {"otel": true, "events": true}}),
        ));
        assert!(has(&default, "AHORNBLATT_OTEL", "1"));
        assert!(has(&default, "AHORNBLATT_EVENTS", "1"));
        assert!(has(
            &default,
            "OTEL_EXPORTER_OTLP_ENDPOINT",
            "http://lgtm.lgtm.svc:4318"
        ));
        assert!(has(&default, "OTEL_SERVICE_NAME", "bot"));
        assert!(!default.iter().any(|(n, _)| n == "AHORNBLATT_OTEL_CONTENT"));

        let custom = render(&harness(json!({"observability": {
            "otel": true, "otel_endpoint": "http://otel.example:4318", "otel_content": true}})));
        assert!(has(
            &custom,
            "OTEL_EXPORTER_OTLP_ENDPOINT",
            "http://otel.example:4318"
        ));
        assert!(has(&custom, "AHORNBLATT_OTEL_CONTENT", "1"));
        assert!(!custom.iter().any(|(n, _)| n == "AHORNBLATT_EVENTS"));
    }

    fn harness(extra: Value) -> Harness {
        let mut file = json!({"version": 1, "name": "bot", "spec": "bot.json"});
        for (key, value) in extra.as_object().unwrap() {
            file[key] = value.clone();
        }
        Harness::parse(&file.to_string()).unwrap()
    }

    fn workspace(otel: bool, endpoint: Option<&str>) -> ahornblatt_agent_tree::HarnessConfig {
        ahornblatt_agent_tree::HarnessConfig {
            otel,
            otel_endpoint: endpoint.map(str::to_owned),
            ..Default::default()
        }
    }

    #[test]
    fn the_workspace_switches_traces_on_for_a_harness_without_observability() {
        let config = workspace(true, Some("http://collector.obs.svc:4318"));
        let effective = with_workspace_traces(&harness(json!({})), &config);
        let otel = otel_of(&effective).unwrap();
        assert_eq!(otel.endpoint, "http://collector.obs.svc:4318");
        assert!(!otel.content, "the content is never a workspace default");
        assert!(
            otel_of(&with_workspace_traces(
                &harness(json!({})),
                &workspace(false, None)
            ))
            .is_none()
        );
    }

    #[test]
    fn a_harness_with_its_own_observability_is_taken_as_it_is_but_gets_the_endpoint() {
        let config = workspace(true, Some("http://collector.obs.svc:4318"));
        let off = harness(json!({"observability": {"otel": false}}));
        assert!(otel_of(&with_workspace_traces(&off, &config)).is_none());
        let own =
            harness(json!({"observability": {"otel": true, "otel_endpoint": "http://own:4318"}}));
        assert_eq!(
            otel_of(&with_workspace_traces(&own, &config))
                .unwrap()
                .endpoint,
            "http://own:4318"
        );
        let bare = harness(json!({"observability": {"otel": true}}));
        assert_eq!(
            otel_of(&with_workspace_traces(&bare, &config))
                .unwrap()
                .endpoint,
            "http://collector.obs.svc:4318"
        );
    }

    #[test]
    fn an_agent_is_prepared_only_with_namespace_configuration_and_the_token_mapping() {
        let settings = OpenBaoSettings::default();
        let plain = crate::config::render_config(&settings, "bot", &Default::default());
        let facts = |namespace: bool, config: Option<String>| ClusterFacts {
            namespace: namespace.then(|| "bot".to_owned()),
            config,
            ..Default::default()
        };

        assert!(prepared(&facts(false, None)).is_err());
        assert!(prepared(&facts(true, None)).is_err());
        assert!(prepared(&facts(true, Some(plain.clone()))).is_err());
        let mapped = default_config(&settings, "bot");
        assert_eq!(prepared(&facts(true, Some(mapped))), Ok(()));
    }

    const IDENTITY_URL: &str = "https://ahornblatt-identity.identity.svc:8443";
    const IDENTITY_ID: &str = "spiffe://agentswork.de/ns/identity/sa/ahornblatt-identity";

    fn with_identity() -> ClusterFacts {
        ClusterFacts {
            identity: Some((IDENTITY_URL.into(), IDENTITY_ID.into())),
            ..ClusterFacts::default()
        }
    }

    #[test]
    fn identity_sets_the_identity_service_in_the_pod_and_needs_the_service() {
        let harness = harness(json!({"identity": true}));
        let rendered = render_default(
            &harness,
            IMAGE,
            &with_identity(),
            &OpenBaoSettings::default(),
        )
        .unwrap();
        let env = deployment_env(&rendered);
        assert!(env.contains(&("AHORNBLATT_IDENTITY_URL".into(), IDENTITY_URL.into())));
        assert!(env.contains(&("AHORNBLATT_IDENTITY_SPIFFE_ID".into(), IDENTITY_ID.into())));

        let error = render_default(
            &harness,
            IMAGE,
            &ClusterFacts::default(),
            &OpenBaoSettings::default(),
        )
        .unwrap_err();
        assert!(error.contains("identity install"), "{error}");

        // Off: the service is not told, even when it is installed.
        let off = render_default(
            &super::tests::harness(json!({})),
            IMAGE,
            &with_identity(),
            &OpenBaoSettings::default(),
        )
        .unwrap();
        assert!(
            !deployment_env(&off)
                .iter()
                .any(|(name, _)| name == "AHORNBLATT_IDENTITY_URL")
        );
    }

    #[tokio::test]
    async fn the_identity_service_is_an_egress_destination_of_a_harness_with_identity() {
        let dir = ahornblatt_test::TestDir::new("egress-identity");
        let spec = dir.join("bot.json");
        std::fs::write(
            &spec,
            json!({"spec_version": 1, "name": "bot",
                "model": {"provider": "ollama", "id": "m"},
                "strategy": {"kind": "single_run"}})
            .to_string(),
        )
        .unwrap();
        let rules_of = |harness: Harness| {
            let dir = &dir;
            let spec = &spec;
            async move {
                let identity = harness.cluster_identity(None).unwrap();
                let plan = gather_egress(
                    &FakeCluster::new().cluster(),
                    &crate::egress::Resolver::default(),
                    &harness,
                    EgressSource {
                        spec_file: spec,
                        links: None,
                        options: crate::egress::EgressOptions::default(),
                    },
                    &identity,
                    &with_identity(),
                    &OpenBaoSettings::default(),
                )
                .await
                .unwrap()
                .unwrap();
                let _ = dir;
                plan.policy["spec"]["egress"].to_string()
            }
        };
        let env = json!({"OLLAMA_HOST": "http://10.1.2.3:11434"});
        let with = rules_of(harness(
            json!({"egress": true, "identity": true, "env": env}),
        ))
        .await;
        let without = rules_of(harness(json!({"egress": true, "env": env}))).await;
        assert!(with.contains("identity"), "{with}");
        assert!(!without.contains("\"identity\""), "{without}");
    }

    #[tokio::test]
    async fn the_collector_of_the_traces_is_an_egress_destination() {
        let dir = ahornblatt_test::TestDir::new("egress-otel");
        let spec = dir.join("bot.json");
        std::fs::write(
            &spec,
            json!({"spec_version": 1, "name": "bot",
                "model": {"provider": "ollama", "id": "m"},
                "strategy": {"kind": "single_run"}})
            .to_string(),
        )
        .unwrap();
        let harness = harness(
            json!({"egress": true, "env": {"OLLAMA_HOST": "http://10.1.2.3:11434"},
            "observability": {"otel": true, "otel_endpoint": "http://10.9.8.7:4318"}}),
        );
        let identity = harness.cluster_identity(None).unwrap();

        let plan = gather_egress(
            &FakeCluster::new().cluster(),
            &crate::egress::Resolver::default(),
            &harness,
            EgressSource {
                spec_file: &spec,
                links: None,
                options: crate::egress::EgressOptions::default(),
            },
            &identity,
            &ClusterFacts::default(),
            &OpenBaoSettings::default(),
        )
        .await
        .unwrap()
        .unwrap();

        let rules = plan.policy["spec"]["egress"].as_array().unwrap();
        assert!(
            rules
                .iter()
                .any(|rule| rule["to"][0]["ipBlock"]["cidr"] == "10.9.8.7/32"),
            "{rules:?}"
        );
    }

    #[tokio::test]
    async fn a_harness_with_egress_gets_the_policy_derived_from_its_spec_tree() {
        let dir = ahornblatt_test::TestDir::new("egress-harness");
        let spec = dir.join("bot.json");
        std::fs::write(
            &spec,
            json!({"spec_version": 1, "name": "bot",
                "model": {"provider": "ollama", "id": "m"},
                "strategy": {"kind": "single_run"}})
            .to_string(),
        )
        .unwrap();
        let fake = FakeCluster::new();
        let harness =
            harness(json!({"egress": true, "env": {"OLLAMA_HOST": "http://10.1.2.3:11434"}}));
        let identity = harness.cluster_identity(None).unwrap();
        let facts = ClusterFacts::default();
        let openbao = OpenBaoSettings::default();

        let plan = gather_egress(
            &fake.cluster(),
            &crate::egress::Resolver::default(),
            &harness,
            EgressSource {
                spec_file: &spec,
                links: None,
                options: crate::egress::EgressOptions::default(),
            },
            &identity,
            &facts,
            &openbao,
        )
        .await
        .unwrap()
        .expect("egress is on");
        let mut rendered = render_default(&harness, IMAGE, &facts, &openbao).unwrap();
        rendered.add_egress(plan);

        let policy = rendered.objects.last().unwrap();
        assert_eq!(policy["metadata"]["name"], "ahornblatt-egress");
        assert_eq!(policy["metadata"]["namespace"], "bot");
        let rules = policy["spec"]["egress"].as_array().unwrap();
        assert!(
            rules
                .iter()
                .any(|rule| rule["to"][0]["ipBlock"]["cidr"] == "10.1.2.3/32"),
            "{rules:?}"
        );
        // Without the switch nothing is gathered.
        let off = Harness {
            egress: false,
            ..harness.clone()
        };
        let none = gather_egress(
            &fake.cluster(),
            &crate::egress::Resolver::default(),
            &off,
            EgressSource {
                spec_file: &spec,
                links: None,
                options: crate::egress::EgressOptions::default(),
            },
            &identity,
            &facts,
            &openbao,
        )
        .await
        .unwrap();
        assert!(none.is_none());
    }

    #[tokio::test]
    async fn the_harness_and_the_workspace_decide_how_the_egress_policy_is_made() {
        let dir = ahornblatt_test::TestDir::new("egress-options");
        let spec = dir.join("bot.json");
        std::fs::write(
            &spec,
            json!({"spec_version": 1, "name": "bot",
                "model": {"provider": "openai", "id": "m"},
                "strategy": {"kind": "single_run"}})
            .to_string(),
        )
        .unwrap();
        std::fs::write(
            dir.join("ahornblatt.toml"),
            "[harness]\negress_cluster_cidr = [\"10.0.0.0/8\"]\negress_dns_namespace = \"dns\"\negress_dns_selector = \"app=coredns\"\n",
        )
        .unwrap();
        let file = dir.join("bot.harness.json");
        let fake = FakeCluster::new();
        let policy_of = |harness: Harness| {
            let (file, spec, fake) = (file.clone(), spec.clone(), &fake);
            async move {
                let identity = harness.cluster_identity(None).unwrap();
                let config = ahornblatt_agent_tree::harness_config(&file).unwrap();
                gather_egress(
                    &fake.cluster(),
                    &crate::egress::Resolver::default(),
                    &harness,
                    EgressSource {
                        spec_file: &spec,
                        links: None,
                        options: egress_options(&harness, &config),
                    },
                    &identity,
                    &ClusterFacts::default(),
                    &OpenBaoSettings::default(),
                )
                .await
                .unwrap()
                .unwrap()
                .policy
            }
        };

        let open = policy_of(harness(json!({"egress": true}))).await;
        let rules = open["spec"]["egress"].as_array().unwrap();
        let everywhere = rules
            .iter()
            .find(|rule| rule["to"][0]["ipBlock"]["cidr"] == "0.0.0.0/0")
            .expect("the external name is allowed by port");
        assert_eq!(
            everywhere["to"][0]["ipBlock"]["except"],
            json!(["10.0.0.0/8"])
        );
        assert_eq!(
            rules[0]["to"][0]["namespaceSelector"]["matchLabels"]["kubernetes.io/metadata.name"],
            "dns"
        );
        assert_eq!(
            rules[0]["to"][0]["podSelector"]["matchLabels"]["app"],
            "coredns"
        );

        let strict = policy_of(harness(json!({"egress": true, "egress_strict": true}))).await;
        assert!(
            !strict["spec"]["egress"]
                .as_array()
                .unwrap()
                .iter()
                .any(|rule| rule["to"][0]["ipBlock"]["cidr"] == "0.0.0.0/0")
        );
        assert_eq!(
            strict["metadata"]["annotations"]["ahornblatt.io/egress-strict"],
            "true"
        );
    }

    #[test]
    fn the_egress_view_lists_the_targets_of_a_harness_whether_or_not_egress_is_on() {
        let dir = ahornblatt_test::TestDir::new("egress-view");
        let spec = dir.join("bot.json");
        std::fs::write(
            &spec,
            json!({"spec_version": 1, "name": "bot",
                "model": {"provider": "ollama", "id": "m"},
                "mcp_servers": {"web": {"url": "https://mcp.example.com/sse", "tools": ["search"]}},
                "strategy": {"kind": "single_run"}})
            .to_string(),
        )
        .unwrap();
        let harness = harness(json!({
            "env": {"OLLAMA_HOST": "http://10.1.2.3:11434"},
            "observability": {"otel": true, "otel_endpoint": "http://10.9.8.7:4318"}}));
        assert!(!harness.egress);
        let identity = harness.cluster_identity(None).unwrap();

        let view = egress_view(
            &harness,
            &spec,
            None,
            &crate::egress::EgressOptions::default(),
            &identity,
            &ClusterFacts::default(),
            &OpenBaoSettings::default(),
        )
        .unwrap();

        let find = |purpose: &str| view.targets.iter().find(|t| t.purpose == purpose).unwrap();
        assert_eq!(find("model (ollama)").target, "http://10.1.2.3:11434");
        assert_eq!(find("MCP server web").target, "https://mcp.example.com:443");
        assert!(find("MCP server web").dropped_by_strict);
        assert_eq!(find("OpenTelemetry (OTLP)").target, "http://10.9.8.7:4318");
        assert!(view.targets.iter().any(|t| t.purpose == "cluster DNS"));
    }

    fn kinds_of(rendered: &Rendered) -> Vec<String> {
        rendered
            .objects
            .iter()
            .map(|o| {
                format!(
                    "{}/{}",
                    o["kind"].as_str().unwrap(),
                    o["metadata"]["name"].as_str().unwrap()
                )
            })
            .collect()
    }

    #[tokio::test]
    async fn an_agent_that_is_not_prepared_is_rendered_with_defaults_and_the_note_says_so() {
        let fake = FakeCluster::new();
        let facts = read_facts(&fake.cluster(), "bot").await;

        let rendered = render_default(
            &harness(json!({})),
            IMAGE,
            &facts,
            &OpenBaoSettings::default(),
        )
        .unwrap();

        assert!(!rendered.prepared);
        assert_eq!(rendered.namespace, "bot");
        assert!(
            rendered.notes[0].contains("agent add bot"),
            "{:?}",
            rendered.notes
        );
        assert_eq!(
            kinds_of(&rendered),
            [
                "ConfigMap/ahornblatt-config",
                "ConfigMap/ahornblatt-callers",
                "ConfigMap/ahornblatt-users",
                "Deployment/bot",
                "Service/bot",
                "NetworkPolicy/ahornblatt-mtls-callers"
            ]
        );
        let deployment = &rendered.objects[3];
        assert_eq!(
            deployment["spec"]["template"]["spec"]["containers"][0]["image"],
            IMAGE
        );
        assert_eq!(
            rendered.objects[1]["data"]["callers.json"]
                .as_str()
                .unwrap()
                .trim(),
            "{}"
        );
    }

    #[tokio::test]
    async fn a_prepared_agent_keeps_its_namespace_configuration_and_callers() {
        let fake = FakeCluster::new();
        let cluster = fake.cluster();
        cluster
            .ensure(
                &kinds::NAMESPACE,
                None,
                &json!({"apiVersion": "v1", "kind": "Namespace", "metadata": {"name": "team-bot",
                    "labels": {AGENT_LABEL: "bot", MANAGED_BY: MANAGER}}}),
            )
            .await
            .unwrap();
        cluster
            .ensure(
                &kinds::CONFIG_MAP,
                Some("team-bot"),
                &crate::objects::config_map_object(
                    "team-bot",
                    "[credentials.variables]\nFOO = \"openbao:kv/x#v\"\n",
                ),
            )
            .await
            .unwrap();
        cluster
            .ensure(
                &kinds::CONFIG_MAP,
                Some("team-bot"),
                &crate::callers::callers_object("team-bot", &Callers::new()),
            )
            .await
            .unwrap();
        let facts = read_facts(&cluster, "bot").await;

        let rendered = render_default(
            &harness(json!({"replicas": 2, "env": {"MODE": "x"}})),
            IMAGE,
            &facts,
            &OpenBaoSettings::default(),
        )
        .unwrap();

        assert!(rendered.prepared);
        assert_eq!(rendered.namespace, "team-bot");
        assert!(!kinds_of(&rendered).contains(&"ConfigMap/ahornblatt-callers".to_owned()));
        let config = rendered.objects[0]["data"]["ahornblatt.toml"]
            .as_str()
            .unwrap();
        assert!(config.contains("FOO") && config.contains("AHORNBLATT_SERVER_TOKEN"));
        assert!(
            rendered
                .notes
                .iter()
                .any(|n| n.contains("ahornblatt-callers exists"))
        );
    }

    #[test]
    fn settings_the_objects_cannot_carry_make_rendering_impossible() {
        // The format refuses most of these already; the renderer does not rely on that.
        let facts = ClusterFacts::default();
        type Change = Box<dyn Fn(&mut Harness)>;
        let cases: Vec<(Change, &str)> = vec![
            (
                Box::new(|h| {
                    h.replicas = Some(2);
                    h.data_size = Some("1Gi".into());
                }),
                "cannot share the volume",
            ),
            (
                Box::new(|h| {
                    h.data_size = Some("lots".into());
                }),
                "not a quantity",
            ),
            (
                Box::new(|h| {
                    h.env.insert("SERVER_PORT".into(), "1".into());
                }),
                "env:",
            ),
            (
                Box::new(|h| {
                    h.port = Some(8443);
                }),
                "mTLS port",
            ),
        ];
        for (change, text) in cases {
            let mut broken = harness(json!({}));
            change(&mut broken);

            let error =
                render_default(&broken, IMAGE, &facts, &OpenBaoSettings::default()).unwrap_err();

            assert!(error.contains(text), "{error}");
        }
    }

    #[test]
    fn the_rendering_is_the_same_every_time() {
        let facts = ClusterFacts::default();
        let a = render_default(
            &harness(json!({"ingress": {"host": "a.example.com"}})),
            IMAGE,
            &facts,
            &OpenBaoSettings::default(),
        )
        .unwrap();
        let b = render_default(
            &harness(json!({"ingress": {"host": "a.example.com"}})),
            IMAGE,
            &facts,
            &OpenBaoSettings::default(),
        )
        .unwrap();

        assert_eq!(a.objects, b.objects);
        assert!(kinds_of(&a).contains(&"Ingress/bot".to_owned()));
    }

    #[tokio::test]
    async fn the_facts_carry_the_owner_the_namespace_names() {
        let fake = FakeCluster::new();
        let cluster = fake.cluster();
        let namespace = |owner: Option<&str>| {
            let mut object = json!({"apiVersion": "v1", "kind": "Namespace",
                "metadata": {"name": "bot", "labels": {AGENT_LABEL: "bot", MANAGED_BY: MANAGER}}});
            if let Some(owner) = owner {
                object["metadata"]["annotations"] = json!({crate::owner::OWNER_ANNOTATION: owner});
            }
            object
        };
        cluster
            .ensure(&kinds::NAMESPACE, None, &namespace(None))
            .await
            .unwrap();
        assert_eq!(read_facts(&cluster, "bot").await.owner, None);

        cluster
            .ensure(
                &kinds::NAMESPACE,
                None,
                &namespace(Some("github.com/a/b#x.harness.json")),
            )
            .await
            .unwrap();
        let facts = read_facts(&cluster, "bot").await;
        assert_eq!(facts.namespace.as_deref(), Some("bot"));
        assert_eq!(
            facts.owner.as_deref(),
            Some("github.com/a/b#x.harness.json")
        );
    }
}
