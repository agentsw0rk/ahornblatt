//! `studio deploy | undeploy | secret set` (ADR-0137, stage 1): the objects and the rules are
//! `grauwolf_agent_deploy::studio`; this program checks the arguments, asks for the secret and
//! words the lines. The image is only named: the studio's code is private.

use std::time::Duration;

use grauwolf_agent_deploy::studio::{self, StudioSettings, Waited};

use crate::cli::{StudioCommand, StudioSecretCommand};
use crate::io::Io;
use crate::services::Services;

pub async fn run(
    services: &Services,
    io: &mut Io<'_>,
    command: StudioCommand,
) -> Result<i32, String> {
    match command {
        StudioCommand::Deploy {
            image,
            namespace,
            storage_size,
            storage_class,
            replicas,
            memory_limit,
            pull_secret,
            render,
            timeout,
        } => {
            let settings = checked(StudioSettings {
                image,
                namespace,
                storage_size,
                storage_class: Some(storage_class).filter(|class| !class.is_empty()),
                replicas,
                memory_limit,
                pull_secret,
            })?;
            if render {
                io.line(studio_yaml(&settings).trim_end());
                return Ok(0);
            }
            deploy(services, io, &settings, timeout).await
        }
        StudioCommand::Undeploy {
            namespace,
            purge_data,
            yes,
        } => undeploy(services, io, &namespace, purge_data, yes).await,
        StudioCommand::Secret {
            command: StudioSecretCommand::Set { name, namespace },
        } => {
            if !studio::SECRET_KEYS.contains(&name.as_str()) {
                return Err(format!(
                    "unknown secret '{name}' (known: {})",
                    studio::SECRET_KEYS.join(", ")
                ));
            }
            let value = io.read_secret(&format!("Value for {name} (hidden): "))?;
            studio::set_secret(&services.cluster, &namespace, &name, &value).await?;
            io.line(&format!(
                "secret {namespace}/{} key {name}: stored ({} bytes); the studio reads it again within about a minute",
                studio::SECRET,
                value.len()
            ));
            Ok(0)
        }
    }
}

fn studio_yaml(settings: &StudioSettings) -> String {
    grauwolf_agent_deploy::yaml::to_yaml(&studio::render(settings))
}

fn checked(settings: StudioSettings) -> Result<StudioSettings, String> {
    let image = settings.image.as_str();
    if image.is_empty() || image.contains("://") || image.chars().any(char::is_whitespace) {
        return Err(format!(
            "--image must be a plain image reference like registry.example.com/name:tag, not '{image}'"
        ));
    }
    if settings.replicas > 1 {
        return Err(
            "--replicas: stage 1 of ADR-0137 runs one studio (0 stops it); several instances need stage 2 (ownership and forwarding), which is not implemented yet"
                .to_owned(),
        );
    }
    let name_ok = |name: &str| {
        !name.is_empty()
            && name.len() <= 63
            && name
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            && !name.starts_with('-')
            && !name.ends_with('-')
    };
    if !name_ok(&settings.namespace) {
        return Err(format!(
            "--namespace '{}' is not a valid namespace name",
            settings.namespace
        ));
    }
    Ok(settings)
}

async fn deploy(
    services: &Services,
    io: &mut Io<'_>,
    settings: &StudioSettings,
    timeout: u64,
) -> Result<i32, String> {
    let cluster = &services.cluster;
    let namespace = settings.namespace.as_str();
    studio::apply(cluster, settings, &mut |applied| {
        io.line(&format!(
            "{} {}: {}",
            applied.kind,
            applied.name,
            applied.outcome.word()
        ));
    })
    .await?;
    if settings.replicas > 0 {
        match studio::wait_ready(cluster, namespace, Duration::from_secs(timeout)).await? {
            Waited::Ready => io.line("the studio is ready (/health answers)"),
            Waited::Failed(reason) => {
                io.error(&format!("error: the studio is not ready: {reason}"));
                io.error(&format!(
                    "next: kubectl -n {namespace} get pods; kubectl -n {namespace} logs deploy/{}",
                    studio::NAME
                ));
                return Ok(1);
            }
        }
    }
    io.line("next:");
    io.line(&format!(
        "  - tokens: grauwolf-k8-ops studio secret set github-token --namespace {namespace} (also github-login, registry-server, registry-username, registry-token, openbao-token)"
    ));
    io.line(&format!(
        "  - access: the tunnel is yours: point it at http://{}.{namespace}.svc:80 (only the namespace {} may reach the Service)",
        studio::NAME,
        studio::TUNNEL_NAMESPACE
    ));
    Ok(0)
}

async fn undeploy(
    services: &Services,
    io: &mut Io<'_>,
    namespace: &str,
    purge_data: bool,
    yes: bool,
) -> Result<i32, String> {
    let cluster = &services.cluster;
    studio::check_namespace(cluster, namespace).await?;
    if purge_data && !yes {
        io.line(&format!(
            "--purge-data deletes the namespace {namespace}: the volume with every workspace and the Secret with the tokens"
        ));
        if !io.confirm() {
            return Err("cancelled, nothing was removed".to_owned());
        }
    }
    let steps = studio::undeploy(cluster, namespace, purge_data).await?;
    for step in &steps {
        io.line(&format!(
            "{} {}: {}",
            step.kind,
            step.name,
            step.outcome.word()
        ));
    }
    if steps.is_empty() {
        io.line(&format!("no studio in namespace {namespace}"));
    } else if !purge_data {
        io.line(&format!(
            "kept: PersistentVolumeClaim grauwolf-studio-data and Secret {} (use --purge-data to delete them)",
            studio::SECRET
        ));
    }
    Ok(0)
}
