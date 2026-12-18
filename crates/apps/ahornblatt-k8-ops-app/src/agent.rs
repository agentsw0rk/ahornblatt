//! `agent add | list | remove | check` (and, in `deploy`, `deploy | status | logs | undeploy`): one agent, one namespace, one OpenBao role and policy
//! (ADR-0120 decision 2).

use ahornblatt_agent_deploy::owner::{OwnerAction, owner_patch};
use ahornblatt_cluster_setup::add::{self, AddRequest, owner_line};
pub use ahornblatt_cluster_setup::agent::*;
use ahornblatt_cluster_setup::remove;
use ahornblatt_k8s::{Cluster, kinds};
use serde_json::{Value, json};

use crate::callers;
use crate::check;
use crate::cli::AgentCommand;
use crate::deploy::{self, DeployOptions};
use crate::io::Io;
use crate::services::Services;
use crate::spire;

pub async fn run(
    services: &Services,
    io: &mut Io<'_>,
    command: AgentCommand,
) -> Result<i32, String> {
    match command {
        AgentCommand::Add {
            name,
            harness,
            owner,
            adopt,
            namespace,
            pull_secret,
        } => {
            let harness_file = harness.clone();
            let (name, namespace, owner) = match (harness, name) {
                (Some(file), _) => {
                    let harness = crate::harness::read(&file)?;
                    let placement = crate::harness::place(&file, &harness)?;
                    let namespace = one_source(
                        "--namespace",
                        "namespace",
                        namespace,
                        harness.namespace.clone(),
                    )?
                    .unwrap_or(placement.identity.namespace);
                    (placement.identity.name, Some(namespace), placement.owner)
                }
                (None, Some(name)) => (name, namespace, owner),
                (None, None) => unreachable!("clap requires a name or --harness"),
            };
            let agent = name.clone();
            add_agent(
                services,
                io,
                AddRequest {
                    agent: name,
                    namespace,
                    pull_secret,
                    owner,
                    adopt,
                },
            )
            .await?;
            if let Some(file) = harness_file {
                crate::grants::after_add(services, io, &agent, &file).await;
            }
            Ok(0)
        }
        AgentCommand::List { json } => list(services, io, json).await.map(|()| 0),
        AgentCommand::Remove {
            name,
            purge_secrets,
            yes,
        } => remove(services, io, &name, purge_secrets, yes)
            .await
            .map(|()| 0),
        AgentCommand::Allow { target, from, user } => {
            callers::allow(services, io, &target, &from, user)
                .await
                .map(|()| 0)
        }
        AgentCommand::Deny { target, from } => callers::deny(services, io, &target, &from)
            .await
            .map(|()| 0),
        AgentCommand::Callers { target, json } => {
            callers::list(services, io, &target, json).await.map(|()| 0)
        }
        AgentCommand::Token { command } => crate::access::token(services, io, command)
            .await
            .map(|()| 0),
        AgentCommand::User { command } => {
            crate::access::user(services, io, command).await.map(|()| 0)
        }
        AgentCommand::Check {
            name,
            image,
            variables,
            timeout,
        } => check::run(services, io, &name, &image, variables, timeout).await,
        AgentCommand::Build {
            harness,
            project,
            namespace,
            kaniko_image,
            registry_secret,
            git_secret,
            timeout,
        } => {
            let options = crate::build::BuildOptions {
                harness,
                project,
                namespace,
                kaniko_image,
                registry_secret,
                git_secret,
                timeout,
            };
            crate::build::run(services, io, options).await
        }
        AgentCommand::Deploy {
            schedule_image,
            name,
            harness,
            image,
            spec,
            env,
            host,
            tls_issuer,
            ingress_class,
            port,
            mtls_port,
            data_size,
            cpu,
            memory,
            pull_secret,
            otel,
            otel_endpoint,
            otel_content,
            events,
            identity,
            egress,
            egress_strict,
            cluster_cidr,
            egress_dns_namespace,
            egress_dns_selector,
            adopt,
            timeout,
            render,
        } => {
            let harness = harness
                .map(|file| crate::harness::read(&file).map(|read| (file, read)))
                .transpose()?;
            let mut placement = None;
            let mut worker = None;
            let harness_file = harness.as_ref().map(|(file, _)| file.clone());
            // The harness's `egress` is the one source of the switch (decision 6).
            let harness_egress = harness.as_ref().is_some_and(|(_, harness)| harness.egress);
            if harness_egress && egress {
                return Err(
                    "--egress: the harness file sets `egress` already; change it there or leave the flag out"
                        .to_owned(),
                );
            }
            let egress = egress || harness_egress;
            // Likewise `identity` (ADR-0144 D7).
            let harness_identity = harness
                .as_ref()
                .is_some_and(|(_, harness)| harness.identity);
            if harness_identity && identity {
                return Err(
                    "--identity: the harness file sets `identity` already; change it there or leave the flag out"
                        .to_owned(),
                );
            }
            let identity = identity || harness_identity;
            let egress_defaults = match &harness {
                Some((file, harness)) => ahornblatt_agent_deploy::harness::egress_options(
                    harness,
                    &ahornblatt_agent_tree::harness_config(file)?,
                ),
                None => crate::egress::EgressOptions::default(),
            };
            let in_harness = harness
                .as_ref()
                .and_then(|(_, harness)| harness.observability.clone())
                .unwrap_or_default();
            // Each setting comes from the flag or from the harness file, never both.
            let refuse_twice = |flag: &str, field: &str, flag_given: bool, in_file: bool| {
                if flag_given && in_file {
                    Err(format!(
                        "{flag}: the harness file sets `{field}` already; change it there or leave the flag out"
                    ))
                } else {
                    Ok(flag_given || in_file)
                }
            };
            // A harness without `observability` takes the workspace's trace default (ADR-0145 D4).
            let (workspace_otel, workspace_endpoint) = match &harness {
                Some((file, harness)) => {
                    let config = ahornblatt_agent_tree::harness_config(file)?;
                    (
                        config.otel && harness.observability.is_none(),
                        config.otel_endpoint,
                    )
                }
                None => (false, None),
            };
            let otel_on = refuse_twice("--otel", "observability.otel", otel, in_harness.otel)?
                || workspace_otel;
            let otel_content = refuse_twice(
                "--otel-content",
                "observability.otel_content",
                otel_content,
                in_harness.otel_content,
            )?;
            let events = refuse_twice(
                "--events",
                "observability.events",
                events,
                in_harness.events,
            )?;
            let otel_endpoint = one_source(
                "--otel-endpoint",
                "observability.otel_endpoint",
                otel_endpoint,
                in_harness.otel_endpoint,
            )?;
            if !otel_on {
                if otel_endpoint.is_some() {
                    return Err(
                        "--otel-endpoint needs --otel (or `observability.otel` in the harness file)"
                            .to_owned(),
                    );
                }
                if otel_content {
                    return Err(
                        "--otel-content needs --otel (or `observability.otel` in the harness file)"
                            .to_owned(),
                    );
                }
            }
            if !egress && egress_strict {
                return Err(
                    "--egress-strict needs --egress (or `egress` in the harness file)".to_owned(),
                );
            }
            if !egress && !cluster_cidr.is_empty() {
                return Err(
                    "--cluster-cidr needs --egress (or `egress` in the harness file)".to_owned(),
                );
            }
            let (
                name,
                image,
                port,
                env,
                replicas,
                cpu,
                memory,
                data_size,
                host,
                tls_issuer,
                ingress_class,
            ) = match (name, harness) {
                (Some(name), _) => (
                    name,
                    image,
                    port,
                    env,
                    1,
                    cpu,
                    memory,
                    data_size,
                    host,
                    tls_issuer,
                    ingress_class,
                ),
                (None, Some((file, harness))) => {
                    let placed = crate::harness::place(&file, &harness)?;
                    // A worker has no spec tree: its envelopes are the input (ADR-0142).
                    if harness.is_worker() {
                        let links = ahornblatt_agent_tree::HarnessLinks::for_harness_file(&file)?;
                        worker = Some(ahornblatt_agent_tree::worker_source(
                            &file, &harness, &links,
                        )?);
                    }
                    // The workspace's Ollama address joins the env of a spec tree that uses
                    // Ollama (ADR-0128 H14).
                    let (harness, ollama) = if worker.is_some() {
                        (
                            harness,
                            ahornblatt_agent_deploy::ollama::OllamaHost::NotUsed,
                        )
                    } else {
                        ahornblatt_agent_deploy::ollama::for_harness_file(&harness, &file)?
                    };
                    if ollama == ahornblatt_agent_deploy::ollama::OllamaHost::Missing {
                        io.error(&format!(
                            "warning: {}",
                            ahornblatt_agent_deploy::ollama::MISSING
                        ));
                    }
                    let agent = placed.identity.name.clone();
                    placement = Some(placed);
                    // Without an image, the default of the workspace's registry (ADR-0128 H7).
                    let image = match one_source("--image", "image", image, harness.image.clone())?
                    {
                        Some(image) => Some(image),
                        None => ahornblatt_agent_tree::harness_registry(&file)?.map(|registry| {
                            harness.default_image(&registry, env!("CARGO_PKG_VERSION"))
                        }),
                    };
                    // The harness's values go through the same checks as `--env`.
                    let in_harness = (!harness.env.is_empty()).then(|| {
                        harness
                            .env
                            .iter()
                            .map(|(name, value)| format!("{name}={value}"))
                            .collect()
                    });
                    (
                        agent,
                        image,
                        one_source("--port", "port", port, harness.port)?,
                        one_source("--env", "env", (!env.is_empty()).then_some(env), in_harness)?
                            .unwrap_or_default(),
                        harness.replicas.unwrap_or(1),
                        one_source(
                            "--cpu",
                            "resources.cpu",
                            cpu,
                            harness.resources.as_ref().and_then(|r| r.cpu.clone()),
                        )?,
                        one_source(
                            "--memory",
                            "resources.memory",
                            memory,
                            harness.resources.as_ref().and_then(|r| r.memory.clone()),
                        )?,
                        one_source("--data-size", "data_size", data_size, harness.data_size)?,
                        one_source(
                            "--host",
                            "ingress.host",
                            host,
                            harness.ingress.as_ref().map(|i| i.host.clone()),
                        )?,
                        one_source(
                            "--tls-issuer",
                            "ingress.tls_issuer",
                            tls_issuer,
                            harness.ingress.as_ref().and_then(|i| i.tls_issuer.clone()),
                        )?,
                        one_source(
                            "--ingress-class",
                            "ingress.class",
                            ingress_class,
                            harness.ingress.as_ref().and_then(|i| i.class.clone()),
                        )?,
                    )
                }
                (None, None) => unreachable!("clap requires a name or --harness"),
            };
            let port = port.unwrap_or(deploy::DEFAULT_PORT);
            let image = image.ok_or(
                "no image: give --image, set `image` in the harness file or `[harness] registry` in ahornblatt.toml",
            )?;
            let options = DeployOptions {
                name,
                image,
                spec,
                env,
                host,
                tls_issuer,
                ingress_class,
                replicas,
                port,
                mtls_port,
                data_size,
                cpu,
                memory,
                pull_secret,
                otel: otel_on.then(|| deploy::OtelOptions {
                    endpoint: otel_endpoint
                        .or(workspace_endpoint)
                        .unwrap_or_else(|| deploy::DEFAULT_OTEL_ENDPOINT.to_owned()),
                    content: otel_content,
                }),
                events,
                identity,
                egress: egress.then(|| {
                    // The harness file and the workspace give the defaults, the flags win.
                    let mut options = egress_defaults;
                    options.strict |= egress_strict;
                    if !cluster_cidr.is_empty() {
                        options.cluster_cidrs = cluster_cidr;
                    }
                    if let Some(namespace) = egress_dns_namespace {
                        options.dns_namespace = namespace;
                    }
                    if let Some(selector) = egress_dns_selector {
                        options.dns_selector = selector;
                    }
                    options
                }),
                timeout,
                render,
                adopt,
                owner: placement.as_ref().and_then(|p| p.owner.clone()),
                namespace: placement.map(|p| p.identity.namespace),
                harness: harness_file,
                schedule_image,
                worker,
            };
            deploy::deploy(services, io, options).await
        }
        AgentCommand::Status { name, json } => {
            deploy::status(services, io, &name, json).await.map(|()| 0)
        }
        AgentCommand::Logs {
            name,
            follow,
            tail,
            events_only,
        } => deploy::logs(services, io, &name, follow, tail, events_only)
            .await
            .map(|()| 0),
        AgentCommand::Undeploy {
            name,
            purge_data,
            yes,
        } => deploy::undeploy(services, io, &name, purge_data, yes)
            .await
            .map(|()| 0),
    }
}

