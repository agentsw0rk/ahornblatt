//! The registry of a harness's default image (ADR-0128 H7). A harness is one agent tree (decision
//! 2); its image without an `image` of its own is `<registry>/<name>:<version>`, the registry from
//! `[harness] registry` of the nearest `ahornblatt.toml` above the harness file.

use std::path::{Path, PathBuf};

/// The file with the workspace's settings.
const CONFIG_FILE: &str = "ahornblatt.toml";

/// The `[harness]` section of the nearest `ahornblatt.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HarnessConfig {
    /// `registry`: the registry of a harness's default image.
    pub registry: Option<String>,
    /// `builder_image`: the `FROM` of the generated Dockerfile instead of the default builder image.
    pub builder_image: Option<String>,
    /// `schedule_image`: the ahornblatt CLI image the CronJobs of schedules run (ADR-0148).
    pub schedule_image: Option<String>,
    /// `name_prefix`: put in front of a harness's `name` to give its name in the cluster
    /// (ADR-0128 H12); checked by `ahornblatt_spec::check_name_prefix`.
    pub name_prefix: Option<String>,
    /// `ollama_host`: the address of the Ollama server for deployed agents (ADR-0128 H14), a URL;
    /// checked by `ahornblatt_spec::check_ollama_host`.
    pub ollama_host: Option<String>,
    /// `otel`: traces for every harness without an `observability` section (ADR-0145 D4).
    pub otel: bool,
    /// `otel_endpoint`: the OTLP/HTTP collector of the workspace instead of
    /// `ahornblatt_spec::DEFAULT_OTEL_ENDPOINT`; checked by `ahornblatt_spec::check_otel_endpoint`.
    pub otel_endpoint: Option<String>,
    /// `egress_cluster_cidr`: the pod and service ranges of the cluster that the egress policy
    /// excludes from "all addresses" (ADR-0128 H16); a list of CIDR ranges, empty without it.
    pub egress_cluster_cidr: Vec<String>,
    /// `egress_dns_namespace`: the namespace of the cluster's DNS pods (ADR-0128 H16).
    pub egress_dns_namespace: Option<String>,
    /// `egress_dns_selector`: the label of the cluster's DNS pods as `key=value` (ADR-0128 H16).
    pub egress_dns_selector: Option<String>,
    /// `kaniko_cache`: keep the base images of image builds in a claim of the build namespace
    /// (ADR-0129); off unless `true`.
    pub kaniko_cache: bool,
    /// `kaniko_cache_size`: the size of that claim, a Kubernetes quantity such as `20Gi`.
    pub kaniko_cache_size: Option<String>,
    /// The folder of the `ahornblatt.toml` that was read: the workspace root of the owner's
    /// harness path (H12). `None` without a file.
    pub root: Option<PathBuf>,
}

/// Checks a Kubernetes quantity of storage: digits (with an optional fraction) and an optional
/// unit; the error is the rest of the message after the key.
pub fn check_cache_size(text: &str) -> Result<(), String> {
    if is_size(text) {
        Ok(())
    } else {
        Err(format!("'{text}' must be a size such as 20Gi"))
    }
}

fn is_size(text: &str) -> bool {
    let digits = text.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let unit = &text[digits.len()..];
    !digits.is_empty()
        && digits.chars().all(|c| c.is_ascii_digit() || c == '.')
        && digits.chars().next().is_some_and(|c| c.is_ascii_digit())
        && matches!(
            unit,
            "" | "k" | "M" | "G" | "T" | "P" | "E" | "Ki" | "Mi" | "Gi" | "Ti" | "Pi" | "Ei"
        )
}

