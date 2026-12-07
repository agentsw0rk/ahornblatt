//! The harness file `<name>.harness.json`: how an agent tree is packaged as a generated,
//! deployable project (ADR-0128).

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::SpecError;

/// Version of the harness format that this crate reads.
pub const SUPPORTED_HARNESS_VERSION: u64 = 1;

/// A harness: the boundary of one generated project around a root spec and its local sub-agents.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Harness {
    /// Version of the harness format.
    pub version: u64,
    /// DNS label naming the project, image, namespace and service.
    pub name: String,
    /// The root spec, relative to the harness file.
    pub spec: String,
    /// What the agent is for, in one short sentence; shown on the agent's cards in the studio.
    #[serde(default)]
    pub description: Option<String>,
    /// The image that runs the agent (`ahornblatt-k8-ops agent deploy --harness`).
    #[serde(default)]
    pub image: Option<String>,
    /// The port of the service in the container and of the Kubernetes Service.
    #[serde(default)]
    pub port: Option<u16>,
    /// Values for the pod's environment that are not secret (`NAME` → value).
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// How many pods run the agent (at least 1; `None` is one).
    #[serde(default)]
    pub replicas: Option<u32>,
    /// CPU and memory of the pod (`agent deploy --cpu`, `--memory`).
    #[serde(default)]
    pub resources: Option<Resources>,
    /// Size of the PersistentVolumeClaim for the data (`agent deploy --data-size`), e.g. `1Gi`.
    #[serde(default)]
    pub data_size: Option<String>,
    /// An Ingress for the HTTP port (`agent deploy --host`, `--tls-issuer`, `--ingress-class`).
    #[serde(default)]
    pub ingress: Option<Ingress>,
    /// Restrict the agent's egress with the NetworkPolicy `ahornblatt-egress`, derived from the spec
    /// tree (`agent deploy --egress`, ADR-0128 H12 follow-up). Off by default.
    #[serde(default)]
    pub egress: bool,
    /// With `egress`: leave the external host names out of the policy, so they are blocked
    /// (`agent deploy --egress-strict`, ADR-0128 H16). A default that the flag does not undo.
    #[serde(default)]
    pub egress_strict: bool,
    /// Traces and events of the deployed agent (`agent deploy --otel`, `--otel-endpoint`,
    /// `--otel-content`, `--events`; ADR-0128 H15). Everything is off without it.
    #[serde(default)]
    pub observability: Option<Observability>,
    /// The agent's name in the cluster (ADR-0128 H12): its label, service account, identity and
    /// OpenBao role. Without it `[harness] name_prefix` + `name` (see [`Harness::cluster_identity`]).
    #[serde(default)]
    pub cluster_name: Option<String>,
    /// The agent's namespace (`agent add --namespace`); the cluster name without it.
    #[serde(default)]
    pub namespace: Option<String>,
}

/// `observability` of a harness (ADR-0128 H15): the same settings as `agent deploy`'s flags.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Observability {
    /// Send the agent's traces (OpenTelemetry, OTLP/HTTP) to `otel_endpoint`.
    #[serde(default)]
    pub otel: bool,
    /// The OTLP/HTTP base URL of the collector; [`DEFAULT_OTEL_ENDPOINT`] without it.
    #[serde(default)]
    pub otel_endpoint: Option<String>,
    /// Also record the contents of prompts and answers in the spans (only with `otel`).
    #[serde(default)]
    pub otel_content: bool,
    /// Write every event of the agent's runs as a JSON line to the pod log.
    #[serde(default)]
    pub events: bool,
}

/// The collector of `otel` without an `otel_endpoint`: the OTLP/HTTP port of a Grafana LGTM
/// stack in the namespace `lgtm`.
pub const DEFAULT_OTEL_ENDPOINT: &str = "http://lgtm.lgtm.svc:4318";

/// What an agent is called in the cluster and where it lives (ADR-0128 H12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClusterIdentity {
    /// The agent's name in the cluster.
    pub name: String,
    /// The agent's namespace.
    pub namespace: String,
}

/// `ingress` of a harness.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ingress {
    /// The host name the Ingress answers for.
    pub host: String,
    /// A cert-manager ClusterIssuer: adds its annotation and a TLS block with the Secret
    /// `<name>-tls`.
    #[serde(default)]
    pub tls_issuer: Option<String>,
    /// The ingress class (`spec.ingressClassName`); the cluster's default without it.
    #[serde(default)]
    pub class: Option<String>,
}

/// A host name for an Ingress: not empty, no scheme, path, port or blank.
pub fn is_host_name(host: &str) -> bool {
    !host.is_empty() && !host.contains(['/', ':', ' '])
}