/// Writes the owner decided by `check_owner` on an existing namespace (`agent deploy`).
pub(crate) async fn write_owner(
    cluster: &Cluster,
    io: &mut Io<'_>,
    namespace: &str,
    action: &OwnerAction,
) -> Result<(), String> {
    let owner = match action {
        OwnerAction::Keep => return Ok(()),
        OwnerAction::Set(owner) | OwnerAction::Replace { to: owner, .. } => owner,
    };
    cluster
        .patch(&kinds::NAMESPACE, None, namespace, &owner_patch(owner))
        .await
        .map_err(|error| format!("namespace {namespace}: {error}"))?;
    io.line(&owner_line(namespace, action));
    Ok(())
}

/// Creates the server token if there is none and maps it in the configuration; prints what it
/// does (the work is in `ahornblatt-cluster-setup`).
pub(crate) async fn ensure_token(
    services: &Services,
    io: &mut Io<'_>,
    agent: &str,
    namespace: &str,
    config: &str,
) -> Result<String, String> {
    add::ensure_token(
        services,
        &mut |step| io.line(&step.line),
        agent,
        namespace,
        config,
    )
    .await
}

/// Copies the image pull secret `namespace/name` into `target` under the same name.
pub(crate) async fn copy_pull_secret(
    cluster: &Cluster,
    io: &mut Io<'_>,
    reference: &str,
    target: &str,
) -> Result<String, String> {
    add::copy_pull_secret(cluster, &mut |step| io.line(&step.line), reference, target).await
}

