//! The tool policy a worker pod carries (ADR-0142 gaps, part 3). An ordinary agent needs no policy
//! in its pod: its tool packages are resolved when its image is built and the policy was applied
//! then. A worker resolves its envelope's packages when it starts, so the pod gets the workspace's
//! `[tool_packages]` policy (the nearest `ahornblatt.toml` above the harness file) next to the
//! envelope, as a self-contained file: the key files the policy names are read here and travel
//! beside it under fixed names (`policy-oci-<n>.pub`, `policy-signers`), and the `[credentials]` and
//! `[harness]` tables stay behind (the pod has its own `ahornblatt.toml` for those).

use std::path::{Path, PathBuf};

use ahornblatt_tools::ToolPolicy;

/// The policy file's name in the pod, next to the envelope.
pub const POD_POLICY_FILE: &str = "ahornblatt.toml";
/// The file with the git signers the policy trusts.
pub const POD_SIGNERS_FILE: &str = "policy-signers";

/// The name of the n-th file with OCI public keys.
fn oci_file(index: usize) -> String {
    format!("policy-oci-{index}.pub")
}

/// The nearest `ahornblatt.toml` in the folder of `harness_file` or above it.
pub fn nearest_policy_file(harness_file: &Path) -> Option<PathBuf> {
    let folder = match harness_file.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let absolute = folder.canonicalize().ok()?;
    absolute
        .ancestors()
        .map(|dir| dir.join(POD_POLICY_FILE))
        .find(|file| file.is_file())
}

/// A tool policy with the keys it trusts, ready to be written beside an envelope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PodPolicy {
    policy: ToolPolicy,
    /// The text of every `oci_keys` file (PEM, several blocks allowed).
    oci_pems: Vec<String>,
    /// The lines of the allowed-signers file of `git_allowed_signers`.
    git_signers: Vec<String>,
}

impl PodPolicy {
    /// Reads the policy of the `ahornblatt.toml` at `file` and the key files it names (relative to
    /// it). `None` when the file sets no `[tool_packages]` rule at all: there is nothing to carry.
    /// An unreadable or invalid file, or a key file that cannot be read, is an error naming it.
    pub fn read(file: &Path) -> Result<Option<Self>, String> {
        let text = std::fs::read_to_string(file)
            .map_err(|error| format!("{}: {error}", file.display()))?;
        let policy =
            ToolPolicy::parse(&text).map_err(|error| format!("{}: {error}", file.display()))?;
        if policy == ToolPolicy::default() {
            return Ok(None);
        }
        let base = file.parent().unwrap_or(Path::new("."));
        let mut oci_pems = Vec::new();
        for key in &policy.oci_keys {
            let path = base.join(key);
            oci_pems.push(
                std::fs::read_to_string(&path)
                    .map_err(|error| format!("{}: {error}", path.display()))?,
            );
        }
        let mut git_signers = Vec::new();
        if let Some(signers) = &policy.git_allowed_signers {
            let path = base.join(signers);
            let text = std::fs::read_to_string(&path)
                .map_err(|error| format!("{}: {error}", path.display()))?;
            git_signers.extend(significant_lines(&text));
        }
        Ok(Some(Self {
            policy,
            oci_pems,
            git_signers,
        }))
    }

    /// The studio-wide trusted keys added to the policy's own (ADR-0141 decision 9: a workspace
    /// adds keys, nothing is removed): cosign PEMs and allowed-signers lines.
    pub fn with_inherited(mut self, oci_pems: &[String], git_signers: &[String]) -> Self {
        for pem in oci_pems {
            if !self.oci_pems.contains(pem) {
                self.oci_pems.push(pem.clone());
            }
        }
        for line in git_signers {
            let line = line.trim().to_owned();
            if !line.is_empty() && !self.git_signers.contains(&line) {
                self.git_signers.push(line);
            }
        }
        self
    }

    /// The files to put beside the envelope: `(name, text)`, the policy as `ahornblatt.toml` first.
    pub fn files(&self) -> Vec<(String, String)> {
        let policy = &self.policy;
        // A JSON string or array of strings is valid TOML too.
        let quoted = |value: &str| serde_json::to_string(value).unwrap_or_default();
        let list = |values: &[String]| {
            format!(
                "[{}]",
                values
                    .iter()
                    .map(|v| quoted(v))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        };
        let mut text = String::from("[tool_packages]\n");
        if let Some(values) = &policy.allowed_registries {
            text.push_str(&format!("allowed_registries = {}\n", list(values)));
        }
        if let Some(values) = &policy.allowed_git_hosts {
            text.push_str(&format!("allowed_git_hosts = {}\n", list(values)));
        }
        if policy.require_signatures {
            text.push_str("require_signatures = true\n");
        }
        if !self.oci_pems.is_empty() {
            let names: Vec<String> = (0..self.oci_pems.len()).map(oci_file).collect();
            text.push_str(&format!("oci_keys = {}\n", list(&names)));
        }
        if !self.git_signers.is_empty() {
            text.push_str(&format!(
                "git_allowed_signers = {}\n",
                quoted(POD_SIGNERS_FILE)
            ));
        }
        if let Some(values) = &policy.allowed_network_hosts {
            text.push_str(&format!("allowed_network_hosts = {}\n", list(values)));
        }
        if let Some(allowed) = policy.allow_insecure_http {
            text.push_str(&format!("allow_insecure_http = {allowed}\n"));
        }
        if let Some(bytes) = policy.max_network_response_bytes {
            text.push_str(&format!("max_network_response_bytes = {bytes}\n"));
        }
        if let Some(millis) = policy.max_network_request_timeout_ms {
            text.push_str(&format!("max_network_request_timeout_ms = {millis}\n"));
        }
        let mut files = vec![(POD_POLICY_FILE.to_owned(), text)];
        for (index, pem) in self.oci_pems.iter().enumerate() {
            files.push((oci_file(index), pem.clone()));
        }
        if !self.git_signers.is_empty() {
            files.push((
                POD_SIGNERS_FILE.to_owned(),
                format!("{}\n", self.git_signers.join("\n")),
            ));
        }
        files
    }
}

/// The lines of an allowed-signers file without blanks and comments.
fn significant_lines(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_owned)
        .collect()
}
