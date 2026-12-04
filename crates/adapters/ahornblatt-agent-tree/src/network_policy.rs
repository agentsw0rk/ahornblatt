//! The network bound of the tool policy (ADR-0135) applied to the grants of a spec: the policy
//! file is found like the one for tool packages (`AHORNBLATT_TOOL_POLICY`, else `ahornblatt.toml`
//! next to the spec); the rules themselves are `ToolPolicy::check_network`.

use std::path::Path;

use ahornblatt_config::RegistryConfig;
use ahornblatt_spec::AgentSpec;
use ahornblatt_tools::{NetworkRequest, ToolPolicy};

/// The name of the policy file next to a spec.
const POLICY_FILE: &str = "ahornblatt.toml";

/// The tool policy of the spec `file` (in the working directory without a spec): the file
/// `AHORNBLATT_TOOL_POLICY` names, else `ahornblatt.toml` next to the spec. No file: no policy.
/// A named file that cannot be read or is invalid is an error.
pub fn load_policy(
    file: Option<&Path>,
    config: &RegistryConfig,
) -> Result<Option<ToolPolicy>, String> {
    let path = match &config.tool_policy {
        Some(path) => path.clone(),
        None => {
            let dir = file.and_then(Path::parent).unwrap_or(Path::new("."));
            let path = dir.join(POLICY_FILE);
            if !path.is_file() {
                return Ok(None);
            }
            path
        }
    };
    let text =
        std::fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    ToolPolicy::parse(&text)
        .map(Some)
        .map_err(|error| format!("{}: {error}", path.display()))
}

/// The grants of `spec` (`tools[].network`, `self_tools.network`) that the policy does not
/// allow: JSON pointer and text of each violation.
pub fn check_spec(spec: &AgentSpec, policy: &ToolPolicy) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let grants = spec
        .tools
        .iter()
        .enumerate()
        .filter_map(|(index, tool)| {
            tool.network
                .as_ref()
                .map(|grant| (format!("/tools/{index}/network"), grant))
        })
        .chain(
            spec.tool_packages
                .iter()
                .enumerate()
                .flat_map(|(index, package)| {
                    package.network.iter().map(move |(tool, grant)| {
                        (
                            format!(
                                "/tool_packages/{index}/network/{}",
                                ahornblatt_spec::escape_pointer_token(tool)
                            ),
                            grant,
                        )
                    })
                }),
        )
        .chain(spec.self_tools.iter().filter_map(|tools| {
            tools
                .network
                .as_ref()
                .map(|grant| ("/self_tools/network".to_owned(), grant))
        }));
    for (pointer, grant) in grants {
        let request = NetworkRequest {
            allowed_hosts: &grant.allowed_hosts,
            insecure_http: &grant.insecure_http,
            max_response_bytes: grant.max_response_bytes,
            request_timeout_ms: grant.request_timeout_ms,
        };
        for (pointer, violation) in policy.check_network(&pointer, &request) {
            found.push((pointer, violation.to_string()));
        }
    }
    found
}