/// `resources` of a harness: request and limit of the container, both optional.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Resources {
    /// CPU quantity, e.g. `500m`.
    #[serde(default)]
    pub cpu: Option<String>,
    /// Memory quantity, e.g. `512Mi`.
    #[serde(default)]
    pub memory: Option<String>,
}

/// `1Gi`, `500m`, `0.5`: what Kubernetes calls a quantity (a simple check; the API server has
/// the last word).
pub fn is_quantity(value: &str) -> bool {
    let digits = value.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let suffix = &value[digits.len()..];
    let number = !digits.is_empty()
        && digits.chars().all(|c| c.is_ascii_digit() || c == '.')
        && digits.matches('.').count() <= 1
        && !digits.starts_with('.')
        && !digits.ends_with('.');
    let unit = matches!(
        suffix,
        "" | "m" | "k" | "M" | "G" | "T" | "P" | "E" | "Ki" | "Mi" | "Gi" | "Ti" | "Pi" | "Ei"
    );
    number && unit
}

fn quantity_error(pointer: &str, value: &str) -> SpecError {
    SpecError::Format {
        pointer: pointer.into(),
        message: format!("'{value}' is not a quantity (examples: 500m, 512Mi, 1Gi)"),
    }
}

/// Checks `[harness] name_prefix` of `ahornblatt.toml`: the start of a DNS label (`a-z`, `0-9`, `-`,
/// starting with a letter, leaving room for a name). The combined name is checked with the harness.
pub fn check_name_prefix(prefix: &str) -> Result<(), String> {
    let valid = !prefix.is_empty()
        && prefix.len() < 63
        && prefix.starts_with(|c: char| c.is_ascii_lowercase())
        && prefix
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if valid {
        Ok(())
    } else {
        Err(format!(
            "'{prefix}' must be the start of a DNS label (a-z, 0-9 and '-', starting with a letter, \
             at most 62 characters)"
        ))
    }
}

/// Checks one range of `[harness] egress_cluster_cidr` of `ahornblatt.toml` (ADR-0128 H16): an IPv4
/// or IPv6 address with a prefix length, as `agent deploy --cluster-cidr` takes it.
pub fn check_cluster_cidr(text: &str) -> Result<(), String> {
    let invalid = || {
        format!(
            "'{text}' must be a CIDR range such as 10.42.0.0/16 (an address and a prefix length)"
        )
    };
    let (address, prefix) = text.split_once('/').ok_or_else(invalid)?;
    let address: std::net::IpAddr = address.parse().map_err(|_| invalid())?;
    let prefix: u8 = prefix.parse().map_err(|_| invalid())?;
    let longest = if address.is_ipv4() { 32 } else { 128 };
    if prefix > longest {
        return Err(invalid());
    }
    Ok(())
}

/// Checks `[harness] egress_dns_selector`: the label of the cluster's DNS pods as `key=value`.
pub fn check_dns_selector(text: &str) -> Result<(), String> {
    let label_part = |part: &str, slash: bool| {
        !part.is_empty()
            && part.len() <= 253
            && part.chars().all(|c| {
                c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') || (slash && c == '/')
            })
    };
    match text.split_once('=') {
        Some((key, value)) if label_part(key, true) && label_part(value, false) => Ok(()),
        _ => Err(format!(
            "'{text}' must be a label as key=value (for example k8s-app=kube-dns)"
        )),
    }
}

/// Checks `[harness] egress_dns_namespace`: a DNS label.
pub fn check_dns_namespace(text: &str) -> Result<(), String> {
    let valid = !text.is_empty()
        && text.len() <= 63
        && text.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
        && text
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if valid {
        Ok(())
    } else {
        Err(format!(
            "'{text}' must be a namespace name (a DNS label such as kube-system)"
        ))
    }
}

/// Checks the address of the Ollama server for pods (`[harness] ollama_host` of `ahornblatt.toml`,
/// ADR-0128 H14): an `http` or `https` URL with a host, no path except `/`, and not the pod itself.
pub fn check_ollama_host(text: &str) -> Result<(), String> {
    let invalid = || {
        format!(
            "'{text}' must be an http or https URL (for example http://ollama.ollama.svc:11434)"
        )
    };
    let rest = text
        .strip_prefix("http://")
        .or_else(|| text.strip_prefix("https://"))
        .ok_or_else(invalid)?;
    let (authority, path) = match rest.find('/') {
        Some(at) => rest.split_at(at),
        None => (rest, ""),
    };
    if authority.is_empty() || authority.chars().any(char::is_whitespace) {
        return Err(invalid());
    }
    if path.len() > 1 {
        return Err(format!(
            "'{text}' must not have a path (only the host and port)"
        ));
    }
    let host = match authority.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or_default(),
        None => authority.split(':').next().unwrap_or_default(),
    };
    if host.is_empty() {
        return Err(invalid());
    }
    if host.eq_ignore_ascii_case("localhost") || host == "::1" || host.starts_with("127.") {
        return Err(format!(
            "'{text}' is a loopback address: localhost inside a pod is the pod itself, give the address of the Ollama server as the cluster reaches it"
        ));
    }
    Ok(())
}

