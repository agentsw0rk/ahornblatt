//! `agent deploy | status | logs | undeploy`: running an agent in its namespace (ADR-0121).
//!
//! One Deployment (one replica, strategy `RollingUpdate`, `Recreate` with a data volume), a ClusterIP Service, optionally an Ingress,
//! the agent's files in a ConfigMap (with `--spec`) and a PVC (with `--data-size`). The pod follows
//! ADR-0120: the restricted Pod Security Standard, the SPIFFE CSI volume, the agent's
//! `ahornblatt.toml`. A hash of everything the pod reads is an annotation of the pod template, so a
//! repeated deploy without changes writes nothing and restarts nothing.

use std::path::PathBuf;
use std::time::Duration;

use ahornblatt_k8s::{Cluster, kinds};
use serde_json::{Value, json};

use ahornblatt_agent_deploy::agent_files::{AGENT_MAP, AgentFiles, TreeMap, Writable};
use ahornblatt_agent_deploy::apply::{Applied, ApplyOutcome, apply};
use ahornblatt_agent_deploy::callers::CALLERS_MAP;
use ahornblatt_agent_deploy::names::*;
use ahornblatt_agent_deploy::owner::{OwnerAction, check_owner};
use ahornblatt_agent_deploy::rollout;
use ahornblatt_agent_deploy::{DeployInput, DeploySettings, OtelSettings, render};
use ahornblatt_cluster_setup::overview;

use crate::agent::{self, CONFIG_MAP, current_config, ensure_token, token_mapping, variables_of};
use crate::caller_spec;
use crate::callers;
use crate::egress;
use crate::harness_schedules;
use crate::identity;
use crate::io::Io;
use crate::report;
use crate::services::Services;
use ahornblatt_agent_deploy::config::TOKEN_KEY;
pub use ahornblatt_cluster_setup::workload::{events_of, readiness, tracing_of};

/// The endpoint of `--otel` without `--otel-endpoint`: the OTLP/HTTP port of a Grafana LGTM
/// stack (Service `lgtm` in namespace `lgtm`). It is shown in `--help`.
pub const DEFAULT_OTEL_ENDPOINT: &str = ahornblatt_spec::DEFAULT_OTEL_ENDPOINT;

const LOG_LINES: u32 = 20;

/// The arguments of `agent deploy`.
pub struct DeployOptions {
    pub name: String,
    pub image: String,
    pub spec: Option<PathBuf>,
    pub env: Vec<String>,
    pub host: Option<String>,
    /// `--tls-issuer`: a cert-manager ClusterIssuer for the Ingress's host.
    pub tls_issuer: Option<String>,
    /// `--ingress-class`: `spec.ingressClassName` of the Ingress.
    pub ingress_class: Option<String>,
    /// Pods that run the agent (the harness's `replicas`; 1 without a harness).
    pub replicas: u32,
    pub port: u16,
    pub mtls_port: u16,
    pub data_size: Option<String>,
    pub cpu: Option<String>,
    pub memory: Option<String>,
    pub pull_secret: Option<String>,
    /// `--otel`: send the traces of the agent (ADR-0049).
    pub otel: Option<OtelOptions>,
    /// `--events`: the events of every run as JSON lines on stderr.
    pub events: bool,
    /// `--identity`: the agent uses the identity service (ADR-0111).
    pub identity: bool,
    /// `--egress` and its settings.
    pub egress: Option<crate::egress::EgressOptions>,
    pub timeout: u64,
    /// `--render`: print the objects as YAML, write nothing.
    pub render: bool,
    /// Who deploys: `<project repository>#<harness path>` (ADR-0128 H12); `None` without a harness
    /// or a known project repository.
    pub owner: Option<String>,
    /// `--adopt`: take the agent over from another owner.
    pub adopt: bool,
    /// The namespace the harness names (`namespace`, else the cluster name); the agent must live there.
    pub namespace: Option<String>,
    /// The harness file (`--harness`): its `harness:` references are granted after the deploy
    /// (ADR-0128 H13).
    pub harness: Option<PathBuf>,
    /// `--schedule-image`: the CLI image of the harness's schedules.
    pub schedule_image: Option<String>,
    /// The envelopes of a worker harness (ADR-0142): the pod runs `ahornblatt worker serve` of
    /// the CLI `image`; no `--spec`.
    pub worker: Option<ahornblatt_agent_tree::WorkerSource>,
}

/// The service's port without `--port` (`SERVER_PORT` of a generated service, ADR-0093).
pub use ahornblatt_agent_deploy::harness::DEFAULT_PORT;

/// `--otel`, `--otel-endpoint` and `--otel-content`.
pub struct OtelOptions {
    pub endpoint: String,
    pub content: bool,
}

/// An OTLP/HTTP base URL: `http://` or `https://`, a host, no blanks (the SDK adds `/v1/traces`).
fn validate_endpoint(endpoint: &str) -> Result<(), String> {
    if !ahornblatt_spec::check_otel_endpoint(endpoint) {
        return Err(format!(
            "--otel-endpoint '{endpoint}' is not a URL (example: {DEFAULT_OTEL_ENDPOINT})"
        ));
    }
    Ok(())
}

