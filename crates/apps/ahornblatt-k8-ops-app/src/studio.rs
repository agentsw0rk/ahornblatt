//! `studio deploy | undeploy | secret set` (ADR-0137, stage 1): the objects and the rules are
//! `ahornblatt_agent_deploy::studio`; this program checks the arguments, asks for the secret and
//! words the lines. The image is only named: the studio's code is private.

use std::time::Duration;

use ahornblatt_agent_deploy::studio::{
    self, AssistantSettings, StudioIdentity, StudioSettings, TunnelSource, Waited,
};
use ahornblatt_k8s::kinds;

use crate::cli::{StudioCommand, StudioDeployArgs, StudioSecretCommand};
use crate::identity;
use crate::io::Io;
use crate::probe;
use crate::services::Services;

pub async fn run(
    services: &Services,
    io: &mut Io<'_>,
    command: StudioCommand,
) -> Result<i32, String> {
    match command {
        StudioCommand::Deploy(args) => {
            let StudioDeployArgs {
                image,
                namespace,
                storage_size,
                storage_class,
                replicas,
                memory_limit,
                pull_secret,
                tunnel_namespace,
                tunnel_selector,
                identity,
                assistant_image,
                assistant_provider,
                replace_assistant,
                otel,
                otel_endpoint,
                no_assistant,
                render,
                timeout,
            } = *args;
            let tunnel = tunnel_of(tunnel_namespace, tunnel_selector)?;
            // Read before anything is written: no identity service, no deploy (names the next step).
            let identity = match identity {
                true => Some(identity::for_agents(services).await?),
                false => None,
            };
            let tunnel_given = !tunnel.is_empty();
            let studio_image = image.clone();
            let mut settings = checked(StudioSettings {
                image,
                namespace,
                storage_size,
                storage_class: Some(storage_class).filter(|class| !class.is_empty()),
                replicas,
                memory_limit,
                pull_secret,
                tunnel,
                identity: identity.as_ref().map(|(url, spiffe_id)| StudioIdentity {
                    url: url.clone(),
                    spiffe_id: spiffe_id.clone(),
                }),
                assistant: None,
                otel: otel.then(|| ahornblatt_agent_deploy::OtelSettings {
                    endpoint: otel_endpoint
                        .unwrap_or_else(|| crate::deploy::DEFAULT_OTEL_ENDPOINT.to_owned()),
                    content: false,
                }),
            })?;
            // After the checks of the studio's own arguments: the image name is derived from it.
            if !no_assistant {
                let mut assistant = assistant_of(
                    services,
                    &studio_image,
                    (assistant_image, assistant_provider),
                    render,
                )
                .await?;
                assistant.replace_own_image = replace_assistant;
                settings.assistant = Some(assistant);
            }
            if render {
                io.line(studio_yaml(&settings).trim_end());
                return Ok(0);
            }
            if !tunnel_given {
                keep_existing_tunnel(services, io, &mut settings).await?;
            }
            if !render
                && let Some(plan) = studio::assistant_egress(
                    &services.cluster,
                    &crate::egress::Resolver::default(),
                    &settings,
                )
                .await?
            {
                for warning in &plan.warnings {
                    io.error(&format!("warning: {warning}"));
                }
                if let Some(assistant) = &mut settings.assistant {
                    assistant.egress_policy = Some(plan.policy);
                }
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
            if !studio::SECRET_KEYS.contains(&name.as_str())
                && !studio::ASSISTANT_KEYS.contains(&name.as_str())
            {
                return Err(format!(
                    "unknown secret '{name}' (known: {}; for the assistant: {})",
                    studio::SECRET_KEYS.join(", "),
                    studio::ASSISTANT_KEYS.join(", ")
                ));
            }
            let value = io.read_secret(&format!("Value for {name} (hidden): "))?;
            studio::set_secret(&services.cluster, &namespace, &name, &value).await?;
            if studio::ASSISTANT_KEYS.contains(&name.as_str()) {
                io.line(&format!(
                    "secret {namespace}/{} key {name}: stored ({} bytes); the assistant reads it at its start: kubectl -n {namespace} rollout restart deploy/{}",
                    studio::ASSISTANT_SECRET,
                    value.len(),
                    studio::ASSISTANT
                ));
                return Ok(0);
            }
            let read = match name == studio::A2A_TOKEN_KEY {
                true => format!(
                    "the studio reads it at its start: kubectl -n {namespace} rollout restart deploy/{}",
                    studio::NAME
                ),
                false => "the studio reads it again within about a minute".to_owned(),
            };
            io.line(&format!(
                "secret {namespace}/{} key {name}: stored ({} bytes); {read}",
                studio::SECRET,
                value.len()
            ));
            Ok(0)
        }
    }
}

/// The assistant of this deploy: its image (given, or the studio image's with the assistant's
/// name), the cluster's trust domain (read; `--render` reads nothing and shows a placeholder) and a
/// fresh token for the plain port (nobody sees it; only written when the Secret is new).
async fn assistant_of(
    services: &Services,
    studio_image: &str,
    (image, provider): (Option<String>, Option<String>),
    render: bool,
) -> Result<AssistantSettings, String> {
    if let Some(provider) = &provider {
        studio::model_key_of(provider)?;
    }
    let image = match image {
        Some(image) => image,
        None => assistant_image_of(studio_image)?,
    };
    if image.is_empty() || image.contains("://") || image.chars().any(char::is_whitespace) {
        return Err(format!(
            "--assistant-image must be a plain image reference like registry.example.com/name:tag, not '{image}'"
        ));
    }
    let trust_domain = match render {
        true => "<trust-domain>".to_owned(),
        false => crate::spire::trust_domain(&services.cluster, &services.settings)
            .await
            .map_err(|error| format!("the assistant needs the trust domain of SPIRE: {error} (--no-assistant skips the assistant)"))?,
    };
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes)
        .map_err(|error| format!("no random bytes for the token: {error}"))?;
    Ok(AssistantSettings {
        image,
        trust_domain,
        server_token: bytes.iter().map(|b| format!("{b:02x}")).collect(),
        provider,
        egress_policy: None,
        replace_own_image: false,
    })
}