impl Harness {
    /// The agent's name and namespace in the cluster (ADR-0128 H12): `cluster_name`, else
    /// `name_prefix` followed by `name` (the prefix is not applied to an explicit `cluster_name`);
    /// the namespace is `namespace`, else the cluster name. The one place that decides; the
    /// default image and the project folder keep `name`.
    pub fn cluster_identity(&self, name_prefix: Option<&str>) -> Result<ClusterIdentity, String> {
        let name = match (&self.cluster_name, name_prefix) {
            (Some(name), _) => name.clone(),
            (None, Some(prefix)) => {
                check_name_prefix(prefix)?;
                let name = format!("{prefix}{}", self.name);
                if !is_dns_label(&name) {
                    return Err(format!(
                        "name_prefix '{prefix}' and name '{}' give '{name}', which is no DNS label \
                         (at most 63 characters, not ending with '-'): shorten one of them or set \
                         `cluster_name`",
                        self.name
                    ));
                }
                name
            }
            (None, None) => self.name.clone(),
        };
        let namespace = self.namespace.clone().unwrap_or_else(|| name.clone());
        Ok(ClusterIdentity { name, namespace })
    }

    /// The image of this harness when its file names none (ADR-0128 H7): `<registry>/<name>:<version>`,
    /// `version` being ahornblatt's.
    pub fn default_image(&self, registry: &str, version: &str) -> String {
        format!("{}/{}:{version}", registry.trim_end_matches('/'), self.name)
    }

    /// Parses the harness file `name` (its path, for the messages); errors read
    /// `<name>:<pointer>: …`, or `<name>: invalid harness JSON: …`.
    pub fn parse_named(name: &str, json: &str) -> Result<Self, String> {
        Self::parse(json).map_err(|error| match error {
            SpecError::Json(error) => format!("{name}: invalid harness JSON: {error}"),
            // The others start with their JSON pointer.
            error => format!("{name}:{error}"),
        })
    }

    /// Parses a harness file; format errors carry a JSON pointer like those of a spec (ADR-0080).
    pub fn parse(json: &str) -> Result<Self, SpecError> {
        let document: serde_json::Value = serde_json::from_str(json)?;
        let harness: Self =
            serde_path_to_error::deserialize(document).map_err(crate::format_error)?;
        if harness.version != SUPPORTED_HARNESS_VERSION {
            return Err(SpecError::Format {
                pointer: "/version".into(),
                message: format!(
                    "harness version {} is not supported (supported: {SUPPORTED_HARNESS_VERSION})",
                    harness.version
                ),
            });
        }
        if !is_dns_label(&harness.name) {
            return Err(SpecError::Format {
                pointer: "/name".into(),
                message: "must be a DNS label (a-z, 0-9 and '-', starting with a letter, not \
                          ending with '-', at most 63 characters): it names the project, image, \
                          namespace and service"
                    .into(),
            });
        }
        for (pointer, value) in [
            ("/cluster_name", &harness.cluster_name),
            ("/namespace", &harness.namespace),
        ] {
            if let Some(value) = value.as_deref().filter(|v| !is_dns_label(v)) {
                return Err(SpecError::Format {
                    pointer: pointer.into(),
                    message: format!(
                        "'{value}' must be a DNS label (a-z, 0-9 and '-', starting with a letter, \
                         not ending with '-', at most 63 characters)"
                    ),
                });
            }
        }
        if harness.replicas == Some(0) {
            return Err(SpecError::Format {
                pointer: "/replicas".into(),
                message: "must be at least 1 (omit it for one replica)".into(),
            });
        }
        let resources = harness.resources.iter();
        let quantities = resources
            .clone()
            .filter_map(|r| r.cpu.as_deref().map(|v| ("/resources/cpu", v)))
            .chain(resources.filter_map(|r| r.memory.as_deref().map(|v| ("/resources/memory", v))))
            .chain(harness.data_size.as_deref().map(|v| ("/data_size", v)));
        for (pointer, value) in quantities {
            if !is_quantity(value) {
                return Err(quantity_error(pointer, value));
            }
        }
        if harness.replicas.is_some_and(|n| n > 1) && harness.data_size.is_some() {
            return Err(SpecError::Format {
                pointer: "/replicas".into(),
                message: "more than one replica cannot share the volume of `data_size` \
                          (ReadWriteOnce): set `replicas` to 1 or leave `data_size` out"
                    .into(),
            });
        }
        if let Some(ingress) = &harness.ingress {
            if !is_host_name(&ingress.host) {
                return Err(SpecError::Format {
                    pointer: "/ingress/host".into(),
                    message: format!("takes a host name, not '{}'", ingress.host),
                });
            }
            for (pointer, value) in [
                ("/ingress/tls_issuer", &ingress.tls_issuer),
                ("/ingress/class", &ingress.class),
            ] {
                if let Some(value) = value
                    .as_deref()
                    .filter(|v| v.is_empty() || v.contains(char::is_whitespace))
                {
                    return Err(SpecError::Format {
                        pointer: pointer.into(),
                        message: format!(
                            "'{value}' is not a name: it must not be empty or contain blanks"
                        ),
                    });
                }
            }
        }
        if let Some(observability) = &harness.observability {
            check_observability(observability)?;
        }
        if harness.egress_strict && !harness.egress {
            return Err(SpecError::Format {
                pointer: "/egress_strict".into(),
                message:
                    "leaves external names out of the egress policy, so it needs `egress`: true"
                        .into(),
            });
        }
        if let Some(image) = &harness.image {
            if let Some((scheme, rest)) = split_scheme(image) {
                return Err(SpecError::Format {
                    pointer: "/image".into(),
                    message: format!(
                        "an image reference has no scheme: write {rest} without {scheme}://"
                    ),
                });
            }
        }
        Ok(harness)
    }
}