/// `1Gi`, `500m`, `0.5`: what Kubernetes calls a quantity (a simple check; the API server has the
/// last word).
fn validate_quantity(option: &str, value: &str) -> Result<(), String> {
    if ahornblatt_spec::is_quantity(value) {
        Ok(())
    } else {
        Err(format!(
            "{option} '{value}' is not a quantity (examples: 500m, 512Mi, 1Gi)"
        ))
    }
}

/// What `agent deploy` reads and checks before it writes anything.
struct Prepared {
    namespace: String,
    /// The agent's `ahornblatt.toml` as it is in the cluster.
    config: String,
    /// `None` if `ahornblatt-callers` does not exist yet.
    callers: Option<callers::Callers>,
    /// `None` if `ahornblatt-users` does not exist yet (F11.12).
    users: Option<ahornblatt_agent_deploy::users::Users>,
    env: Vec<(String, String)>,
    tree: Option<TreeMap>,
    identity: Option<(String, String)>,
    /// The NetworkPolicy of `--egress` with what to say about it.
    egress: Option<egress::Plan>,
    /// What to write on the namespace about its owner (decided before anything is written).
    owner: OwnerAction,
    /// The envelopes of a worker harness as objects.
    worker: Option<ahornblatt_agent_deploy::worker::WorkerDeploy>,
}

impl Prepared {
    fn input(
        &self,
        options: &DeployOptions,
        config: String,
        pull_secret: Option<String>,
    ) -> DeployInput {
        DeployInput {
            agent: options.name.clone(),
            namespace: self.namespace.clone(),
            settings: options.settings(),
            env: self.env.clone(),
            config,
            tree: self.tree.clone(),
            identity: self.identity.clone(),
            callers: self.callers.clone(),
            users: self.users.clone(),
            pull_secret,
            egress_policy: self.egress.as_ref().map(|plan| plan.policy.clone()),
            worker: self.worker.clone(),
        }
    }
}

impl DeployOptions {
    /// The part of the options that decides what the objects look like.
    fn settings(&self) -> DeploySettings {
        DeploySettings {
            image: self.image.clone(),
            port: self.port,
            mtls_port: self.mtls_port,
            replicas: self.replicas,
            cpu: self.cpu.clone(),
            memory: self.memory.clone(),
            data_size: self.data_size.clone(),
            host: self.host.clone(),
            tls_issuer: self.tls_issuer.clone(),
            ingress_class: self.ingress_class.clone(),
            otel: self.otel.as_ref().map(|otel| OtelSettings {
                endpoint: otel.endpoint.clone(),
                content: otel.content,
            }),
            events: self.events,
            checkpoints: self
                .spec
                .as_deref()
                .is_some_and(ahornblatt_agent_deploy::harness::needs_checkpoints),
        }
    }
}

