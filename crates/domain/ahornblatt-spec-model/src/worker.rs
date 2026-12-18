//! The worker envelope (ADR-0142, F09.12): what a worker may do at most. A task spec that arrives
//! at a worker may only narrow it; the check is `ahornblatt_spec::admit`. The types are pure data
//! (no IO); the harness file section `worker` that carries them comes in a later stage.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{BUILTIN_GROUPS, SpecError, ToolPackageSpec};

/// Default for [`WorkerEnvelope::max_spec_bytes`].
pub const DEFAULT_MAX_SPEC_BYTES: u64 = 65_536;

/// The bounds a worker runs every task spec in (ADR-0142 "Envelope format"). Everything that is
/// left out is refused: no model, no tool group, no host, no secret.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkerEnvelope {
    /// Models a task may use, as `provider:id` patterns where `*` matches any run of characters
    /// (also none) in the id, e.g. `anthropic:claude-sonnet-*`. The provider must match exactly.
    #[serde(default)]
    pub models: Vec<String>,
    /// Built-in tool groups a task may use: `user`, `think`, `command`, `todo`, `kv`, `git`,
    /// `file`. `user` is never admitted (no human at a worker), `command` also needs
    /// `allow.command`.
    #[serde(default)]
    pub builtin_tools: Vec<String>,
    /// Tool packages the worker has locked at start; a task uses one by repeating the entry.
    #[serde(default)]
    pub tool_packages: Vec<ToolPackageSpec>,
    /// Git catalogs whose packages (and skills) a task may reference per task.
    #[serde(default)]
    pub package_catalogs: Vec<PackageCatalog>,
    /// The network ceiling: no grant of a task may exceed it.
    #[serde(default)]
    pub network: WorkerNetwork,
    /// Names of the environment variables (secrets) a task may name as `${NAME}`.
    #[serde(default)]
    pub credentials: Vec<String>,
    /// The `agent_tools` targets a task may call: `harness:<name>` references or URLs.
    #[serde(default)]
    pub agent_tools: Vec<String>,
    /// Dangerous features the envelope allows; all off by default.
    #[serde(default)]
    pub allow: WorkerAllow,
    /// Ceilings for the limits of a task; the task's own limits are clamped to them.
    #[serde(default)]
    pub limits: WorkerLimits,
    /// Tasks that run at the same time in one pod (at least 1, default 1).
    #[serde(default = "default_concurrency")]
    pub concurrency: u32,
    /// Tasks that wait for a free slot; further tasks are rejected as busy (default 0).
    #[serde(default)]
    pub queue: u32,
    /// Largest task spec as serialized JSON (default 65536 bytes).
    #[serde(default = "default_max_spec_bytes")]
    pub max_spec_bytes: u64,
    /// Size limits of the per-pod cache of per-task packages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package_cache: Option<PackageCache>,
    /// Second isolation layer around the process.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sandbox: Option<WorkerSandbox>,
    /// Write the spec of every task into its audit line, for debugging (default `false`: the
    /// audit line has the spec's hash only).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub log_specs: bool,
}

fn default_concurrency() -> u32 {
    1
}

fn default_max_spec_bytes() -> u64 {
    DEFAULT_MAX_SPEC_BYTES
}

impl Default for WorkerEnvelope {
    /// The tightest envelope: nothing is allowed.
    fn default() -> Self {
        Self {
            models: Vec::new(),
            builtin_tools: Vec::new(),
            tool_packages: Vec::new(),
            package_catalogs: Vec::new(),
            network: WorkerNetwork::default(),
            credentials: Vec::new(),
            agent_tools: Vec::new(),
            allow: WorkerAllow::default(),
            limits: WorkerLimits::default(),
            concurrency: default_concurrency(),
            queue: 0,
            max_spec_bytes: default_max_spec_bytes(),
            package_cache: None,
            sandbox: None,
            log_specs: false,
        }
    }
}