/// `[harness] registry` and `builder_image` of the nearest `ahornblatt.toml` in the folder of
/// `harness_file` or a folder above it; empty when there is none or the nearest has no such entry.
/// A file that is not TOML, a value that is no text, or one with a URL scheme (`https://…`) is an
/// error naming the file and the key.
pub fn harness_config(harness_file: &Path) -> Result<HarnessConfig, String> {
    let start = harness_file.parent().unwrap_or(Path::new("."));
    let Some(config) = start
        .ancestors()
        .map(|dir| dir.join(CONFIG_FILE))
        .find(|file| file.is_file())
    else {
        return Ok(HarnessConfig::default());
    };
    let fail = |message: String| format!("{}: {message}", config.display());
    let text = std::fs::read_to_string(&config).map_err(|error| fail(error.to_string()))?;
    let table: toml::Table = text
        .parse()
        .map_err(|error: toml::de::Error| fail(error.to_string()))?;
    let section = table.get("harness");
    let read = |key: &str| -> Result<Option<String>, String> {
        match section.and_then(|section| section.get(key)) {
            None => Ok(None),
            Some(toml::Value::String(value)) => match value.split_once("://") {
                Some((scheme, rest))
                    if !scheme.is_empty() && scheme.chars().all(|c| c.is_ascii_alphabetic()) =>
                {
                    Err(fail(format!(
                        "[harness] {key} has no scheme: write {rest} without {scheme}://"
                    )))
                }
                _ => Ok(Some(value.clone())),
            },
            Some(_) => Err(fail(format!("[harness] {key} must be text"))),
        }
    };
    let name_prefix = read("name_prefix")?;
    if let Some(prefix) = &name_prefix {
        ahornblatt_spec::check_name_prefix(prefix)
            .map_err(|message| fail(format!("[harness] name_prefix {message}")))?;
    }
    let ollama_host = match section.and_then(|section| section.get("ollama_host")) {
        None => None,
        Some(toml::Value::String(value)) => {
            ahornblatt_spec::check_ollama_host(value)
                .map_err(|message| fail(format!("[harness] ollama_host {message}")))?;
            Some(value.clone())
        }
        Some(_) => return Err(fail("[harness] ollama_host must be text".to_owned())),
    };
    let otel = match section.and_then(|section| section.get("otel")) {
        None => false,
        Some(toml::Value::Boolean(value)) => *value,
        Some(_) => return Err(fail("[harness] otel must be true or false".to_owned())),
    };
    let otel_endpoint = match section.and_then(|section| section.get("otel_endpoint")) {
        None => None,
        Some(toml::Value::String(value)) => Some(value.clone()),
        Some(_) => return Err(fail("[harness] otel_endpoint must be text".to_owned())),
    };
    if let Some(endpoint) = &otel_endpoint {
        if !ahornblatt_spec::check_otel_endpoint(endpoint) {
            return Err(fail(format!(
                "[harness] otel_endpoint '{endpoint}' is not an http(s) URL with a host (example: {})",
                ahornblatt_spec::DEFAULT_OTEL_ENDPOINT
            )));
        }
    }
    let egress_cluster_cidr = match section.and_then(|section| section.get("egress_cluster_cidr")) {
        None => Vec::new(),
        Some(toml::Value::Array(items)) => items
            .iter()
            .map(|item| {
                let toml::Value::String(range) = item else {
                    return Err(fail(
                        "[harness] egress_cluster_cidr must be a list of texts".to_owned(),
                    ));
                };
                ahornblatt_spec::check_cluster_cidr(range)
                    .map_err(|message| fail(format!("[harness] egress_cluster_cidr {message}")))?;
                Ok(range.clone())
            })
            .collect::<Result<Vec<_>, String>>()?,
        Some(_) => {
            return Err(fail(
                "[harness] egress_cluster_cidr must be a list of texts".to_owned(),
            ));
        }
    };
    let egress_dns_namespace = read("egress_dns_namespace")?;
    if let Some(namespace) = &egress_dns_namespace {
        ahornblatt_spec::check_dns_namespace(namespace)
            .map_err(|message| fail(format!("[harness] egress_dns_namespace {message}")))?;
    }
    let egress_dns_selector = read("egress_dns_selector")?;
    if let Some(selector) = &egress_dns_selector {
        ahornblatt_spec::check_dns_selector(selector)
            .map_err(|message| fail(format!("[harness] egress_dns_selector {message}")))?;
    }
    let kaniko_cache = match section.and_then(|section| section.get("kaniko_cache")) {
        None => false,
        Some(toml::Value::Boolean(value)) => *value,
        Some(_) => {
            return Err(fail(
                "[harness] kaniko_cache must be true or false".to_owned(),
            ));
        }
    };
    let kaniko_cache_size = read("kaniko_cache_size")?;
    if let Some(size) = &kaniko_cache_size {
        if !is_size(size) {
            return Err(fail(format!(
                "[harness] kaniko_cache_size '{size}' must be a size such as 20Gi"
            )));
        }
    }
    Ok(HarnessConfig {
        kaniko_cache,
        kaniko_cache_size,
        egress_cluster_cidr,
        egress_dns_namespace,
        egress_dns_selector,
        ollama_host,
        otel,
        otel_endpoint,
        registry: read("registry")?,
        builder_image: read("builder_image")?,
        schedule_image: read("schedule_image")?,
        name_prefix,
        root: config.parent().map(Path::to_path_buf),
    })
}

/// `[harness] registry` alone, see [`harness_config`].
pub fn harness_registry(harness_file: &Path) -> Result<Option<String>, String> {
    Ok(harness_config(harness_file)?.registry)
}
