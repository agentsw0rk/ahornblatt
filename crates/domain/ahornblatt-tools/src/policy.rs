//! Policy for tool packages (ADR-0107 stage 4): which registries and git hosts are allowed
//! and whether signatures are required. Parsing the policy file is pure (text in, value out);
//! reading key files and checking signatures is the job of the adapters.

use serde::Deserialize;

/// The settings of `[tool_packages]` in `ahornblatt.toml` (or the file named by
/// `AHORNBLATT_TOOL_POLICY`). Paths are as written; the caller resolves them relative to the
/// policy file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolPolicy {
    /// OCI registries (`ghcr.io`) or registry/repository prefixes (`ghcr.io/acme`) that may be
    /// used. Missing: any; empty: none.
    #[serde(default)]
    pub allowed_registries: Option<Vec<String>>,
    /// Git hosts (`github.com`) or host/path prefixes (`github.com/acme`) that may be used.
    /// Missing: any; empty: none.
    #[serde(default)]
    pub allowed_git_hosts: Option<Vec<String>>,
    /// Every package must carry a valid signature of one of the keys below.
    #[serde(default)]
    pub require_signatures: bool,
    /// Public keys (PEM, SPKI, P-256) that verify the cosign signatures of OCI packages.
    #[serde(default)]
    pub oci_keys: Vec<String>,
    /// File in the format of git's `gpg.ssh.allowedSignersFile` for signed commits and tags.
    #[serde(default)]
    pub git_allowed_signers: Option<String>,
    /// Hosts a tool's network grant may name (ADR-0135): exact hosts or `*.domain`. Missing: any;
    /// empty: no network access at all.
    #[serde(default)]
    pub allowed_network_hosts: Option<Vec<String>>,
    /// Whether grants may use plain `http://` (`insecure_http`); missing: yes.
    #[serde(default)]
    pub allow_insecure_http: Option<bool>,
    /// Upper bound of a grant's `max_response_bytes`; missing: 16 MiB.
    #[serde(default)]
    pub max_network_response_bytes: Option<u64>,
    /// Upper bound of a grant's `request_timeout_ms`; missing: 120000.
    #[serde(default)]
    pub max_network_request_timeout_ms: Option<u64>,
}

/// Upper bound of `max_response_bytes` when the policy sets none (ADR-0135).
pub const DEFAULT_MAX_NETWORK_RESPONSE_BYTES: u64 = 16 * 1024 * 1024;
/// Upper bound of `request_timeout_ms` when the policy sets none (ADR-0135).
pub const DEFAULT_MAX_NETWORK_REQUEST_TIMEOUT_MS: u64 = 120_000;

/// The parts of a network grant the policy bounds (ADR-0135); the grant type itself lives in the
/// spec model, which this crate does not depend on.
#[derive(Debug, Clone, Copy, Default)]
pub struct NetworkRequest<'a> {
    /// `allowed_hosts` of the grant.
    pub allowed_hosts: &'a [String],
    /// `insecure_http` of the grant.
    pub insecure_http: &'a [String],
    /// `max_response_bytes` of the grant, if set.
    pub max_response_bytes: Option<u64>,
    /// `request_timeout_ms` of the grant, if set.
    pub request_timeout_ms: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PolicyFile {
    #[serde(default)]
    tool_packages: ToolPolicy,
    /// The `[credentials]` table belongs to `ahornblatt-credentials` (ADR-0110), which checks it.
    #[serde(default)]
    #[allow(dead_code)]
    credentials: Option<serde::de::IgnoredAny>,
    /// The `[harness]` table belongs to the deployment (ADR-0131 D7: `registry`, `name_prefix`, …).
    #[serde(default)]
    #[allow(dead_code)]
    harness: Option<serde::de::IgnoredAny>,
}

/// Why a policy file is unusable.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PolicyError {
    /// Not valid TOML, an unknown key or a value of the wrong type.
    #[error("invalid tool policy: {0}")]
    Invalid(String),
    /// `require_signatures` without a key to verify with.
    #[error("invalid tool policy: `require_signatures` needs `oci_keys` or `git_allowed_signers`")]
    NoKeys,
}

/// A package source the policy does not allow; the text names the source and the rule.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct PolicyViolation(pub String);

impl ToolPolicy {
    /// Parses the text of a policy file; a file without `[tool_packages]` allows everything.
    pub fn parse(text: &str) -> Result<Self, PolicyError> {
        let file: PolicyFile =
            toml::from_str(text).map_err(|error| PolicyError::Invalid(error.to_string()))?;
        let policy = file.tool_packages;
        if policy.require_signatures
            && policy.oci_keys.is_empty()
            && policy.git_allowed_signers.is_none()
        {
            return Err(PolicyError::NoKeys);
        }
        Ok(policy)
    }

    /// Checks the OCI package `registry/repository` against `allowed_registries`.
    pub fn check_oci(&self, registry: &str, repository: &str) -> Result<(), PolicyViolation> {
        let target = format!("{registry}/{repository}");
        match &self.allowed_registries {
            Some(allowed) if !allowed.iter().any(|prefix| has_prefix(&target, prefix)) => {
                Err(PolicyViolation(format!(
                    "`{target}` is not allowed by the tool policy: `allowed_registries` lists {}",
                    listing(allowed)
                )))
            }
            _ => Ok(()),
        }
    }