/// A git repository of tool packages (and skills) that tasks may use (ADR-0142 D5).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PackageCatalog {
    /// Repository URL, as a task writes it in `git`.
    pub git: String,
    /// Names of the studio-wide trusted keys whose signed tags are accepted (checked when a
    /// package is fetched, not by the admission check).
    #[serde(default)]
    pub signers: Vec<String>,
    /// Allow-list: package name (the first part of the tag `<package>-vX.Y.Z`) → version range
    /// (`^1`, `>=1.0.0, <2.0.0`, `~1.2`, `1.2.3`). Missing: every package of the catalog.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub packages: Option<std::collections::BTreeMap<String, String>>,
    /// Where the prebuilt modules of a release are downloaded from, an `https://` URL in which
    /// `{tag}` (the release tag) and `{file}` (the asset `<package>-<module file>`) are replaced.
    /// Missing: `<git>/releases/download/{tag}/{file}`, the layout of GitHub, Gitea and Forgejo
    /// releases. Its host is part of the worker's egress.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub module_url: Option<String>,
}

/// The network ceiling of an envelope.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkerNetwork {
    /// Hosts every grant and MCP server of a task must stay inside: an exact host or
    /// `*.domain` for its subdomains.
    #[serde(default)]
    pub allowed_hosts: Vec<String>,
}

/// Dangerous features an envelope may allow (ADR-0142 D8).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkerAllow {
    /// Inline tool code, `code` nodes, `on_code` conditions and edge `transform`s.
    #[serde(default)]
    pub code: bool,
    /// `self_tools`: the agent builds tools during the run.
    #[serde(default)]
    pub self_tools: bool,
    /// The built-in `command` group (`run_command`).
    #[serde(default)]
    pub command: bool,
    /// MCP servers that are started as local processes (stdio).
    #[serde(default)]
    pub mcp_stdio: bool,
}

/// Ceilings for the limits of a task (ADR-0078). A field that is left out sets no ceiling.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkerLimits {
    /// At most this cost per task (> 0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_cost: Option<f64>,
    /// At most this many input and output tokens per task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u64>,
    /// At most this many node executions per graph run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_steps: Option<u64>,
    /// At most this many tool calls per task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tool_calls: Option<u64>,
    /// At most this many tokens per request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_prompt_tokens: Option<u64>,
    /// Wall clock of a task in seconds; applied by the worker host, not part of a spec.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_duration_s: Option<u64>,
}

/// Size limits of the package cache (ADR-0142 D5).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PackageCache {
    /// Size of the cache as a Kubernetes quantity, e.g. `512Mi`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_bytes: Option<String>,
    /// Number of packages kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_packages: Option<u32>,
    /// Largest prebuilt module (and declaration) of a per-task package, as a quantity; default
    /// `8Mi`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_module_bytes: Option<String>,
    /// Time for fetching one per-task package (git and modules), in seconds; default 30.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fetch_timeout_s: Option<u64>,
    /// Time for compiling the modules of one per-task package, in seconds; default 60.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compile_timeout_s: Option<u64>,
}

impl PackageCache {
    /// `max_bytes` in bytes (default 512 MiB).
    pub fn max_bytes_value(&self) -> u64 {
        self.max_bytes
            .as_deref()
            .and_then(quantity_bytes)
            .unwrap_or(512 << 20)
    }

    /// `max_packages` (default 32).
    pub fn max_packages_value(&self) -> usize {
        self.max_packages.unwrap_or(32).max(1) as usize
    }

    /// `max_module_bytes` in bytes (default 8 MiB).
    pub fn max_module_bytes_value(&self) -> u64 {
        self.max_module_bytes
            .as_deref()
            .and_then(quantity_bytes)
            .unwrap_or(8 << 20)
    }
}

/// The value of a quantity such as `512Mi`, `1G` or `4096` in bytes; `None` for text that is not
/// one (or a fraction of a byte).
pub fn quantity_bytes(text: &str) -> Option<u64> {
    if !crate::is_quantity(text) {
        return None;
    }
    let digits = text.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let factor: f64 = match &text[digits.len()..] {
        "" => 1.0,
        "k" => 1e3,
        "M" => 1e6,
        "G" => 1e9,
        "T" => 1e12,
        "P" => 1e15,
        "E" => 1e18,
        "Ki" => 1024.0,
        "Mi" => 1024f64.powi(2),
        "Gi" => 1024f64.powi(3),
        "Ti" => 1024f64.powi(4),
        "Pi" => 1024f64.powi(5),
        "Ei" => 1024f64.powi(6),
        _ => return None,
    };
    let bytes = digits.parse::<f64>().ok()? * factor;
    (bytes >= 1.0 && bytes.fract() == 0.0 && bytes < u64::MAX as f64).then_some(bytes as u64)
}