/// An OTLP/HTTP base URL: `http://` or `https://`, a host, no blanks (the SDK adds `/v1/traces`).
pub fn check_otel_endpoint(endpoint: &str) -> bool {
    let host = endpoint
        .strip_prefix("http://")
        .or_else(|| endpoint.strip_prefix("https://"))
        .unwrap_or("");
    !(host.is_empty() || host.starts_with(['/', ':']) || endpoint.contains(char::is_whitespace))
}

fn check_observability(observability: &Observability) -> Result<(), SpecError> {
    let refuse = |pointer: &str, message: String| SpecError::Format {
        pointer: pointer.into(),
        message,
    };
    if let Some(endpoint) = observability.otel_endpoint.as_deref() {
        if !observability.otel {
            return Err(refuse(
                "/observability/otel_endpoint",
                "names the collector of traces, so it needs `otel`: true".into(),
            ));
        }
        if !check_otel_endpoint(endpoint) {
            return Err(refuse(
                "/observability/otel_endpoint",
                format!("'{endpoint}' is not a URL (example: {DEFAULT_OTEL_ENDPOINT})"),
            ));
        }
    }
    if observability.otel_content && !observability.otel {
        return Err(refuse(
            "/observability/otel_content",
            "records contents in traces, so it needs `otel`: true".into(),
        ));
    }
    Ok(())
}

/// Splits a leading `<letters>://` off `image`: an image reference has no URL scheme.
fn split_scheme(image: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = image.split_once("://")?;
    (!scheme.is_empty() && scheme.chars().all(|c| c.is_ascii_alphabetic()))
        .then_some((scheme, rest))
}

/// Prefix of an `agent_tools` `url` that names another harness of the workspace (ADR-0128 H13).
pub const HARNESS_REFERENCE_PREFIX: &str = "harness:";

/// The port of an agent's mTLS listener in the cluster; the one the deployment renders
/// (`AHORNBLATT_SPIFFE_PORT`, the Service port `mtls`).
pub const DEFAULT_MTLS_PORT: u16 = 8443;

