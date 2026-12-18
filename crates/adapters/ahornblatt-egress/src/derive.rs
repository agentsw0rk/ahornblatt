//! What a spec names: every place that holds a destination.

use ahornblatt_agent_tree::AgentTree;
use ahornblatt_spec::{AgentSpec, WorkerEnvelope, escape_pointer_token, split_model_pattern};

use crate::collect::Collector;
use crate::providers::{self, BEDROCK_DEFAULT_REGION};
use crate::target;
use crate::{Destination, Phase};

/// The OpenTelemetry variable that holds the OTLP endpoint.
pub const OTLP_ENDPOINT: &str = "OTEL_EXPORTER_OTLP_ENDPOINT";
/// The variable of the System One (RKEV) service.
pub const RKEV_BASE_URL: &str = "RKEV_BASE_URL";

/// What the derivation takes besides the specs.
#[derive(Debug, Clone, Default)]
pub struct Options<'a> {
    /// The text of a `ahornblatt.toml`: its `[credentials.openbao] address` is a destination.
    pub credentials_toml: Option<&'a str>,
    /// The agent exports OpenTelemetry spans (`--otel`).
    pub otel: bool,
}

/// The text of the `ahornblatt.toml` next to the root spec of `tree`, if there is one.
pub fn credentials_file(tree: &AgentTree) -> Option<String> {
    std::fs::read_to_string(tree.root().base_dir().join("ahornblatt.toml")).ok()
}

/// The destinations of every spec of `tree`, sorted, merged and lower case.
pub fn derive_tree(tree: &AgentTree, options: &Options) -> Vec<Destination> {
    let mut collector = Collector::default();
    for (index, node) in tree.nodes().iter().enumerate() {
        let origin = if index == 0 {
            String::new()
        } else {
            node.relative().to_string_lossy().replace('\\', "/")
        };
        collect_spec(node.spec(), &origin, &mut collector);
    }
    collect_extras(options, &mut collector);
    collector.finish()
}

/// The destinations of the envelopes of a worker pod (ADR-0142 D4, the union for a pool): the
/// model providers of `models`, `network.allowed_hosts`, the URL entries of `agent_tools`
/// (`harness:<name>` entries are the caller's to resolve and pass as URLs), the sources of the
/// envelope's `tool_packages` and `package_catalogs` (the worker fetches them at start, so they
/// are run-phase destinations) and, with `options`, OpenBao and the trace collector. `name`
/// prefixes the pointers (`<name>:/models/0`); the result is sorted and merged like
/// [`derive_tree`].
pub fn derive_envelopes(
    envelopes: &[(&str, &WorkerEnvelope)],
    options: &Options,
) -> Vec<Destination> {
    let mut collector = Collector::default();
    for (name, envelope) in envelopes {
        let at = |pointer: String| format!("{name}:{pointer}");
        for (index, pattern) in envelope.models.iter().enumerate() {
            let Some((provider, _)) = split_model_pattern(pattern) else {
                continue;
            };
            let Some(row) = providers::address_of(provider) else {
                continue;
            };
            let url = if provider == "bedrock" {
                providers::bedrock_url(BEDROCK_DEFAULT_REGION)
            } else {
                row.default_url.to_owned()
            };
            collector.url(
                Phase::Run,
                &url,
                &format!("model ({provider})"),
                &at(format!("/models/{index}")),
                row.from_env,
            );
        }
        for (index, host) in envelope.network.allowed_hosts.iter().enumerate() {
            let pointer = at(format!("/network/allowed_hosts/{index}"));
            if target::is_cluster_host(host) {
                collector.host_any_port(Phase::Run, "https", host, "envelope network", &pointer);
            } else {
                collector.host(Phase::Run, "https", host, 443, "envelope network", &pointer);
            }
        }
        for (index, entry) in envelope.agent_tools.iter().enumerate() {
            if ahornblatt_spec::parse_harness_reference(entry).is_none() {
                address(
                    &mut collector,
                    entry,
                    "agent (A2A)",
                    &at(format!("/agent_tools/{index}")),
                );
            }
        }
        for (index, package) in envelope.tool_packages.iter().enumerate() {
            let pointer = at(format!("/tool_packages/{index}"));
            if let Some(reference) = &package.oci
                && let Ok(oci) = ahornblatt_spec::OciReference::parse(reference)
            {
                collector.url(
                    Phase::Run,
                    &format!("https://{}", oci.registry),
                    "tool package registry",
                    &pointer,
                    None,
                );
            }
            if let Some(url) = &package.git {
                collector.url(Phase::Run, url, "tool package git source", &pointer, None);
            }
        }
        for (index, catalog) in envelope.package_catalogs.iter().enumerate() {
            collector.url(
                Phase::Run,
                &catalog.git,
                "package catalog",
                &at(format!("/package_catalogs/{index}/git")),
                None,
            );
            // The modules of a per-task package (ADR-0142 stage 4): the catalog's own module URL,
            // else the release downloads of the catalog host. Releases on github.com answer with
            // a redirect to its asset hosts; a worker follows at most three redirects, so those
            // hosts are listed too.
            match &catalog.module_url {
                Some(template) => collector.url(
                    Phase::Run,
                    &template.replace("{tag}", "tag").replace("{file}", "file"),
                    "package module host",
                    &at(format!("/package_catalogs/{index}/module_url")),
                    None,
                ),
                None if catalog.git.starts_with("https://github.com/") => {
                    for host in [
                        "release-assets.githubusercontent.com",
                        "objects.githubusercontent.com",
                    ] {
                        collector.url(
                            Phase::Run,
                            &format!("https://{host}"),
                            "package module host (GitHub release assets)",
                            &at(format!("/package_catalogs/{index}/git")),
                            None,
                        );
                    }
                }
                None => {}
            }
        }
    }
    collect_extras(options, &mut collector);
    collector.finish()
}

