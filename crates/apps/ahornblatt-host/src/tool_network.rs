//! Network access of sandboxed tools (ADR-0135): resolves the grants of a spec (header values
//! from the environment) and builds the sandbox runtime that lets a tool call
//! `ahornblatt::http_request` within them. The interpreter's loader and the generated code both
//! go through here, so both sides behave the same.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use ahornblatt_sandbox::SandboxRuntime;
use ahornblatt_spec::{AgentSpec, NetworkGrantSpec};
use ahornblatt_tools::{HostHeaders, NetworkGrant, ResolvedTool};

use crate::config::Env;
use crate::env::expand_header_with;

/// Whether any tool of `spec` or its self-made tools have a network grant.
pub fn has_grants(spec: &AgentSpec) -> bool {
    spec.tools.iter().any(|tool| tool.network.is_some())
        || spec
            .tool_packages
            .iter()
            .any(|package| !package.network.is_empty())
        || spec
            .self_tools
            .as_ref()
            .is_some_and(|tools| tools.network.is_some())
}

/// Resolves one grant: methods in upper case, the limits with their defaults, the header values
/// from `env` (a missing variable is an error naming `label`, the header and the variable).
pub fn grant_of(
    label: &str,
    spec: &NetworkGrantSpec,
    env: &dyn Env,
) -> Result<NetworkGrant, String> {
    let mut headers = Vec::new();
    let mut extra_secrets = Vec::new();
    for (host, entries) in &spec.headers {
        let mut resolved = Vec::new();
        for (name, value) in entries {
            let expanded = expand_header_with(value, env)
                .map_err(|error| format!("{label}.network.headers.{host}.{name}: {error}"))?;
            // The whole value is masked through the header; the raw parts of `basic` as well.
            extra_secrets.extend(expanded.secrets);
            resolved.push((name.clone(), expanded.value));
        }
        headers.push(HostHeaders {
            pattern: host.clone(),
            headers: resolved,
        });
    }
    let defaults = NetworkGrant::default();
    Ok(NetworkGrant {
        allowed_hosts: spec.allowed_hosts.clone(),
        methods: spec
            .methods
            .iter()
            .map(|m| m.to_ascii_uppercase())
            .collect(),
        insecure_http: spec.insecure_http.clone(),
        headers,
        auth: Vec::new(),
        extra_secrets,
        max_response_bytes: spec
            .max_response_bytes
            .unwrap_or(defaults.max_response_bytes),
        request_timeout: spec
            .request_timeout_ms
            .map_or(defaults.request_timeout, Duration::from_millis),
    })
}

/// Like [`grant_of`] with the workload identities of `auth.spiffe` (ADR-0141): the same
/// semantics as `builtin_tools.fetch.auth`; without a SPIFFE Workload API socket the error names
/// `<label>.network.auth.<host>` and the missing variable, before the run.
pub async fn grant_with_auth(
    label: &str,
    spec: &NetworkGrantSpec,
    env: &dyn Env,
) -> Result<NetworkGrant, String> {
    let mut grant = grant_of(label, spec, env)?;
    for (host, auth) in &spec.auth {
        let identity =
            crate::spiffe::client_auth(env, &format!("{label}.network.auth.{host}"), auth).await?;
        grant
            .auth
            .push((host.clone(), ahornblatt_tools::GrantAuth::new(identity)));
    }
    Ok(grant)
}

/// The grants of the tools of `spec` by tool name (tools of `tool_files` are appended to
/// `tools` when the spec is loaded, so they are in here too).
pub async fn grants(
    spec: &AgentSpec,
    package_tools: &[ResolvedTool],
    env: &dyn Env,
) -> Result<BTreeMap<String, Arc<NetworkGrant>>, String> {
    let mut grants = BTreeMap::new();
    // The grants of package tools are the spec's grants narrowed to the package's declaration
    // (done when the package was resolved), under the tool's name in this spec.
    for tool in package_tools {
        if let Some(network) = &tool.network {
            let grant =
                grant_with_auth(&format!("tool_packages.{}", tool.name), network, env).await?;
            grants.insert(tool.name.clone(), Arc::new(grant));
        }
    }
    for tool in &spec.tools {
        if let Some(network) = &tool.network {
            let grant = grant_with_auth(&format!("tools.{}", tool.name), network, env).await?;
            grants.insert(tool.name.clone(), Arc::new(grant));
        }
    }
    Ok(grants)
}

/// The grant of the self-made tools and the `tools_dir` tools (`self_tools.network`).
pub fn self_made_grant(
    spec: &AgentSpec,
    env: &dyn Env,
) -> Result<Option<Arc<NetworkGrant>>, String> {
    spec.self_tools
        .as_ref()
        .and_then(|tools| tools.network.as_ref())
        .inspect(|network| debug_assert!(network.auth.is_empty(), "validation refuses it"))
        .map(|network| grant_of("self_tools", network, env).map(Arc::new))
        .transpose()
}

/// The sandbox of the tools of `spec`: with the network of its grants, or the closed sandbox when
/// the spec grants none. Without the feature `tool-network` a spec with a grant is an error.
pub async fn runtime_for(
    spec: &AgentSpec,
    package_tools: &[ResolvedTool],
    env: &dyn Env,
) -> Result<SandboxRuntime, String> {
    #[cfg(feature = "tool-network")]
    {
        let grants = grants(spec, package_tools, env).await?;
        if grants.is_empty() {
            return SandboxRuntime::new().map_err(|error| error.to_string());
        }
        SandboxRuntime::with_network(
            Default::default(),
            Arc::new(ahornblatt_http_guard::GuardedToolHttp::new()),
            grants,
        )
        .map_err(|error| error.to_string())
    }
    #[cfg(not(feature = "tool-network"))]
    {
        let _ = env;
        if spec.tools.iter().any(|tool| tool.network.is_some())
            || package_tools.iter().any(|tool| tool.network.is_some())
        {
            return Err(NO_NETWORK.into());
        }
        SandboxRuntime::new().map_err(|error| error.to_string())
    }
}

/// The sandbox of self-made and `tools_dir` tools: only the fallback grant (`self_tools.network`),
/// never the grant of a spec tool.
pub fn runtime_for_self_made(spec: &AgentSpec, env: &dyn Env) -> Result<SandboxRuntime, String> {
    #[cfg(feature = "tool-network")]
    {
        match self_made_grant(spec, env)? {
            None => SandboxRuntime::new().map_err(|error| error.to_string()),
            grant => SandboxRuntime::with_network(
                Default::default(),
                Arc::new(ahornblatt_http_guard::GuardedToolHttp::new()),
                BTreeMap::new(),
            )
            .map(|runtime| runtime.with_fallback_grant(grant))
            .map_err(|error| error.to_string()),
        }
    }
    #[cfg(not(feature = "tool-network"))]
    {
        let _ = env;
        if spec
            .self_tools
            .as_ref()
            .is_some_and(|tools| tools.network.is_some())
        {
            return Err(NO_NETWORK.into());
        }
        SandboxRuntime::new().map_err(|error| error.to_string())
    }
}

#[cfg(not(feature = "tool-network"))]
const NO_NETWORK: &str = "this build has no network for tools (feature 'tool-network')";