/// Second isolation layer of the pod (ADR-0142 "Sandbox class").
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkerSandbox {
    /// `runtimeClassName` of the pod, e.g. `gvisor` or `kata`.
    pub runtime_class: String,
}

/// A problem of an envelope: the JSON pointer inside the envelope and what to change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvelopeProblem {
    /// JSON pointer inside the envelope (`/models/0`).
    pub pointer: String,
    /// What is wrong and what to write instead.
    pub message: String,
}

impl std::fmt::Display for EnvelopeProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.pointer, self.message)
    }
}

/// Splits a model pattern `provider:id-glob` at the first `:`; both parts must be non-empty and
/// the provider has no `*`.
pub fn split_model_pattern(pattern: &str) -> Option<(&str, &str)> {
    pattern
        .split_once(':')
        .filter(|(provider, id)| !provider.is_empty() && !provider.contains('*') && !id.is_empty())
}

/// Whether `text` matches `glob`, where `*` matches any run of characters (also none) and every
/// other character matches itself.
pub fn glob_matches(glob: &str, text: &str) -> bool {
    let (glob, text): (Vec<char>, Vec<char>) = (glob.chars().collect(), text.chars().collect());
    let (mut g, mut t) = (0, 0);
    let (mut star, mut mark) = (None, 0);
    while t < text.len() {
        if g < glob.len() && glob[g] == '*' {
            star = Some(g);
            mark = t;
            g += 1;
        } else if g < glob.len() && glob[g] == text[t] {
            g += 1;
            t += 1;
        } else if let Some(star_at) = star {
            g = star_at + 1;
            mark += 1;
            t = mark;
        } else {
            return false;
        }
    }
    glob[g..].iter().all(|c| *c == '*')
}

impl WorkerEnvelope {
    /// Reads an envelope strictly: unknown fields, wrong types and missing parts are format
    /// errors with a pointer. Content is checked by [`WorkerEnvelope::check`].
    pub fn parse(json: &str) -> Result<Self, SpecError> {
        let document: serde_json::Value = serde_json::from_str(json)?;
        serde_path_to_error::deserialize(document).map_err(crate::format_error)
    }

    /// Whether `provider:id` matches an entry of `models`.
    pub fn allows_model(&self, provider: &str, id: &str) -> bool {
        self.models
            .iter()
            .filter_map(|pattern| split_model_pattern(pattern))
            .any(|(p, glob)| p == provider && glob_matches(glob, id))
    }