/// `registry/team/ahornblatt-studio:0.3.4` -> `registry/team/ahornblatt-assistant:0.3.4`.
fn assistant_image_of(studio_image: &str) -> Result<String, String> {
    let (path, name_and_tag) = studio_image.rsplit_once('/').unwrap_or(("", studio_image));
    match name_and_tag.strip_prefix(studio::NAME) {
        Some(rest) if rest.starts_with(':') || rest.starts_with('@') || rest.is_empty() => {
            let name = format!("{}{rest}", studio::ASSISTANT);
            Ok(match path {
                "" => name,
                path => format!("{path}/{name}"),
            })
        }
        _ => Err(format!(
            "cannot derive the assistant image from '{studio_image}' (its name is not {}): pass --assistant-image <ref> or --no-assistant",
            studio::NAME
        )),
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
    if settings.assistant.is_some() && namespace != studio::DEFAULT_NAMESPACE {
        io.error(&format!(
            "warning: the assistant image trusts the studio in namespace {}: build it with `scripts/build-studio-image.sh local --assistant --studio-namespace {namespace}` or the assistant will refuse to call the studio",
            studio::DEFAULT_NAMESPACE
        ));
    }
    if let Some(assistant) = &settings.assistant
        && let Some(live) = studio::assistant_deployment(cluster, namespace)
            .await?
            .filter(|live| live.own_image)
    {
        if assistant.replace_own_image {
            io.line(&format!(
                "the release image {} replaces the own image {} of the assistant",
                assistant.image, live.image
            ));
        } else {
            io.line(&format!(
                "the assistant keeps its own image {} (deployed from the assistant workspace in the studio); --replace-assistant goes back to {}",
                live.image, assistant.image
            ));
        }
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
    if let Some(key) = settings
        .assistant
        .as_ref()
        .and_then(|assistant| assistant.provider.as_deref())
        .and_then(|provider| studio::model_key_of(provider).ok().flatten())
        && studio::model_key_missing(cluster, namespace, key).await?
    {
        let flag = if namespace == studio::DEFAULT_NAMESPACE {
            String::new()
        } else {
            format!(" --namespace {namespace}")
        };
        io.error(&format!(
            "warning: the assistant has no {key} in its Secret and cannot answer: printf '%s' \"$KEY\" | ahornblatt-k8-ops studio secret set {key}{flag}, then kubectl -n {namespace} rollout restart deploy/{}",
            studio::ASSISTANT
        ));
    }
    if let Some(studio_identity) = &settings.identity {
        // The identity service's ingress admits only namespaces with the agent label, which the
        // studio's namespace must not get: a policy of its own (the probe's pattern).
        let port = studio_identity
            .url
            .rsplit(':')
            .next()
            .and_then(|port| port.trim_end_matches('/').parse().ok())
            .unwrap_or(identity::DEFAULT_MTLS_PORT);
        identity::ensure_policy_object(
            cluster,
            io,
            identity::NAMESPACE,
            &probe::identity_ingress_policy_object(namespace, port),
            &format!("the identity service's mTLS port from namespace {namespace}"),
        )
        .await?;
    }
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
    if settings.replicas > 0 && settings.assistant.is_some() {
        match ahornblatt_agent_deploy::rollout::wait(
            cluster,
            namespace,
            studio::ASSISTANT,
            8080,
            Duration::from_secs(timeout),
            &mut |_| {},
        )
        .await?
        {
            ahornblatt_agent_deploy::rollout::Waited::Ready => io.line(
                "the assistant is ready (/health answers; its mTLS port admits only the studio)",
            ),
            ahornblatt_agent_deploy::rollout::Waited::Failed(reason)
            | ahornblatt_agent_deploy::rollout::Waited::TimedOut(reason) => {
                io.error(&format!("error: the assistant is not ready: {reason}"));
                io.error(&format!(
                    "next: kubectl -n {namespace} get pods; kubectl -n {namespace} logs deploy/{}",
                    studio::ASSISTANT
                ));
                return Ok(1);
            }
        }
    }
    io.line("next:");
    if settings.assistant.is_some() {
        io.line(&format!(
            "  - model keys of the assistant: ahornblatt-k8-ops studio secret set ANTHROPIC_API_KEY --namespace {namespace} (or OPENAI_API_KEY, GEMINI_API_KEY, OPENROUTER_API_KEY, MISTRAL_API_KEY, GROQ_API_KEY), then kubectl -n {namespace} rollout restart deploy/{}",
            studio::ASSISTANT
        ));
    }
    io.line(&format!(
        "  - tokens: ahornblatt-k8-ops studio secret set github-token --namespace {namespace} (also github-login, optional: git user, x-access-token without it; registry-server, registry-username, registry-token, openbao-token; a2a-token: lets other A2A clients use /a2a, then restart the studio)"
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
    remove_identity_policy(cluster, io, namespace).await?;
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

/// Deletes the policy of `studio deploy --identity` in the identity namespace (only one this
/// program made).
async fn remove_identity_policy(
    cluster: &ahornblatt_k8s::Cluster,
    io: &mut Io<'_>,
    namespace: &str,
) -> Result<(), String> {
    let name = probe::identity_policy_name(namespace);
    let ours = cluster
        .get(&kinds::NETWORK_POLICY, Some(identity::NAMESPACE), &name)
        .await
        .map_err(|error| format!("NetworkPolicy {name}: {error}"))?
        .is_some_and(|policy| {
            policy["metadata"]["labels"]["app.kubernetes.io/managed-by"].as_str()
                == Some("ahornblatt-k8-ops")
        });
    if ours {
        cluster
            .delete(&kinds::NETWORK_POLICY, Some(identity::NAMESPACE), &name)
            .await
            .map_err(|error| format!("NetworkPolicy {name}: {error}"))?;
        io.line(&format!(
            "NetworkPolicy {}/{name}: deleted",
            identity::NAMESPACE
        ));
    }
    Ok(())
}