    /// Checks a network grant at JSON pointer `pointer` against the network keys: every host must
    /// be covered by `allowed_network_hosts` (an exact host by the same entry or by a `*.domain`
    /// above it, `*.d` only by `*.d` or a wider wildcard), plain http needs `allow_insecure_http`,
    /// the limits must not exceed the maxima. Returns the pointer and the violation of each problem.
    pub fn check_network(
        &self,
        pointer: &str,
        request: &NetworkRequest<'_>,
    ) -> Vec<(String, PolicyViolation)> {
        let mut found = Vec::new();
        if let Some(listed) = &self.allowed_network_hosts {
            for (index, host) in request.allowed_hosts.iter().enumerate() {
                if !listed.iter().any(|entry| covers(entry, host)) {
                    let shown: Vec<String> = listed.iter().map(|e| format!("'{e}'")).collect();
                    let shown = if shown.is_empty() {
                        "nothing".to_owned()
                    } else {
                        shown.join(", ")
                    };
                    found.push((
                        format!("{pointer}/allowed_hosts/{index}"),
                        PolicyViolation(format!(
                            "'{host}' is not allowed by the tool policy: allowed_network_hosts lists {shown}"
                        )),
                    ));
                }
            }
        }
        if self.allow_insecure_http == Some(false) && !request.insecure_http.is_empty() {
            found.push((
                format!("{pointer}/insecure_http/0"),
                PolicyViolation(
                    "plain http is forbidden by the tool policy (allow_insecure_http = false)"
                        .into(),
                ),
            ));
        }
        let bounds = [
            (
                "max_response_bytes",
                "max_network_response_bytes",
                request.max_response_bytes,
                self.max_network_response_bytes
                    .unwrap_or(DEFAULT_MAX_NETWORK_RESPONSE_BYTES),
            ),
            (
                "request_timeout_ms",
                "max_network_request_timeout_ms",
                request.request_timeout_ms,
                self.max_network_request_timeout_ms
                    .unwrap_or(DEFAULT_MAX_NETWORK_REQUEST_TIMEOUT_MS),
            ),
        ];
        for (field, key, value, max) in bounds {
            if let Some(value) = value.filter(|value| *value > max) {
                found.push((
                    format!("{pointer}/{field}"),
                    PolicyViolation(format!("{value} is above the tool policy's {key} ({max})")),
                ));
            }
        }
        found
    }

    /// Checks the git repository `url` (`https://host/path`) against `allowed_git_hosts`.
    pub fn check_git(&self, url: &str) -> Result<(), PolicyViolation> {
        let target = git_target(url);
        match &self.allowed_git_hosts {
            Some(allowed) if !allowed.iter().any(|prefix| has_prefix(&target, prefix)) => {
                Err(PolicyViolation(format!(
                    "the git repository `{target}` is not allowed by the tool policy: \
                     `allowed_git_hosts` lists {}",
                    listing(allowed)
                )))
            }
            _ => Ok(()),
        }
    }
}

/// Whether the policy entry `entry` (exact host or `*.domain`) covers the grant host `host`.
pub(crate) fn covers(entry: &str, host: &str) -> bool {
    let (entry, host) = (
        entry.trim().to_ascii_lowercase(),
        host.trim().to_ascii_lowercase(),
    );
    match (entry.strip_prefix("*."), host.strip_prefix("*.")) {
        (None, None) => entry == host,
        (None, Some(_)) => false,
        (Some(domain), None) => host.ends_with(&format!(".{domain}")),
        (Some(domain), Some(sub)) => sub == domain || sub.ends_with(&format!(".{domain}")),
    }
}

fn listing(allowed: &[String]) -> String {
    if allowed.is_empty() {
        "nothing".to_owned()
    } else {
        allowed
            .iter()
            .map(|entry| format!("`{entry}`"))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// `host/path` of a repository URL without scheme and a trailing `.git`.
fn git_target(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let rest = rest.trim_end_matches('/');
    rest.strip_suffix(".git").unwrap_or(rest).to_owned()
}

/// `prefix` matches `target` as a whole or up to a `/` (the host part ignoring case).
fn has_prefix(target: &str, prefix: &str) -> bool {
    let prefix = prefix.trim_end_matches('/');
    let prefix = prefix.split_once("://").map_or(prefix, |(_, rest)| rest);
    let prefix = prefix.strip_suffix(".git").unwrap_or(prefix);
    if prefix.is_empty() || target.len() < prefix.len() || !target.is_char_boundary(prefix.len()) {
        return false;
    }
    let (head, tail) = target.split_at(prefix.len());
    // Registry and host names are case-insensitive, paths are not.
    let host_len = prefix.find('/').unwrap_or(prefix.len());
    head[..host_len].eq_ignore_ascii_case(&prefix[..host_len])
        && head[host_len..] == prefix[host_len..]
        && (tail.is_empty() || tail.starts_with('/'))
}