    /// Everything wrong with the content of the envelope, all at once.
    pub fn check(&self) -> Vec<EnvelopeProblem> {
        let mut problems = Vec::new();
        let mut add = |pointer: String, message: String| {
            problems.push(EnvelopeProblem { pointer, message });
        };
        for (i, model) in self.models.iter().enumerate() {
            if split_model_pattern(model).is_none() {
                add(
                    format!("/models/{i}"),
                    format!(
                        "'{model}' is not a model pattern; write `provider:id` with `*` only in the id, e.g. `anthropic:claude-sonnet-*`"
                    ),
                );
            }
        }
        let groups: Vec<String> = BUILTIN_GROUPS
            .iter()
            .map(|info| group_name(info.group).to_owned())
            .collect();
        for (i, group) in self.builtin_tools.iter().enumerate() {
            if !groups.contains(group) {
                add(
                    format!("/builtin_tools/{i}"),
                    format!(
                        "'{group}' is not a built-in tool group; use one of {}",
                        groups.join(", ")
                    ),
                );
            }
        }
        for (i, host) in self.network.allowed_hosts.iter().enumerate() {
            if !valid_host_pattern(host) {
                add(
                    format!("/network/allowed_hosts/{i}"),
                    format!(
                        "'{host}' is not a host; write an exact host name or `*.domain` without scheme, port or path"
                    ),
                );
            }
        }
        for (i, name) in self.credentials.iter().enumerate() {
            if !valid_env_name(name) {
                add(
                    format!("/credentials/{i}"),
                    format!(
                        "'{name}' is not an environment variable name (letters, digits and `_`, not starting with a digit)"
                    ),
                );
            }
        }
        for (i, target) in self.agent_tools.iter().enumerate() {
            if target.trim().is_empty() {
                add(
                    format!("/agent_tools/{i}"),
                    "empty target; write `harness:<name>` or a URL".into(),
                );
            }
        }
        for (i, catalog) in self.package_catalogs.iter().enumerate() {
            if !catalog.git.starts_with("https://") {
                add(
                    format!("/package_catalogs/{i}/git"),
                    "a catalog repository must be an `https://` URL".into(),
                );
            }
            if catalog.signers.is_empty() {
                add(
                    format!("/package_catalogs/{i}/signers"),
                    "name at least one trusted signer; per-task packages always need a signed tag"
                        .into(),
                );
            }
            if let Some(url) = &catalog.module_url
                && (!url.starts_with("https://")
                    || url.split("://").nth(1).is_none_or(|rest| {
                        rest.split('/').next().is_none_or(|host| host.is_empty())
                    }))
            {
                add(
                    format!("/package_catalogs/{i}/module_url"),
                    "must be an `https://` URL with a host, e.g. `https://releases.example.com/{tag}/{file}`"
                        .into(),
                );
            }
            for (name, range) in catalog.packages.iter().flatten() {
                if let Err(reason) = crate::VersionRange::parse(range) {
                    add(
                        format!(
                            "/package_catalogs/{i}/packages/{}",
                            crate::escape_pointer_token(name)
                        ),
                        format!("'{range}' is not a version range: {reason}"),
                    );
                }
            }
        }
        if self.concurrency == 0 {
            add(
                "/concurrency".into(),
                "must be at least 1; a worker that runs no task is useless".into(),
            );
        }
        if self.max_spec_bytes == 0 {
            add(
                "/max_spec_bytes".into(),
                "must be at least 1; omit it for the default of 65536".into(),
            );
        }
        let positive = |value: Option<u64>| value.is_none_or(|v| v > 0);
        let limits = &self.limits;
        for (name, ok) in [
            ("max_tokens", positive(limits.max_tokens)),
            ("max_steps", positive(limits.max_steps)),
            ("max_tool_calls", positive(limits.max_tool_calls)),
            ("max_prompt_tokens", positive(limits.max_prompt_tokens)),
            ("max_duration_s", positive(limits.max_duration_s)),
            (
                "max_cost",
                limits.max_cost.is_none_or(|c| c.is_finite() && c > 0.0),
            ),
        ] {
            if !ok {
                add(
                    format!("/limits/{name}"),
                    "must be greater than 0; leave it out for no ceiling".into(),
                );
            }
        }
        if let Some(cache) = &self.package_cache {
            for (name, value) in [
                ("max_bytes", cache.max_bytes.as_deref()),
                ("max_module_bytes", cache.max_module_bytes.as_deref()),
            ] {
                if let Some(bytes) = value
                    && quantity_bytes(bytes).is_none()
                {
                    add(
                        format!("/package_cache/{name}"),
                        format!(
                            "'{bytes}' is not a quantity of at least one byte; write e.g. `512Mi`"
                        ),
                    );
                }
            }
            for (name, value) in [
                ("fetch_timeout_s", cache.fetch_timeout_s),
                ("compile_timeout_s", cache.compile_timeout_s),
            ] {
                if value == Some(0) {
                    add(
                        format!("/package_cache/{name}"),
                        "must be at least 1 second; leave it out for the default".into(),
                    );
                }
            }
            if cache.max_packages == Some(0) {
                add(
                    "/package_cache/max_packages".into(),
                    "must be at least 1; leave it out for the default of 32".into(),
                );
            }
        }
        if let Some(sandbox) = &self.sandbox
            && sandbox.runtime_class.trim().is_empty()
        {
            add(
                "/sandbox/runtime_class".into(),
                "must name a RuntimeClass, e.g. `gvisor`".into(),
            );
        }
        problems
    }
}

/// The hex SHA-256 of a JSON document as canonical JSON (keys sorted, no whitespace): the hash
/// that a worker reports for a task spec (`worker.spec_sha256`, ADR-0142).
pub fn json_sha256(value: &serde_json::Value) -> String {
    // `serde_json::Map` keeps its keys sorted, so `to_string` is canonical.
    crate::sha256::sha256_hex(value.to_string().as_bytes())
}

/// The name of a built-in tool group in an envelope's `builtin_tools`.
pub fn group_name(group: crate::BuiltinGroup) -> &'static str {
    use crate::BuiltinGroup::*;
    match group {
        User => "user",
        Think => "think",
        Command => "command",
        Todo => "todo",
        Kv => "kv",
        Git => "git",
        File => "file",
    }
}

fn valid_host_pattern(host: &str) -> bool {
    let name = host.strip_prefix("*.").unwrap_or(host);
    !name.is_empty() && !name.contains(['/', ':', ' ', '*'])
}