/// The address of an MCP server or A2A agent: a URL, or one with a `${VAR}` placeholder, which
/// only the variable knows (ADR-0147 Q28).
fn address(collector: &mut Collector, url: &str, purpose: &str, pointer: &str) {
    match ahornblatt_spec::placeholder_names(url).first() {
        Some(variable) => collector.by_variable(None, variable, purpose, pointer),
        None => collector.url(Phase::Run, url, purpose, pointer, None),
    }
}

/// The destinations of one spec (not its sub-agents), `origin` the spec's file in the tree
/// (empty for the root).
pub fn derive_spec(spec: &AgentSpec, origin: &str, options: &Options) -> Vec<Destination> {
    let mut collector = Collector::default();
    collect_spec(spec, origin, &mut collector);
    collect_extras(options, &mut collector);
    collector.finish()
}

fn collect_extras(options: &Options, collector: &mut Collector) {
    if let Some(address) = options
        .credentials_toml
        .and_then(|text| text.parse::<toml::Table>().ok())
        .and_then(|table| {
            table
                .get("credentials")?
                .get("openbao")?
                .get("address")?
                .as_str()
                .map(str::to_owned)
        })
    {
        collector.url(
            Phase::Run,
            &address,
            "OpenBao (credentials)",
            "ahornblatt.toml:/credentials/openbao/address",
            None,
        );
    }
    if options.otel {
        collector.by_variable(
            None,
            OTLP_ENDPOINT,
            "OpenTelemetry (OTLP)",
            "environment:OTEL_EXPORTER_OTLP_ENDPOINT",
        );
    }
}

/// The hosts of a network grant (ADR-0135): https on 443 for every allowed host (a cluster host
/// has no fixed port), and plain http for the `insecure_http` entries – with their port, else 80
/// (a cluster host any port).
fn network_hosts(
    grant: &ahornblatt_spec::NetworkGrantSpec,
    base: &str,
    purpose: &str,
    collector: &mut Collector,
) {
    for (index, host) in grant.allowed_hosts.iter().enumerate() {
        let pointer = format!("{base}/allowed_hosts/{index}");
        if target::is_cluster_host(host) {
            collector.host_any_port(Phase::Run, "https", host, purpose, &pointer);
        } else {
            collector.host(Phase::Run, "https", host, 443, purpose, &pointer);
        }
    }
    for (index, entry) in grant.insecure_http.iter().enumerate() {
        let pointer = format!("{base}/insecure_http/{index}");
        let (host, port) = match entry.rsplit_once(':') {
            Some((host, port)) if port.parse::<u16>().is_ok() => (host, port.parse::<u16>().ok()),
            _ => (entry.as_str(), None),
        };
        match port {
            Some(port) => collector.host(Phase::Run, "http", host, port, purpose, &pointer),
            None if target::is_cluster_host(host) => {
                collector.host_any_port(Phase::Run, "http", host, purpose, &pointer);
            }
            None => collector.host(Phase::Run, "http", host, 80, purpose, &pointer),
        }
    }
}

