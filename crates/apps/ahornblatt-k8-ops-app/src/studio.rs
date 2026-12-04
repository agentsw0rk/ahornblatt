//! `studio deploy | undeploy | secret set` (ADR-0137, stage 1): the objects and the rules are
//! `ahornblatt_agent_deploy::studio`; this program checks the arguments, asks for the secret and
//! words the lines. The image is only named: the studio's code is private.

use std::time::Duration;

use ahornblatt_agent_deploy::studio::{self, StudioSettings, TunnelSource, Waited};
use ahornblatt_k8s::kinds;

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
            tunnel_namespace,
            tunnel_selector,
            render,
            timeout,
        } => {
            let tunnel = tunnel_of(tunnel_namespace, tunnel_selector)?;
            let tunnel_given = !tunnel.is_empty();
            let mut settings = checked(StudioSettings {
                image,
                namespace,
                storage_size,
                storage_class: Some(storage_class).filter(|class| !class.is_empty()),
                replicas,
                memory_limit,
                pull_secret,
                tunnel,
            })?;
            if render {
                io.line(studio_yaml(&settings).trim_end());
                return Ok(0);
            }
            if !tunnel_given {
                keep_existing_tunnel(services, io, &mut settings).await?;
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

/// A Kubernetes label name or value part: at most 63 characters, alphanumerics at both ends,
/// `-`, `_` and `.` inside (an empty value is allowed).
fn label_part_ok(part: &str, allow_empty: bool) -> bool {
    if part.is_empty() {
        return allow_empty;
    }
    let edge = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric());
    part.len() <= 63
        && edge(part.chars().next())
        && edge(part.chars().last())
        && part
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

fn label_key_ok(key: &str) -> bool {
    match key.split_once('/') {
        Some((prefix, name)) => {
            !prefix.is_empty()
                && prefix.len() <= 253
                && prefix.split('.').all(dns_label_ok)
                && label_part_ok(name, false)
        }
        None => label_part_ok(key, false),
    }
}

fn dns_label_ok(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 63
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !name.starts_with('-')
        && !name.ends_with('-')
}

/// `--tunnel-namespace` and `--tunnel-selector` as the tunnel sources; none given: the default.
fn tunnel_of(
    namespace: Option<String>,
    selector: Option<String>,
) -> Result<Vec<TunnelSource>, String> {
    let Some(namespace) = namespace else {
        if selector.is_some() {
            return Err(
                "--tunnel-selector requires --tunnel-namespace (the selector picks pods in that namespace)"
                    .to_owned(),
            );
        }
        return Ok(Vec::new());
    };
    if !dns_label_ok(&namespace) {
        return Err(format!(
            "--tunnel-namespace '{namespace}' is not a valid namespace name"
        ));
    }
    let mut pod_selector = std::collections::BTreeMap::new();
    for pair in selector.iter().flat_map(|text| text.split(',')) {
        let valid = pair
            .split_once('=')
            .filter(|(key, value)| label_key_ok(key) && label_part_ok(value, true));
        let Some((key, value)) = valid else {
            return Err(format!(
                "--tunnel-selector: '{pair}' is not a label like key=value (keys and values: letters, digits, '-', '_', '.'; at most 63 characters; start and end with a letter or digit)"
            ));
        };
        pod_selector.insert(key.to_owned(), value.to_owned());
    }
    Ok(vec![TunnelSource {
        namespace,
        pod_selector,
    }])
}

/// Without tunnel options an existing NetworkPolicy keeps its tunnel (a deploy must not reset a
/// tunnel set up earlier); only the first deploy gets the default.
async fn keep_existing_tunnel(
    services: &Services,
    io: &mut Io<'_>,
    settings: &mut StudioSettings,
) -> Result<(), String> {
    if let Some(kept) = studio::existing_tunnel(&services.cluster, &settings.namespace).await? {
        settings.tunnel = kept;
        io.line(&format!(
            "tunnel: keeping {} (from the existing NetworkPolicy; pass --tunnel-namespace to change it)",
            describe_all(&settings.tunnel)
        ));
    }
    Ok(())
}

fn describe_all(sources: &[TunnelSource]) -> String {
    sources
        .iter()
        .map(TunnelSource::describe)
        .collect::<Vec<_>>()
        .join(" or ")
}

/// A warning for a tunnel source without any pod (read-only; a failed read is no warning).
async fn tunnel_warnings(
    cluster: &ahornblatt_k8s::Cluster,
    settings: &StudioSettings,
) -> Vec<String> {
    let mut warnings = Vec::new();
    for source in settings.tunnel_sources() {
        let selector = source.selector_text();
        let pods = cluster
            .list(
                &kinds::POD,
                Some(&source.namespace),
                Some(selector.as_str()).filter(|s| !s.is_empty()),
            )
            .await;
        if pods.is_ok_and(|pods| pods.is_empty()) {
            let what = if selector.is_empty() {
                String::new()
            } else {
                format!(" ({selector})")
            };
            warnings.push(format!(
                "warning: no tunnel pod found in {}{what}: the studio would be unreachable through it",
                source.namespace
            ));
        }
    }
    warnings
}

fn studio_yaml(settings: &StudioSettings) -> String {
    ahornblatt_agent_deploy::yaml::to_yaml(&studio::render(settings))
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
    for warning in tunnel_warnings(cluster, settings).await {
        io.error(&warning);
    }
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
        "  - tokens: ahornblatt-k8-ops studio secret set github-token --namespace {namespace} (also github-login, optional: git user, x-access-token without it; registry-server, registry-username, registry-token, openbao-token)"
    ));
    io.line(&format!(
        "  - access: the tunnel is yours: point it at http://{}.{namespace}.svc:80 (only {} may reach the Service)",
        studio::NAME,
        describe_all(&settings.tunnel_sources())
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
            "kept: PersistentVolumeClaim ahornblatt-studio-data and Secret {} (use --purge-data to delete them)",
            studio::SECRET
        ));
    }
    Ok(0)
}