/// Every check and every read of `agent deploy`, before the first write. What it has to say goes
/// to `say` (the lines) and `io.error` (the warnings); `--render` sends the lines to stderr as
/// well, because its stdout is the YAML.
async fn prepare(
    services: &Services,
    io: &mut Io<'_>,
    options: &DeployOptions,
    render_only: bool,
) -> Result<Prepared, String> {
    let cluster = &services.cluster;
    let agent = options.name.as_str();
    let (namespace, config, current_owner) = agent_state(cluster, agent).await?;
    let namespace = namespace.as_str();
    if let Some(expected) = options.namespace.as_deref().filter(|n| *n != namespace) {
        return Err(format!(
            "agent {agent} lives in namespace {namespace}, but its harness says {expected}: `agent add` chose the namespace; change the harness or remove the agent first"
        ));
    }
    let owner = check_owner(
        current_owner.as_deref(),
        options.owner.as_deref(),
        options.adopt,
    )
    .map_err(|refused| refused.message(agent, namespace))?;
    services.admin()?;
    // Refuse before anything is written.
    if options.image.trim().is_empty() {
        return Err("--image must not be empty".to_owned());
    }
    if options.port == 0 {
        return Err("--port must not be 0".to_owned());
    }
    if options.mtls_port == 0 {
        return Err("--mtls-port must not be 0".to_owned());
    }
    if options.mtls_port == options.port {
        return Err("--mtls-port must differ from --port".to_owned());
    }
    // A map that does not parse is refused here, before anything is written.
    let callers = callers::read_callers(cluster, namespace).await?;
    let users = ahornblatt_agent_deploy::users::read_users(cluster, namespace).await?;
    for (option, value) in [
        ("--data-size", &options.data_size),
        ("--cpu", &options.cpu),
        ("--memory", &options.memory),
    ] {
        if let Some(value) = value {
            validate_quantity(option, value)?;
        }
    }
    if let Some(host) = &options.host
        && !ahornblatt_spec::is_host_name(host)
    {
        return Err(format!("--host takes a host name, not '{host}'"));
    }
    if options.host.is_none() {
        for (flag, value) in [
            ("--tls-issuer", &options.tls_issuer),
            ("--ingress-class", &options.ingress_class),
        ] {
            if value.is_some() {
                return Err(format!(
                    "{flag} needs a host: give --host or `ingress` in the harness file"
                ));
            }
        }
    }
    if let Some(otel) = &options.otel {
        validate_endpoint(&otel.endpoint)?;
    }
    let (env, warnings) = ahornblatt_agent_deploy::env::parse_env(
        &options.env,
        &variables_of(&config),
        options.otel.is_some(),
        options.events,
    )?;
    let worker = match &options.worker {
        Some(source) => {
            Some(prepare_worker(cluster, io, options, source, &config, namespace).await?)
        }
        None => None,
    };
    let files = options.spec.as_deref().map(AgentFiles::read).transpose()?;
    if options.replicas > 1 && options.data_size.is_some() {
        return Err(format!(
            "replicas: {} replicas cannot share the volume of `--data-size` (ReadWriteOnce): set `replicas` to 1",
            options.replicas
        ));
    }
    if options.replicas > 1 {
        let places: Vec<String> = files
            .iter()
            .flat_map(|files| files.writable.iter().map(Writable::mount_path))
            .collect();
        if !places.is_empty() {
            return Err(format!(
                "replicas: {} replicas cannot share the writable folders of the spec tree ({}, one ReadWriteOnce volume): set `replicas` to 1",
                options.replicas,
                places.join(", ")
            ));
        }
    }
    let delegation = if options.identity {
        Some(identity::for_agents(services).await?)
    } else {
        None
    };
    // The destinations of the spec tree, before anything is written.
    let egress_destinations = match (&options.egress, &options.spec) {
        (Some(_), None) if options.worker.is_none() => {
            return Err(
                "--egress needs --spec: the destinations are derived from the spec tree".to_owned(),
            );
        }
        (Some(_), spec) => {
            let (mut destinations, warnings) = match (&options.worker, spec) {
                (Some(source), _) => {
                    let links = options.harness.as_deref().and_then(|file| {
                        ahornblatt_agent_tree::HarnessLinks::for_harness_file(file).ok()
                    });
                    let pairs: Vec<(&str, &ahornblatt_spec::WorkerEnvelope)> = source
                        .members
                        .iter()
                        .map(|member| (member.name.as_str(), &member.envelope))
                        .collect();
                    ahornblatt_agent_deploy::egress::derive_worker(
                        &pairs,
                        links.as_ref(),
                        &config,
                        options.otel.as_ref().map(|otel| otel.endpoint.as_str()),
                        &env,
                        &variables_of(&config),
                    )
                    .map_err(|error| format!("egress: {error}"))?
                }
                (None, Some(spec)) => egress::derive(
                    spec,
                    &config,
                    options.otel.as_ref().map(|otel| otel.endpoint.as_str()),
                    &env,
                    &variables_of(&config),
                )?,
                (None, None) => unreachable!("refused above"),
            };
            if let Some(destination) = delegation
                .as_ref()
                .and_then(|(url, _)| identity::destination_of(url))
            {
                destinations.push(destination);
            }
            Some((destinations, warnings))
        }
        (None, _) => None,
    };
    let tree = files
        .as_ref()
        .map(|files| files.tree_map(namespace))
        .transpose()?;

    let mode = match (&options.spec, &options.worker) {
        (_, Some(source)) => format!(
            "ahornblatt worker serve ({})",
            source
                .members
                .iter()
                .map(|member| member.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ),
        (Some(spec), None) => format!("ahornblatt spec serve {}", spec.display()),
        (None, None) => "the service of the image".to_owned(),
    };
    line(
        io,
        render_only,
        &format!(
            "agent {agent} (namespace {namespace}): image {}, {mode}",
            options.image
        ),
    );
    if let Some(otel) = &options.otel {
        line(
            io,
            render_only,
            &format!(
                "tracing: on, OTLP/HTTP to {}{}",
                otel.endpoint,
                if otel.content { " (with contents)" } else { "" }
            ),
        );
    }
    if options.events {
        line(
            io,
            render_only,
            "events: on, JSON lines on stderr (the pod log)",
        );
    }
    if let Some((url, _)) = &delegation {
        line(
            io,
            render_only,
            &format!("delegation: on, identity service {url} (people's tokens and Txn-Tokens)"),
        );
    }
    for warning in warnings {
        io.error(&warning);
    }
    if let Some(files) = &files {
        for dir in &files.writable {
            line(
                io,
                render_only,
                &format!(
                    "writable: {} ({}; the data volume, {})",
                    dir.mount_path(),
                    dir.reason,
                    dir.sub_path()
                ),
            );
        }
        for warning in &files.warnings {
            io.error(warning);
        }
        // The spec's calls to other agents of the cluster (ADR-0109 Q8): warnings, not errors.
        let known = agent::agents(cluster).await?;
        let specs = caller_spec::spec_documents(
            files
                .files
                .values()
                .filter_map(|bytes| std::str::from_utf8(bytes).ok()),
        );
        let findings = caller_spec::check(
            cluster,
            &services.settings,
            agent,
            namespace,
            &known,
            &specs,
        )
        .await;
        for problem in findings.problems {
            io.error(&format!("warning: {} ({})", problem.message, problem.hint));
        }
    }

    // The policy of `--egress`, read now: nothing is written before everything is known.
    let egress = match (&options.egress, egress_destinations) {
        (Some(egress_options), Some((destinations, warnings))) => {
            let mut plan = egress::plan(
                cluster,
                &services.resolver,
                agent,
                namespace,
                &destinations,
                egress_options,
            )
            .await;
            plan.warnings.splice(0..0, warnings);
            Some(plan)
        }
        _ => None,
    };
    Ok(Prepared {
        namespace: namespace.to_owned(),
        config,
        callers,
        users,
        env,
        tree,
        identity: delegation,
        egress,
        owner,
        worker,
    })
}

/// The objects of a worker harness's envelopes, and everything a worker pod needs that the
/// cluster must say yes to: the sandbox class exists, the credentials are mapped.
async fn prepare_worker(
    cluster: &Cluster,
    io: &mut Io<'_>,
    options: &DeployOptions,
    source: &ahornblatt_agent_tree::WorkerSource,
    config: &str,
    namespace: &str,
) -> Result<ahornblatt_agent_deploy::worker::WorkerDeploy, String> {
    use ahornblatt_agent_deploy::worker::{WorkerMember, worker_deploy};
    if options.spec.is_some() {
        return Err(
            "--spec: a worker harness has no spec tree (its tasks bring the specs)".to_owned(),
        );
    }
    if options.data_size.is_some() {
        return Err(
            "--data-size: a worker keeps nothing; its task directories are an emptyDir".to_owned(),
        );
    }
    let policies: Vec<Vec<(String, String)>> = source
        .members
        .iter()
        .map(|member| {
            member
                .policy
                .as_ref()
                .map(|p| p.files())
                .unwrap_or_default()
        })
        .collect();
    let members: Vec<WorkerMember> = source
        .members
        .iter()
        .zip(&policies)
        .map(|(member, policy)| WorkerMember {
            name: &member.name,
            envelope: &member.envelope,
            lock: member.lock.as_deref(),
            signers: member.signers.as_deref(),
            policy,
        })
        .collect();
    let deploy = worker_deploy(namespace, &members)?;
    ahornblatt_agent_deploy::harness::check_runtime_class(cluster, &deploy).await?;
    let env: std::collections::BTreeMap<String, String> = options
        .env
        .iter()
        .filter_map(|entry| entry.split_once('='))
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect();
    for note in ahornblatt_agent_deploy::harness::credential_notes(
        &options.name,
        &members,
        &variables_of(config),
        &env,
    ) {
        io.error(&format!("warning: {note}"));
    }
    for warning in &source.warnings {
        io.error(&format!("warning: {warning}"));
    }
    Ok(deploy)
}

/// `agent deploy --render`: every check and read of `deploy`, then the objects as YAML on
/// stdout. The report goes to stderr; nothing is written, not even the server token.
async fn render_only(
    services: &Services,
    io: &mut Io<'_>,
    options: &DeployOptions,
) -> Result<i32, String> {
    let agent = options.name.as_str();
    let prepared = prepare(services, io, options, true).await?;
    let settings = &services.settings;
    let token = token_mapping(settings, agent, &prepared.config);
    match &token.other {
        Some(other) => io.error(&format!(
            "server token: {TOKEN_VARIABLE} is mapped to {other} in the configuration, kept as it is"
        )),
        None => {
            let exists = services
                .admin()?
                .kv_current_version(&settings.kv_mount, &token.path)
                .await
                .map_err(|error| format!("server token of {agent}: {error}"))?
                .is_some();
            if !exists {
                io.error(&format!(
                    "note: the server token {}/{} does not exist yet; `ahornblatt-k8-ops agent deploy` or `agent add` creates it (nothing is written by --render)",
                    settings.kv_mount, token.path
                ));
            }
        }
    }
    let pull_secret = match &options.pull_secret {
        Some(reference) => {
            let (_, name) = reference
                .split_once('/')
                .filter(|(namespace, name)| !namespace.is_empty() && !name.is_empty())
                .ok_or_else(|| format!("--pull-secret takes NAMESPACE/NAME, not '{reference}'"))?;
            io.error(&format!(
                "note: the pull secret {name} is copied into the namespace by `agent deploy`; its values are never rendered"
            ));
            Some(name.to_owned())
        }
        None => None,
    };
    if let Some(file) = &options.harness
        && !crate::harness::read(file)?.schedules.is_empty()
    {
        io.error(
            "note: the harness's schedules are not rendered; `agent deploy` or `schedule apply` \
             makes them",
        );
    }
    let objects = render(&prepared.input(options, token.config, pull_secret));
    io.line(ahornblatt_agent_deploy::yaml::to_yaml(&objects).trim_end());
    Ok(0)
}

/// A line of the report; `--render` keeps stdout for the YAML and says it on stderr.
fn line(io: &mut Io<'_>, render_only: bool, text: &str) {
    if render_only {
        io.error(text);
    } else {
        io.line(text);
    }
}

pub async fn deploy(
    services: &Services,
    io: &mut Io<'_>,
    options: DeployOptions,
) -> Result<i32, String> {
    if options.render {
        return render_only(services, io, &options).await;
    }
    let cluster = &services.cluster;
    let agent = options.name.as_str();
    let prepared = prepare(services, io, &options, false).await?;
    let namespace = prepared.namespace.as_str();
    // The harness's schedules are checked before anything is written and applied with the objects.
    let harness = options
        .harness
        .as_deref()
        .map(crate::harness::read)
        .transpose()?;
    if let Some(harness) = &harness {
        harness_schedules::check(
            cluster,
            agent,
            harness,
            options.schedule_image.as_deref(),
            "--schedule-image",
        )
        .await?;
    }
    agent::write_owner(cluster, io, namespace, &prepared.owner).await?;

    let mut pull_name = None;
    if let Some(reference) = &options.pull_secret {
        let name = agent::copy_pull_secret(cluster, io, reference, namespace).await?;
        pull_name = Some(name.clone());
        let account = agent::service_account_object(agent, namespace, Some(&name));
        let outcome = cluster
            .ensure(&kinds::SERVICE_ACCOUNT, Some(namespace), &account)
            .await
            .map_err(|error| format!("service account {agent}: {error}"))?;
        io.line(&format!(
            "service account {namespace}/{agent}: {}",
            report::k8s(outcome)
        ));
    }
    let config = ensure_token(services, io, agent, namespace, &prepared.config).await?;
    let objects = render(&prepared.input(&options, config, pull_name));

    let callers_missing = prepared.callers.is_none();
    let callers = prepared.callers.clone().unwrap_or_default();
    if options.data_size.is_none()
        && cluster
            .get(
                &kinds::PERSISTENT_VOLUME_CLAIM,
                Some(namespace),
                &data_claim(agent),
            )
            .await
            .map_err(|error| error.to_string())?
            .is_some()
    {
        io.line(&format!(
            "note: PersistentVolumeClaim {namespace}/{} is not used without --data-size (`agent undeploy --purge-data` deletes it)",
            data_claim(agent)
        ));
    }
    let skip = [
        ("ServiceAccount", agent),
        ("ConfigMap", ahornblatt_agent_deploy::names::CONFIG_MAP),
    ];
    let mut say = |applied: &Applied| {
        let outcome = applied.outcome.word();
        let name = applied.name.as_str();
        let text = match (applied.kind.as_str(), name) {
            ("ConfigMap", CALLERS_MAP) if callers_missing => {
                format!("ConfigMap {namespace}/{CALLERS_MAP} (no callers yet): {outcome}")
            }
            ("ConfigMap", AGENT_MAP) if applied.outcome == ApplyOutcome::Deleted => {
                format!("ConfigMap {namespace}/{AGENT_MAP}: deleted (no --spec)")
            }
            ("ConfigMap", AGENT_MAP) => match &prepared.tree {
                Some(tree) => format!(
                    "ConfigMap {namespace}/{AGENT_MAP} ({} file(s), {} KiB): {outcome}",
                    tree.files,
                    tree.size.div_ceil(1024)
                ),
                None => format!("ConfigMap {namespace}/{AGENT_MAP}: {outcome}"),
            },
            ("PersistentVolumeClaim", _) => format!(
                "PersistentVolumeClaim {namespace}/{name} ({}): {outcome}",
                options.data_size.as_deref().unwrap_or("")
            ),
            ("Service", _) => format!(
                "Service {namespace}/{agent} (ports {}, {} mTLS): {outcome}",
                options.port, options.mtls_port
            ),
            ("Ingress", _) if applied.outcome == ApplyOutcome::Deleted => {
                format!("Ingress {namespace}/{agent}: deleted (no --host)")
            }
            ("Ingress", _) => format!(
                "Ingress {namespace}/{agent} (host {}): {outcome}",
                options.host.as_deref().unwrap_or("")
            ),
            ("NetworkPolicy", callers::NETWORK_POLICY) => format!(
                "NetworkPolicy {namespace}/{name} (port {} from {}; port {} from anywhere): {outcome}",
                options.mtls_port,
                callers::describe_namespaces(&callers),
                options.port
            ),
            ("NetworkPolicy", _) if applied.outcome == ApplyOutcome::Deleted => {
                format!("NetworkPolicy {namespace}/{name}: deleted (no --egress)")
            }
            ("NetworkPolicy", _) => match &prepared.egress {
                Some(plan) => egress::applied_line(namespace, plan, outcome),
                None => format!("NetworkPolicy {namespace}/{name}: {outcome}"),
            },
            (kind, _) => format!("{kind} {namespace}/{name}: {outcome}"),
        };
        io.line(&text);
        if applied.kind == "NetworkPolicy"
            && name == egress::EGRESS_POLICY
            && applied.outcome != ApplyOutcome::Deleted
            && let Some(plan) = &prepared.egress
        {
            egress::report_plan(io, plan);
        }
    };
    apply(cluster, namespace, agent, &objects, &skip, &mut say).await?;
    if let Some(note) = ahornblatt_agent_deploy::objects::strategy_note(&objects) {
        io.line(note);
    }
    if let Some(file) = &options.harness {
        crate::grants::after_deploy(services, io, agent, file).await;
    }
    if let Some(harness) = &harness {
        harness_schedules::reconcile(
            services,
            io,
            agent,
            harness,
            options.schedule_image.as_deref(),
            options.pull_secret.as_deref(),
        )
        .await?;
    }

    io.line(&format!(
        "waiting for the rollout and /health (at most {} s)",
        options.timeout
    ));
    let waited = wait_ready(
        cluster,
        namespace,
        agent,
        options.port,
        Duration::from_secs(options.timeout),
    )
    .await?;
    match waited {
        Waited::Ready => {
            io.line(&format!("agent {agent}: ready, /health answers ok"));
            io.line(&format!(
                "endpoint http://{agent}.{namespace}.svc:{}",
                options.port
            ));
            io.line(&format!(
                "mTLS endpoint https://{agent}.{namespace}.svc:{}",
                options.mtls_port
            ));
            if let Some(host) = &options.host {
                io.line(&format!("host {host}"));
            }
            Ok(0)
        }
        Waited::Failed(reason) => {
            report_failure(cluster, io, namespace, agent, &reason).await;
            Ok(1)
        }
    }
}

/// The agent's namespace and the text of its configuration, or what to do first.
async fn agent_state(
    cluster: &Cluster,
    agent: &str,
) -> Result<(String, String, Option<String>), String> {
    agent::validate_name(agent)?;
    let (namespace, owner) = ahornblatt_agent_deploy::gather::find_agent_namespace(cluster, agent)
        .await?
        .ok_or_else(|| {
            format!(
                "agent {agent} not found (create it with `ahornblatt-k8-ops agent add {agent}`)"
            )
        })?;
    let config = current_config(cluster, &namespace).await?.ok_or_else(|| {
        format!(
            "ConfigMap {namespace}/{CONFIG_MAP} not found: run `ahornblatt-k8-ops agent add {agent}`"
        )
    })?;
    Ok((namespace, config, owner))
}

pub(crate) enum Waited {
    Ready,
    Failed(String),
}

pub(crate) use ahornblatt_agent_deploy::rollout::{current_pod, pod_info, rolled_out};

/// Waits for the rollout, then for `/health` through the API server's service proxy.
pub(crate) async fn wait_ready(
    cluster: &Cluster,
    namespace: &str,
    agent: &str,
    port: u16,
    timeout: Duration,
) -> Result<Waited, String> {
    Ok(
        match rollout::wait(cluster, namespace, agent, port, timeout, &mut |_| {}).await? {
            rollout::Waited::Ready => Waited::Ready,
            rollout::Waited::Failed(reason) | rollout::Waited::TimedOut(reason) => {
                Waited::Failed(reason)
            }
        },
    )
}

/// What went wrong and the last lines of the pod's log.
async fn report_failure(
    cluster: &Cluster,
    io: &mut Io<'_>,
    namespace: &str,
    agent: &str,
    reason: &str,
) {
    report_failure_with(
        cluster,
        io,
        namespace,
        agent,
        reason,
        &format!(
            "next: `ahornblatt-k8-ops agent status {agent}`, `ahornblatt-k8-ops agent logs {agent}`"
        ),
    )
    .await;
}

/// Like `report_failure`, with the last line `next`.
pub(crate) async fn report_failure_with(
    cluster: &Cluster,
    io: &mut Io<'_>,
    namespace: &str,
    agent: &str,
    reason: &str,
    next: &str,
) {
    io.error(&format!("agent {agent}: {reason}"));
    if let Ok(Some(pod)) = current_pod(cluster, namespace, agent).await {
        let name = pod_info(&pod).name;
        let mut log = cluster
            .pod_log(namespace, &name, LOG_LINES)
            .await
            .unwrap_or_default();
        if log.trim().is_empty() {
            log = cluster
                .pod_log_previous(namespace, &name, LOG_LINES)
                .await
                .unwrap_or_default();
        }
        if log.trim().is_empty() {
            io.error("(the pod has no log)");
        } else {
            io.error(&format!("last lines of the log of pod {name}:"));
            for line in log.lines() {
                io.error(&format!("  {line}"));
            }
        }
    }
    io.error(next);
}

pub async fn status(
    services: &Services,
    io: &mut Io<'_>,
    agent: &str,
    json: bool,
) -> Result<(), String> {
    let cluster = &services.cluster;
    agent::validate_name(agent)?;
    let namespace = agent::find_namespace(cluster, agent)
        .await?
        .ok_or_else(|| format!("agent {agent} not found"))?;
    let deployment = cluster
        .get(&kinds::DEPLOYMENT, Some(&namespace), agent)
        .await
        .map_err(|error| format!("Deployment {agent}: {error}"))?;
    let token = server_token_exists(services, agent).await;
    let Some(deployment) = deployment else {
        if json {
            io.line(
                &json!({"agent": agent, "namespace": namespace, "deployed": false,
                "server_token": token})
                .to_string(),
            );
        } else {
            io.line(&format!(
                "agent {agent}: not deployed (`ahornblatt-k8-ops agent deploy {agent} --image <image>`)"
            ));
        }
        return Ok(());
    };
    let image = deployment["spec"]["template"]["spec"]["containers"][0]["image"]
        .as_str()
        .unwrap_or("")
        .to_owned();
    let pod = current_pod(cluster, &namespace, agent)
        .await?
        .map(|pod| pod_info(&pod));
    let service = cluster
        .get(&kinds::SERVICE, Some(&namespace), agent)
        .await
        .map_err(|error| format!("Service {agent}: {error}"))?;
    let endpoint = service.as_ref().and_then(|service| {
        service["spec"]["ports"][0]["port"]
            .as_u64()
            .map(|port| format!("http://{agent}.{namespace}.svc:{port}"))
    });
    let mtls_endpoint = service.as_ref().and_then(|service| {
        service["spec"]["ports"]
            .as_array()?
            .iter()
            .find(|port| port["name"] == "mtls")?["port"]
            .as_u64()
            .map(|port| format!("https://{agent}.{namespace}.svc:{port}"))
    });
    let host = cluster
        .get(&kinds::INGRESS, Some(&namespace), agent)
        .await
        .map_err(|error| format!("Ingress {agent}: {error}"))?
        .and_then(|ingress| {
            ingress["spec"]["rules"][0]["host"]
                .as_str()
                .map(str::to_owned)
        });
    let ready = rolled_out(&deployment) && pod.as_ref().is_some_and(|pod| pod.ready);
    let tracing = tracing_of(&deployment);
    let events = events_of(&deployment);
    let delegation = identity::url_of(&deployment);
    let writable = writable_places_of(&deployment);
    let egress_summary = egress::read(cluster, &namespace)
        .await?
        .map(|policy| egress::summary_of(&policy));
    if json {
        let pod_json = pod.as_ref().map(|pod| {
            json!({"name": pod.name, "phase": pod.phase, "ready": pod.ready,
                "restarts": pod.restarts, "waiting_reason": pod.waiting})
        });
        io.line(
            &json!({"agent": agent, "namespace": namespace, "deployed": true, "ready": ready,
                "image": image, "pod": pod_json, "endpoint": endpoint,
                "mtls_endpoint": mtls_endpoint, "host": host,
                "tracing": tracing.as_ref().map(|tracing| json!({
                    "endpoint": tracing.endpoint, "content": tracing.content})),
                "events": events, "identity": delegation, "writable": writable, "server_token": token,
                "egress": egress_summary.as_ref().map(|(destinations, port_only, strict)| json!({
                    "destinations": destinations, "port_restricted": port_only,
                    "strict": strict}))})
            .to_string(),
        );
        return Ok(());
    }
    io.line(&format!(
        "agent {agent} (namespace {namespace}): deployed, {}",
        if ready { "ready" } else { "not ready" }
    ));
    match &pod {
        Some(pod) => io.line(&format!(
            "pod {}: {}, {}ready, {} restart(s){}",
            pod.name,
            pod.phase,
            if pod.ready { "" } else { "not " },
            pod.restarts,
            pod.waiting
                .as_ref()
                .map(|reason| format!(", waiting: {reason}"))
                .unwrap_or_default()
        )),
        None => io.line("pod: none"),
    }
    io.line(&format!("image {image}"));
    if let Some(endpoint) = &endpoint {
        io.line(&format!("endpoint {endpoint}"));
    }
    if let Some(endpoint) = &mtls_endpoint {
        io.line(&format!("mTLS endpoint {endpoint}"));
    }
    if let Some(host) = &host {
        io.line(&format!("host {host}"));
    }
    io.line(&match &tracing {
        Some(tracing) => format!(
            "tracing: on ({}{})",
            tracing.endpoint,
            if tracing.content {
                ", with contents"
            } else {
                ""
            }
        ),
        None => "tracing: off".to_owned(),
    });
    io.line(if events { "events: on" } else { "events: off" });
    io.line(&match &delegation {
        Some(url) => format!("identity: on ({url})"),
        None => "identity: off".to_owned(),
    });
    io.line(&match &egress_summary {
        Some((destinations, port_only, strict)) => format!(
            "egress: {destinations} destinations, {} only port-restricted{}",
            port_only.len(),
            if *strict { " (strict)" } else { "" }
        ),
        None => "egress: off".to_owned(),
    });
    for place in &writable {
        io.line(&format!(
            "writable {place} (a directory of the data volume)"
        ));
    }
    io.line(&format!(
        "server token: {}",
        match token {
            Some(true) => "exists",
            Some(false) => "missing",
            None => "unknown (no OpenBao token)",
        }
    ));
    Ok(())
}

/// The folders of the spec tree that the pod of `deployment` may write: the data volume mounted
/// below the spec folder.
fn writable_places_of(deployment: &Value) -> Vec<String> {
    let prefix = format!("{}/", ahornblatt_agent_deploy::agent_files::SPEC_DIR);
    deployment["spec"]["template"]["spec"]["containers"][0]["volumeMounts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|mount| mount["name"] == "data")
        .filter_map(|mount| mount["mountPath"].as_str())
        .filter(|path| path.starts_with(&prefix))
        .map(str::to_owned)
        .collect()
}

/// Whether the server token exists; `None` if OpenBao cannot be asked.
async fn server_token_exists(services: &Services, agent: &str) -> Option<bool> {
    let bao = services.admin().ok()?;
    let path = format!("{}/{TOKEN_KEY}", agent::kv_prefix(agent));
    bao.kv_current_version(&services.settings.kv_mount, &path)
        .await
        .ok()
        .map(|version| version.is_some())
}

pub async fn logs(
    services: &Services,
    io: &mut Io<'_>,
    agent: &str,
    follow: bool,
    tail: u32,
    events_only: bool,
) -> Result<(), String> {
    let cluster = &services.cluster;
    agent::validate_name(agent)?;
    let namespace = agent::find_namespace(cluster, agent)
        .await?
        .ok_or_else(|| format!("agent {agent} not found"))?;
    let pod = current_pod(cluster, &namespace, agent)
        .await?
        .ok_or_else(|| {
            format!(
                "agent {agent} has no pod (is it deployed? `ahornblatt-k8-ops agent status {agent}`)"
            )
        })?;
    let name = pod_info(&pod).name;
    cluster
        .pod_log_stream(&namespace, &name, tail, follow, |chunk| {
            if events_only {
                // A chunk is complete lines; an event is a JSON object with an `event` field.
                for line in chunk.lines().filter(|line| line.starts_with("{\"event\":")) {
                    io.value(line);
                }
            } else {
                io.text(chunk);
            }
        })
        .await
        .map_err(|error| error.to_string())
}

pub async fn undeploy(
    services: &Services,
    io: &mut Io<'_>,
    agent: &str,
    purge_data: bool,
    yes: bool,
) -> Result<(), String> {
    let cluster = &services.cluster;
    agent::validate_name(agent)?;
    let namespace = agent::find_namespace(cluster, agent)
        .await?
        .ok_or_else(|| format!("agent {agent} not found"))?;
    // What is removed and what stays is decided by the library the studio uses as well.
    let plan = overview::plan_undeploy(cluster, agent, &namespace, purge_data).await?;
    if plan.found.is_empty() && !plan.kept_claim && plan.schedules.is_empty() {
        return Err(format!("agent {agent} is not deployed"));
    }
    io.line(&format!(
        "agent {agent} will be undeployed from namespace {namespace}:"
    ));
    for name in &plan.schedules {
        io.line(&format!("  Schedule {name}"));
    }
    for target in &plan.found {
        io.line(&format!("  {} {}", target.label, target.name));
    }
    for name in &plan.kept_schedules {
        io.line(&format!(
            "  kept: Schedule {name} (made by hand; `schedule remove {name}` deletes it)"
        ));
    }
    if plan.kept_claim {
        io.line(&format!(
            "  kept: PersistentVolumeClaim {} (use --purge-data to delete the data)",
            plan.claim
        ));
    }
    io.line(&format!(
        "  kept: identity, role, policy, secrets and the callers (ConfigMap {CALLERS_MAP}, NetworkPolicy {})",
        callers::NETWORK_POLICY
    ));
    if purge_data
        && !yes
        && plan
            .found
            .iter()
            .any(|target| target.label == "PersistentVolumeClaim")
        && !io.confirm()
    {
        return Err("cancelled, nothing was removed".to_owned());
    }
    let to_delete = overview::UndeployPlan {
        absent: Vec::new(),
        ..plan
    };
    overview::execute_undeploy(cluster, &to_delete, |step| {
        let namespace = match step.kind.as_str() {
            "Schedule" => ahornblatt_cluster_setup::schedules::NAMESPACE,
            _ => &namespace,
        };
        io.line(&format!(
            "{} {namespace}/{}: {}",
            step.kind, step.name, step.outcome
        ));
    })
    .await?;
    Ok(())
}