fn collect_spec(spec: &AgentSpec, origin: &str, collector: &mut Collector) {
    let at = |pointer: &str| {
        if origin.is_empty() {
            pointer.to_owned()
        } else {
            format!("{origin}:{pointer}")
        }
    };
    models(spec, &at, collector);
    for (name, server) in &spec.mcp_servers {
        if let Some(url) = &server.url {
            let pointer = at(&format!("/mcp_servers/{}/url", escape_pointer_token(name)));
            address(collector, url, &format!("MCP server {name}"), &pointer);
        }
    }
    for (name, agent) in &spec.agent_tools {
        if let Some(url) = &agent.url {
            let pointer = at(&format!("/agent_tools/{}/url", escape_pointer_token(name)));
            address(collector, url, &format!("agent {name} (A2A)"), &pointer);
        }
    }
    if let Some(builtin) = &spec.builtin_tools {
        if let Some(git) = &builtin.git {
            collector.url(
                Phase::Run,
                &git.repo_url,
                "git tools",
                &at("/builtin_tools/git/repo_url"),
                None,
            );
        }
    }
    for (index, tool) in spec.tools.iter().enumerate() {
        if let Some(grant) = &tool.network {
            network_hosts(
                grant,
                &at(&format!("/tools/{index}/network")),
                &format!("tool {} (network)", tool.name),
                collector,
            );
        }
    }
    for (index, package) in spec.tool_packages.iter().enumerate() {
        for (tool, grant) in &package.network {
            network_hosts(
                grant,
                &at(&format!(
                    "/tool_packages/{index}/network/{}",
                    ahornblatt_spec::escape_pointer_token(tool)
                )),
                &format!("package tool {tool} (network)"),
                collector,
            );
        }
    }
    if let Some(grant) = spec
        .self_tools
        .as_ref()
        .and_then(|tools| tools.network.as_ref())
    {
        network_hosts(
            grant,
            &at("/self_tools/network"),
            "self-made tools (network)",
            collector,
        );
    }
    system_one(spec, &at, collector);
    if let Some(knowledge) = &spec.knowledge {
        for (index, url) in knowledge.urls.iter().enumerate() {
            collector.url(
                Phase::Run,
                url,
                "knowledge urls",
                &at(&format!("/knowledge/urls/{index}")),
                None,
            );
        }
        if let Some(variable) = knowledge.store.as_ref().and_then(|s| s.url_env.as_deref()) {
            collector.by_variable(
                Some("postgres"),
                variable,
                "pgvector (knowledge)",
                &at("/knowledge/store/url_env"),
            );
        }
    }
    if let Some(store) = spec
        .long_term_memory
        .as_ref()
        .and_then(|memory| memory.vector_store.as_ref())
    {
        collector.by_variable(
            Some("postgres"),
            &store.url_env,
            "pgvector (long-term memory)",
            &at("/long_term_memory/vector_store/url_env"),
        );
    }
    sources(spec, &at, collector);
}

fn models(spec: &AgentSpec, at: &dyn Fn(&str) -> String, collector: &mut Collector) {
    for (pointer, provider) in spec.provider_uses() {
        let Some(row) = providers::address_of(provider) else {
            continue;
        };
        let purpose = if pointer.contains("embedding_model") {
            format!("embeddings ({provider})")
        } else {
            format!("model ({provider})")
        };
        let pointer = at(&pointer);
        let default_url = if provider == "bedrock" {
            providers::bedrock_url(BEDROCK_DEFAULT_REGION)
        } else {
            row.default_url.to_owned()
        };
        collector.url(Phase::Run, &default_url, &purpose, &pointer, row.from_env);
    }
}

fn system_one(spec: &AgentSpec, at: &dyn Fn(&str) -> String, collector: &mut Collector) {
    let graphs = std::iter::once(("/graph".to_owned(), &spec.graph)).chain(
        spec.subgraphs.iter().map(|(name, subgraph)| {
            (
                format!("/subgraphs/{}/graph", escape_pointer_token(name)),
                &subgraph.graph,
            )
        }),
    );
    for (base, graph) in graphs {
        for (index, node) in graph.nodes.iter().enumerate() {
            let decider = node
                .params
                .as_ref()
                .and_then(|params| params.get("decider"))
                .and_then(serde_json::Value::as_str);
            if node.kind == "decide" && decider == Some("system_one") {
                collector.by_variable(
                    None,
                    RKEV_BASE_URL,
                    "System One (RKEV)",
                    &at(&format!("{base}/nodes/{index}/params/decider")),
                );
            }
        }
    }
}

/// Tool packages and skills from outside: needed while the image is built.
fn sources(spec: &AgentSpec, at: &dyn Fn(&str) -> String, collector: &mut Collector) {
    for (index, package) in spec.tool_packages.iter().enumerate() {
        if let Some(reference) = &package.oci
            && let Ok(oci) = ahornblatt_spec::OciReference::parse(reference)
        {
            collector.url(
                Phase::Build,
                &format!("https://{}", oci.registry),
                "tool package registry",
                &at(&format!("/tool_packages/{index}/oci")),
                None,
            );
        }
        if let Some(url) = &package.git {
            collector.url(
                Phase::Build,
                url,
                "tool package git source",
                &at(&format!("/tool_packages/{index}/git")),
                None,
            );
        }
    }
    for (index, skill) in spec.skills.iter().enumerate() {
        if let Some(url) = &skill.git {
            collector.url(
                Phase::Build,
                url,
                "skills git source",
                &at(&format!("/skills/{index}/git")),
                None,
            );
        }
    }
}