/// `agent add`: the work is in `ahornblatt-cluster-setup`, every step is one line.
async fn add_agent(
    services: &Services,
    io: &mut Io<'_>,
    request: AddRequest,
) -> Result<(), String> {
    add::add(services, &request, &mut |step| io.line(&step.line)).await
}

async fn list(services: &Services, io: &mut Io<'_>, json: bool) -> Result<(), String> {
    let found = agents(&services.cluster).await?;
    let trust_domain = spire::trust_domain(&services.cluster, &services.settings)
        .await
        .ok();
    let rows: Vec<Value> = found
        .iter()
        .map(|(agent, namespace)| {
            let id = trust_domain
                .as_deref()
                .map(|domain| spire::spiffe_id(domain, namespace, agent));
            json!({"agent": agent, "namespace": namespace, "spiffe_id": id})
        })
        .collect();
    if json {
        io.line(&Value::Array(rows).to_string());
    } else if rows.is_empty() {
        io.line("no agents (create one with `ahornblatt-k8-ops agent add <name>`)");
    } else {
        for row in rows {
            io.line(&format!(
                "{}  namespace {}  {}",
                row["agent"].as_str().unwrap_or(""),
                row["namespace"].as_str().unwrap_or(""),
                row["spiffe_id"]
                    .as_str()
                    .unwrap_or("(trust domain unknown)")
            ));
        }
    }
    Ok(())
}