fn valid_env_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(|c: char| c.is_ascii_digit())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn adr_envelope() -> serde_json::Value {
        json!({
            "models": ["anthropic:claude-sonnet-*", "openai:gpt-5-mini"],
            "builtin_tools": ["think", "todo", "file"],
            "tool_packages": [
                { "git": "https://github.com/agentsw0rk/ahornblatt-tool-packages", "path": "fetch", "tag": "fetch-v1.0.0" } ],
            "package_catalogs": [
                { "git": "https://github.com/agentsw0rk/ahornblatt-tool-packages", "signers": ["owner-tags"],
                  "packages": { "atlassian": "^1", "github": "^1" } } ],
            "network": { "allowed_hosts": ["*.atlassian.net", "api.github.com"] },
            "credentials": ["ATLASSIAN_EMAIL", "ATLASSIAN_API_TOKEN", "GITHUB_TOKEN"],
            "agent_tools": ["harness:reviewer"],
            "allow": { "code": false, "self_tools": false, "command": false, "mcp_stdio": false },
            "limits": { "max_cost": 0.50, "max_tokens": 200000, "max_steps": 200,
                        "max_tool_calls": 50, "max_duration_s": 600 },
            "concurrency": 4, "queue": 16, "max_spec_bytes": 65536,
            "package_cache": { "max_bytes": "512Mi", "max_packages": 32 },
            "sandbox": { "runtime_class": "gvisor" }
        })
    }

    #[test]
    fn the_envelope_of_the_adr_parses_and_is_clean() {
        let envelope = WorkerEnvelope::parse(&adr_envelope().to_string()).unwrap();
        assert_eq!(envelope.models.len(), 2);
        assert_eq!(envelope.concurrency, 4);
        assert_eq!(envelope.limits.max_cost, Some(0.5));
        assert_eq!(envelope.check(), vec![]);
        let again = WorkerEnvelope::parse(&serde_json::to_string(&envelope).unwrap()).unwrap();
        assert_eq!(again, envelope);
    }

    #[test]
    fn an_empty_envelope_is_the_tightest_one() {
        let envelope = WorkerEnvelope::parse("{}").unwrap();
        assert_eq!(envelope, WorkerEnvelope::default());
        assert!(!envelope.allow.code && envelope.models.is_empty());
        assert_eq!(envelope.concurrency, 1);
        assert_eq!(envelope.max_spec_bytes, 65_536);
    }

    #[test]
    fn specs_are_not_logged_unless_the_envelope_asks_for_it() {
        assert!(!WorkerEnvelope::parse("{}").unwrap().log_specs);
        let envelope = WorkerEnvelope::parse(r#"{ "log_specs": true }"#).unwrap();
        assert!(envelope.log_specs);
        let again = WorkerEnvelope::parse(&serde_json::to_string(&envelope).unwrap()).unwrap();
        assert!(again.log_specs);
    }

    #[test]
    fn the_spec_hash_is_the_sha256_of_canonical_json() {
        let a = json!({ "b": 1, "a": [true, "x"] });
        let b = json!({ "a": [true, "x"], "b": 1 });
        assert_eq!(json_sha256(&a), json_sha256(&b));
        assert_eq!(
            json_sha256(&json!("abc")),
            crate::sha256::sha256_hex(b"\"abc\"")
        );
        assert_ne!(
            json_sha256(&a),
            json_sha256(&json!({ "a": [true, "y"], "b": 1 }))
        );
    }

    #[test]
    fn unknown_fields_and_wrong_types_are_format_errors_with_a_pointer() {
        let mut doc = adr_envelope();
        doc["allow"]["root"] = json!(true);
        let error = WorkerEnvelope::parse(&doc.to_string()).unwrap_err();
        assert!(matches!(&error, SpecError::Format { pointer, .. } if pointer == "/allow/root"));

        let mut doc = adr_envelope();
        doc["concurrency"] = json!("four");
        let error = WorkerEnvelope::parse(&doc.to_string()).unwrap_err();
        assert!(
            matches!(&error, SpecError::Format { pointer, .. } if pointer == "/concurrency"),
            "{error}"
        );
    }

    #[test]
    fn the_schema_is_derived() {
        let schema = schemars::schema_for!(WorkerEnvelope).to_value();
        assert!(schema["properties"]["allow"].is_object());
    }

    #[test]
    fn check_reports_every_problem_with_a_pointer() {
        let mut doc = adr_envelope();
        doc["models"] = json!(["claude", "*:x"]);
        doc["builtin_tools"] = json!(["files"]);
        doc["network"]["allowed_hosts"] = json!(["https://x.com"]);
        doc["credentials"] = json!(["1BAD"]);
        doc["package_catalogs"][0]["signers"] = json!([]);
        doc["package_catalogs"][0]["packages"] = json!({ "github": "latest" });
        doc["concurrency"] = json!(0);
        doc["limits"]["max_cost"] = json!(0);
        doc["package_cache"]["max_bytes"] = json!("lots");
        doc["sandbox"]["runtime_class"] = json!(" ");
        let envelope = WorkerEnvelope::parse(&doc.to_string()).unwrap();
        let pointers: Vec<String> = envelope.check().into_iter().map(|p| p.pointer).collect();
        assert_eq!(
            pointers,
            [
                "/models/0",
                "/models/1",
                "/builtin_tools/0",
                "/network/allowed_hosts/0",
                "/credentials/0",
                "/package_catalogs/0/signers",
                "/package_catalogs/0/packages/github",
                "/concurrency",
                "/limits/max_cost",
                "/package_cache/max_bytes",
                "/sandbox/runtime_class",
            ]
        );
    }

    #[test]
    fn model_patterns_match_the_provider_exactly_and_the_id_by_glob() {
        let envelope = WorkerEnvelope {
            models: vec![
                "anthropic:claude-sonnet-*".into(),
                "openai:gpt-5-mini".into(),
            ],
            ..WorkerEnvelope::default()
        };
        assert!(envelope.allows_model("anthropic", "claude-sonnet-4-5"));
        assert!(envelope.allows_model("anthropic", "claude-sonnet-"));
        assert!(envelope.allows_model("openai", "gpt-5-mini"));
        assert!(!envelope.allows_model("openai", "gpt-5-mini-2"));
        assert!(!envelope.allows_model("anthropic", "claude-opus-4"));
        assert!(!envelope.allows_model("openrouter", "claude-sonnet-4-5"));
        assert!(glob_matches("*", ""));
        assert!(glob_matches("a*b*c", "aXXbYYc"));
        assert!(!glob_matches("a*b*c", "aXXbYY"));
        assert!(glob_matches("*-mini", "gpt-5-mini"));
    }

    #[test]
    fn quantities_are_bytes() {
        assert_eq!(quantity_bytes("512Mi"), Some(512 << 20));
        assert_eq!(quantity_bytes("1G"), Some(1_000_000_000));
        assert_eq!(quantity_bytes("4096"), Some(4096));
        assert_eq!(quantity_bytes("0"), None);
        assert_eq!(quantity_bytes("lots"), None);
        assert_eq!(quantity_bytes("0.5"), None);
    }

    #[test]
    fn module_delivery_settings_are_checked_and_have_defaults() {
        let mut doc = adr_envelope();
        doc["package_catalogs"][0]["module_url"] =
            json!("https://releases.example.com/{tag}/{file}");
        doc["package_cache"] =
            json!({ "max_module_bytes": "1Mi", "fetch_timeout_s": 10, "compile_timeout_s": 20 });
        let envelope = WorkerEnvelope::parse(&doc.to_string()).unwrap();
        assert_eq!(envelope.check(), vec![]);
        let cache = envelope.package_cache.as_ref().unwrap();
        assert_eq!(cache.max_module_bytes_value(), 1 << 20);
        assert_eq!(cache.max_bytes_value(), 512 << 20);
        assert_eq!(cache.max_packages_value(), 32);
        doc["package_catalogs"][0]["module_url"] = json!("http://releases.example.com/{file}");
        doc["package_cache"] = json!({ "max_module_bytes": "x", "fetch_timeout_s": 0, "compile_timeout_s": 0, "max_packages": 0 });
        let pointers: Vec<String> = WorkerEnvelope::parse(&doc.to_string())
            .unwrap()
            .check()
            .into_iter()
            .map(|p| p.pointer)
            .collect();
        assert_eq!(
            pointers,
            [
                "/package_catalogs/0/module_url",
                "/package_cache/max_module_bytes",
                "/package_cache/fetch_timeout_s",
                "/package_cache/compile_timeout_s",
                "/package_cache/max_packages",
            ]
        );
    }
}