/// What an `agent_tools` entry points at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentToolTarget<'a> {
    /// A local sub-agent: the spec file, relative to the spec.
    Local(&'a str),
    /// A remote A2A agent: its address.
    Remote(&'a str),
    /// Another harness of the workspace: its name (not yet checked, see
    /// [`parse_harness_reference`]).
    Harness(&'a str),
}

impl crate::AgentToolSpec {
    /// The target of the entry; `None` when it has neither or both of `spec` and `url` (the
    /// validation reports that).
    pub fn target(&self) -> Option<AgentToolTarget<'_>> {
        match (self.spec.as_deref(), self.url.as_deref()) {
            (Some(spec), None) => Some(AgentToolTarget::Local(spec)),
            (None, Some(url)) => Some(match url.strip_prefix(HARNESS_REFERENCE_PREFIX) {
                Some(name) => AgentToolTarget::Harness(name),
                None => AgentToolTarget::Remote(url),
            }),
            _ => None,
        }
    }
}

/// `None` if `url` is no harness reference (`harness:<name>`); else the harness name, or why it
/// is not one.
pub fn parse_harness_reference(url: &str) -> Option<Result<&str, String>> {
    let name = url.strip_prefix(HARNESS_REFERENCE_PREFIX)?;
    Some(if is_dns_label(name) {
        Ok(name)
    } else {
        Err(format!(
            "'{name}' is not a harness name (a-z, 0-9, '-', starting with a letter, at most 63 characters)"
        ))
    })
}

/// An RFC 1123 label that also starts with a letter, as Kubernetes namespaces and services need.
fn is_dns_label(name: &str) -> bool {
    name.len() <= 63
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && !name.ends_with('-')
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_harness_url_is_a_distinct_agent_tool_target() {
        let tool = |json: &str| serde_json::from_str::<crate::AgentToolSpec>(json).unwrap();

        assert_eq!(
            tool(r#"{ "url": "harness:billing" }"#).target(),
            Some(AgentToolTarget::Harness("billing"))
        );
        assert_eq!(
            tool(r#"{ "url": "https://a.example/agent" }"#).target(),
            Some(AgentToolTarget::Remote("https://a.example/agent"))
        );
        assert_eq!(
            tool(r#"{ "spec": "a.json" }"#).target(),
            Some(AgentToolTarget::Local("a.json"))
        );
        assert_eq!(tool("{}").target(), None);
    }

    #[test]
    fn a_harness_reference_needs_a_dns_label() {
        assert_eq!(parse_harness_reference("https://x"), None);
        assert_eq!(parse_harness_reference("harness:bot-2"), Some(Ok("bot-2")));
        for bad in ["harness:", "harness:Bot", "harness:a b", "harness:2bot"] {
            let reason = parse_harness_reference(bad).unwrap().unwrap_err();
            assert!(reason.contains("harness name"), "{bad}: {reason}");
        }
    }

    #[test]
    fn a_minimal_harness_names_the_project_and_its_root_spec() {
        let harness = Harness::parse(
            r#"{ "version": 1, "name": "support-bot", "spec": "../agents/support.json" }"#,
        )
        .unwrap();

        assert_eq!(harness.name, "support-bot");
        assert_eq!(harness.spec, "../agents/support.json");
    }

    #[test]
    fn the_default_image_is_the_name_in_the_registry_tagged_with_the_version() {
        let harness =
            Harness::parse(r#"{ "version": 1, "name": "bot", "spec": "bot.json" }"#).unwrap();

        assert_eq!(
            harness.default_image("ghcr.io/agentsw0rk", "0.1.0"),
            "ghcr.io/agentsw0rk/bot:0.1.0"
        );
        assert_eq!(
            harness.default_image("registry.example.com/team/", "0.1.0"),
            "registry.example.com/team/bot:0.1.0"
        );
    }

    #[test]
    fn errors_of_a_named_file_start_with_its_name() {
        let no_json = Harness::parse_named("a.harness.json", "{").unwrap_err();
        let bad_name = Harness::parse_named(
            "a.harness.json",
            r#"{ "version": 1, "name": "A", "spec": "a.json" }"#,
        )
        .unwrap_err();

        assert!(
            no_json.starts_with("a.harness.json: invalid harness JSON: "),
            "{no_json}"
        );
        assert!(
            bad_name.starts_with("a.harness.json:/name: must be a DNS label"),
            "{bad_name}"
        );
    }

    #[test]
    fn an_unknown_format_version_is_refused_at_the_version() {
        let error =
            Harness::parse(r#"{ "version": 2, "name": "support-bot", "spec": "support.json" }"#)
                .unwrap_err();

        assert_eq!(
            error.to_string(),
            "/version: harness version 2 is not supported (supported: 1)"
        );
    }

    #[test]
    fn a_name_that_is_no_dns_label_is_refused_at_the_name() {
        let error =
            Harness::parse(r#"{ "version": 1, "name": "Support_Bot", "spec": "support.json" }"#)
                .unwrap_err();

        assert_eq!(
            error.to_string(),
            "/name: must be a DNS label (a-z, 0-9 and '-', starting with a letter, not ending \
             with '-', at most 63 characters): it names the project, image, namespace and service"
        );
    }

    #[test]
    fn an_image_with_a_url_scheme_is_refused_at_the_image() {
        let error = Harness::parse(
            r#"{ "version": 1, "name": "bot", "spec": "bot.json",
                 "image": "https://registry.example.com/agent:0.1.0" }"#,
        )
        .unwrap_err();

        assert_eq!(
            error.to_string(),
            "/image: an image reference has no scheme: write registry.example.com/agent:0.1.0 \
             without https://"
        );
    }

    #[test]
    fn replicas_default_to_none_and_are_read_when_given() {
        let without =
            Harness::parse(r#"{ "version": 1, "name": "bot", "spec": "bot.json" }"#).unwrap();
        let with =
            Harness::parse(r#"{ "version": 1, "name": "bot", "spec": "bot.json", "replicas": 3 }"#)
                .unwrap();

        assert_eq!(without.replicas, None);
        assert_eq!(with.replicas, Some(3));
    }

    #[test]
    fn observability_is_read_and_everything_is_off_without_it() {
        let without =
            Harness::parse(r#"{ "version": 1, "name": "bot", "spec": "bot.json" }"#).unwrap();
        let with = Harness::parse(
            r#"{ "version": 1, "name": "bot", "spec": "bot.json",
                 "observability": { "otel": true, "otel_endpoint": "http://otel.example:4318",
                                    "otel_content": true, "events": true } }"#,
        )
        .unwrap();

        assert_eq!(without.observability, None);
        assert_eq!(
            with.observability,
            Some(Observability {
                otel: true,
                otel_endpoint: Some("http://otel.example:4318".into()),
                otel_content: true,
                events: true,
            })
        );
    }

    #[test]
    fn observability_settings_that_make_no_sense_are_refused_at_their_field() {
        let refused = |observability: &str| {
            Harness::parse(&format!(
                r#"{{ "version": 1, "name": "bot", "spec": "bot.json", "observability": {observability} }}"#
            ))
            .unwrap_err()
            .to_string()
        };

        assert!(
            refused(r#"{ "otel": true, "otel_endpoint": "lgtm:4318" }"#)
                .starts_with("/observability/otel_endpoint: "),
        );
        assert!(
            refused(r#"{ "otel": true, "otel_endpoint": "http://a b" }"#)
                .starts_with("/observability/otel_endpoint: "),
        );
        assert_eq!(
            refused(r#"{ "otel_content": true }"#),
            "/observability/otel_content: records contents in traces, so it needs `otel`: true"
        );
        assert_eq!(
            refused(r#"{ "otel_endpoint": "http://lgtm:4318" }"#),
            "/observability/otel_endpoint: names the collector of traces, so it needs `otel`: true"
        );
    }

    #[test]
    fn egress_is_a_switch_that_is_off_by_default() {
        let off = Harness::parse(r#"{ "version": 1, "name": "bot", "spec": "bot.json" }"#).unwrap();
        let on = Harness::parse(
            r#"{ "version": 1, "name": "bot", "spec": "bot.json", "egress": true }"#,
        )
        .unwrap();

        assert!(!off.egress);
        assert!(on.egress);
        assert!(
            Harness::parse(
                r#"{ "version": 1, "name": "bot", "spec": "bot.json", "egress": "yes" }"#
            )
            .is_err()
        );
    }

    #[test]
    fn strict_egress_is_off_by_default_and_needs_egress() {
        let parse = |extra: &str| {
            Harness::parse(&format!(
                r#"{{ "version": 1, "name": "bot", "spec": "bot.json"{extra} }}"#
            ))
        };

        assert!(!parse("").unwrap().egress_strict);
        assert!(
            parse(r#", "egress": true, "egress_strict": true"#)
                .unwrap()
                .egress_strict
        );
        assert_eq!(
            parse(r#", "egress_strict": true"#).unwrap_err().to_string(),
            "/egress_strict: leaves external names out of the egress policy, so it needs `egress`: true"
        );
    }

    #[test]
    fn egress_cluster_settings_of_the_workspace_are_checked() {
        for good in [
            "10.42.0.0/16",
            "192.168.0.0/24",
            "10.0.0.1/32",
            "fd00::/8",
            "::/0",
        ] {
            assert_eq!(check_cluster_cidr(good), Ok(()), "{good}");
        }
        for bad in [
            "10.42.0.0",
            "10.42.0.0/33",
            "10.42.0.0/x",
            "cluster/16",
            "",
            "fd00::/129",
            "10.0.0.0/8 ",
        ] {
            let error = check_cluster_cidr(bad).unwrap_err();
            assert!(error.contains("CIDR"), "{bad}: {error}");
        }
        assert_eq!(check_dns_selector("k8s-app=kube-dns"), Ok(()));
        assert_eq!(check_dns_selector("app.kubernetes.io/name=coredns"), Ok(()));
        for bad in ["k8s-app", "=x", "a=b=c", "a b=c", "k=v v", "a=", ""] {
            let error = check_dns_selector(bad).unwrap_err();
            assert!(error.contains("key=value"), "{bad}: {error}");
        }
        assert_eq!(check_dns_namespace("kube-system"), Ok(()));
        assert!(check_dns_namespace("Kube System").is_err());
        assert!(check_dns_namespace("").is_err());
    }

    #[test]
    fn zero_replicas_are_refused_at_the_replicas() {
        let error =
            Harness::parse(r#"{ "version": 1, "name": "bot", "spec": "bot.json", "replicas": 0 }"#)
                .unwrap_err();

        assert_eq!(
            error.to_string(),
            "/replicas: must be at least 1 (omit it for one replica)"
        );
    }

    #[test]
    fn resources_and_the_data_size_are_read() {
        let harness = Harness::parse(
            r#"{ "version": 1, "name": "bot", "spec": "bot.json", "data_size": "1Gi",
                 "resources": { "cpu": "500m", "memory": "512Mi" } }"#,
        )
        .unwrap();

        assert_eq!(harness.data_size.as_deref(), Some("1Gi"));
        let resources = harness.resources.unwrap();
        assert_eq!(resources.cpu.as_deref(), Some("500m"));
        assert_eq!(resources.memory.as_deref(), Some("512Mi"));
    }

    #[test]
    fn both_resources_are_optional_and_unknown_keys_are_refused() {
        let cpu_only = Harness::parse(
            r#"{ "version": 1, "name": "bot", "spec": "bot.json", "resources": { "cpu": "1" } }"#,
        )
        .unwrap();
        let unknown = Harness::parse(
            r#"{ "version": 1, "name": "bot", "spec": "bot.json", "resources": { "gpu": "1" } }"#,
        )
        .unwrap_err();

        assert_eq!(cpu_only.resources.unwrap().memory, None);
        assert!(unknown.to_string().starts_with("/resources"), "{unknown}");
    }

    #[test]
    fn a_value_that_is_no_quantity_is_refused_at_its_field() {
        let cpu = Harness::parse(
            r#"{ "version": 1, "name": "bot", "spec": "bot.json", "resources": { "cpu": "lots" } }"#,
        )
        .unwrap_err();
        let memory = Harness::parse(
            r#"{ "version": 1, "name": "bot", "spec": "bot.json", "resources": { "memory": "5 Gi" } }"#,
        )
        .unwrap_err();
        let size = Harness::parse(
            r#"{ "version": 1, "name": "bot", "spec": "bot.json", "data_size": "big" }"#,
        )
        .unwrap_err();

        assert_eq!(
            cpu.to_string(),
            "/resources/cpu: 'lots' is not a quantity (examples: 500m, 512Mi, 1Gi)"
        );
        assert!(memory.to_string().starts_with("/resources/memory: '5 Gi'"));
        assert!(size.to_string().starts_with("/data_size: 'big'"));
    }

    #[test]
    fn more_replicas_than_one_are_refused_with_a_data_size() {
        let error = Harness::parse(
            r#"{ "version": 1, "name": "bot", "spec": "bot.json", "replicas": 2,
                 "data_size": "1Gi" }"#,
        )
        .unwrap_err();
        let one = Harness::parse(
            r#"{ "version": 1, "name": "bot", "spec": "bot.json", "replicas": 1,
                 "data_size": "1Gi" }"#,
        );

        assert_eq!(
            error.to_string(),
            "/replicas: more than one replica cannot share the volume of `data_size` \
             (ReadWriteOnce): set `replicas` to 1 or leave `data_size` out"
        );
        assert!(one.is_ok());
    }

    #[test]
    fn an_ingress_has_a_host_and_optionally_a_tls_issuer_and_a_class() {
        let harness = Harness::parse(
            r#"{ "version": 1, "name": "bot", "spec": "bot.json",
                 "ingress": { "host": "bot.example.com", "tls_issuer": "letsencrypt",
                              "class": "traefik" } }"#,
        )
        .unwrap();
        let host_only = Harness::parse(
            r#"{ "version": 1, "name": "bot", "spec": "bot.json",
                 "ingress": { "host": "bot.example.com" } }"#,
        )
        .unwrap();

        let ingress = harness.ingress.unwrap();
        assert_eq!(ingress.host, "bot.example.com");
        assert_eq!(ingress.tls_issuer.as_deref(), Some("letsencrypt"));
        assert_eq!(ingress.class.as_deref(), Some("traefik"));
        let ingress = host_only.ingress.unwrap();
        assert_eq!((ingress.tls_issuer, ingress.class), (None, None));
    }

    #[test]
    fn an_ingress_without_a_host_is_refused_at_the_ingress() {
        let error = Harness::parse(
            r#"{ "version": 1, "name": "bot", "spec": "bot.json",
                 "ingress": { "class": "traefik" } }"#,
        )
        .unwrap_err();

        assert!(error.to_string().starts_with("/ingress"), "{error}");
        assert!(error.to_string().contains("host"), "{error}");
    }

    #[test]
    fn an_ingress_host_that_is_no_host_name_is_refused() {
        let error = Harness::parse(
            r#"{ "version": 1, "name": "bot", "spec": "bot.json",
                 "ingress": { "host": "https://bot.example.com" } }"#,
        )
        .unwrap_err();

        assert_eq!(
            error.to_string(),
            "/ingress/host: takes a host name, not 'https://bot.example.com'"
        );
    }

    #[test]
    fn an_empty_tls_issuer_or_class_is_refused() {
        let issuer = Harness::parse(
            r#"{ "version": 1, "name": "bot", "spec": "bot.json",
                 "ingress": { "host": "b.example.com", "tls_issuer": "" } }"#,
        )
        .unwrap_err();
        let class = Harness::parse(
            r#"{ "version": 1, "name": "bot", "spec": "bot.json",
                 "ingress": { "host": "b.example.com", "class": "a b" } }"#,
        )
        .unwrap_err();

        assert!(
            issuer.to_string().starts_with("/ingress/tls_issuer:"),
            "{issuer}"
        );
        assert!(class.to_string().starts_with("/ingress/class:"), "{class}");
    }

    #[test]
    fn an_image_reference_with_a_registry_port_is_accepted() {
        let harness = Harness::parse(
            r#"{ "version": 1, "name": "bot", "spec": "bot.json",
                 "image": "localhost:5000/agent:0.1.0" }"#,
        )
        .unwrap();

        assert_eq!(harness.image.as_deref(), Some("localhost:5000/agent:0.1.0"));
    }
    #[test]
    fn a_harness_may_describe_what_its_agent_is_for() {
        let harness = bot(r#", "description": "Summarises tickets""#);

        assert_eq!(harness.description.as_deref(), Some("Summarises tickets"));
        assert_eq!(bot("").description, None);
    }

    fn bot(extra: &str) -> Harness {
        Harness::parse(&format!(
            r#"{{ "version": 1, "name": "bot", "spec": "bot.json"{extra} }}"#
        ))
        .unwrap()
    }

    #[test]
    fn the_cluster_name_is_the_harness_name_without_a_prefix_or_cluster_name() {
        let identity = bot("").cluster_identity(None).unwrap();

        assert_eq!(identity.name, "bot");
        assert_eq!(identity.namespace, "bot");
    }

    #[test]
    fn the_prefix_comes_before_the_name_and_the_namespace_follows_the_cluster_name() {
        let identity = bot("").cluster_identity(Some("acme-")).unwrap();

        assert_eq!(identity.name, "acme-bot");
        assert_eq!(identity.namespace, "acme-bot");
    }

    #[test]
    fn an_explicit_cluster_name_ignores_the_prefix_and_a_namespace_field_wins() {
        let named = bot(r#", "cluster_name": "support""#)
            .cluster_identity(Some("acme-"))
            .unwrap();
        let spaced = bot(r#", "namespace": "team-a""#)
            .cluster_identity(Some("acme-"))
            .unwrap();

        assert_eq!(
            (named.name.as_str(), named.namespace.as_str()),
            ("support", "support")
        );
        assert_eq!(
            (spaced.name.as_str(), spaced.namespace.as_str()),
            ("acme-bot", "team-a")
        );
    }

    #[test]
    fn a_prefix_that_makes_the_name_too_long_or_is_no_label_start_is_refused() {
        let long = "a".repeat(61);

        let too_long = bot("").cluster_identity(Some(&long)).unwrap_err();
        let upper = bot("").cluster_identity(Some("Acme-")).unwrap_err();
        let dash = bot("").cluster_identity(Some("-acme")).unwrap_err();

        assert!(too_long.contains("is no DNS label"), "{too_long}");
        assert!(
            upper.contains("must be the start of a DNS label"),
            "{upper}"
        );
        assert!(dash.contains("must be the start of a DNS label"), "{dash}");
    }

    #[test]
    fn an_ollama_host_must_be_a_reachable_http_url_not_localhost() {
        for good in [
            "http://ollama.ollama.svc:11434",
            "http://192.168.178.10:11434",
            "https://ollama.example.com/",
        ] {
            assert_eq!(check_ollama_host(good), Ok(()), "{good}");
        }
        for (bad, text) in [
            (
                "http://localhost:11434",
                "localhost inside a pod is the pod itself",
            ),
            (
                "http://127.0.0.1:11434",
                "localhost inside a pod is the pod itself",
            ),
            (
                "http://[::1]:11434",
                "localhost inside a pod is the pod itself",
            ),
            ("ollama.svc:11434", "must be an http or https URL"),
            ("ftp://ollama:11434", "must be an http or https URL"),
            ("http://ollama:11434/api", "must not have a path"),
            ("http://", "must be an http or https URL"),
        ] {
            let error = check_ollama_host(bad).unwrap_err();
            assert!(error.contains(text), "{bad}: {error}");
        }
    }

    #[test]
    fn a_cluster_name_or_namespace_that_is_no_dns_label_is_refused_at_its_field() {
        let name = Harness::parse(
            r#"{ "version": 1, "name": "bot", "spec": "bot.json", "cluster_name": "Bot_1" }"#,
        )
        .unwrap_err();
        let namespace = Harness::parse(
            r#"{ "version": 1, "name": "bot", "spec": "bot.json", "namespace": "-x" }"#,
        )
        .unwrap_err();

        assert!(
            name.to_string()
                .starts_with("/cluster_name: 'Bot_1' must be a DNS label")
        );
        assert!(
            namespace
                .to_string()
                .starts_with("/namespace: '-x' must be a DNS label")
        );
    }
}