async fn remove(
    services: &Services,
    io: &mut Io<'_>,
    agent: &str,
    purge_secrets: bool,
    yes: bool,
) -> Result<(), String> {
    let plan = remove::plan(services, agent).await?;

    io.line(&format!("agent {agent} will be removed:"));
    if let Some(namespace) = &plan.namespace {
        io.line(&format!("  namespace {namespace} with everything in it"));
        if plan.deployed {
            io.line("    including the deployed agent (Deployment, Service, Ingress, data volume)");
        }
        for (other, other_ns) in &plan.allowing {
            io.line(&format!(
                "  its entry in the callers of {other} (namespace {other_ns}) and the NetworkPolicy there"
            ));
        }
    }
    if plan.role_exists {
        io.line(&format!(
            "  OpenBao role auth/{}/role/{}",
            plan.jwt_mount, plan.role
        ));
    }
    if plan.policy_exists {
        io.line(&format!("  OpenBao policy {}", plan.role));
    }
    if purge_secrets {
        io.line(&format!(
            "  {} secret(s) under {} (all versions)",
            plan.secrets.len(),
            plan.secrets_path
        ));
    } else if !plan.secrets.is_empty() {
        io.line(&format!(
            "  kept: {} secret(s) under {} (use --purge-secrets to delete them)",
            plan.secrets.len(),
            plan.secrets_path
        ));
    }
    if !yes && !io.confirm() {
        return Err("cancelled, nothing was removed".to_owned());
    }

    remove::execute(services, &plan, purge_secrets, |step| io.line(&step.line)).await?;
    Ok(())
}

/// A setting of `agent deploy --harness` comes from the flag or from the harness file, never both
/// (ADR-0128 decision 6).
fn one_source<T>(
    flag: &str,
    field: &str,
    given: Option<T>,
    in_harness: Option<T>,
) -> Result<Option<T>, String> {
    match (given, in_harness) {
        (Some(_), Some(_)) => Err(format!(
            "{flag}: the harness file sets `{field}` already; change it there or leave the flag out"
        )),
        (given, in_harness) => Ok(given.or(in_harness)),
    }
}
