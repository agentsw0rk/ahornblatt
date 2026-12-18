//! Per-task tool packages of a worker (ADR-0142 D5, stage 4, F09.15): the entries of a task spec
//! that name a repository of the envelope's `package_catalogs` are resolved here – the tag is
//! verified, the prebuilt module is checked against the digest of the signed tag message and put
//! into the per-pod cache (`ahornblatt_toolpkg::release`) – and handed to the loader as verified
//! tools. The network of every tool is its declaration ∩ the task's grant (done by the package
//! resolution) ∩ the envelope's `network.allowed_hosts`; credentials come only from the
//! envelope's `credentials`.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ahornblatt_spec::{AgentSpec, WorkerEnvelope, catalog_of, host_covered, placeholder_names};
use ahornblatt_toolpkg::AllowedSigners;
use ahornblatt_toolpkg::release::{
    ReleaseCatalog, ReleaseOrigin, ReleaseResolver, package_key, resolved_tools,
};
use ahornblatt_tools::ResolvedTool;
use serde_json::{Value, json};

use super::TaskFailure;

/// What a worker needs to provide per-task packages.
#[derive(Clone)]
pub struct Releases {
    /// Verification, download and the per-pod cache.
    pub resolver: Arc<ReleaseResolver>,
    /// The trusted keys by name (the lines of `allowed_signers`); a catalog picks its own by the
    /// names in its `signers`.
    pub signers: AllowedSigners,
    /// Time for compiling the modules of one package (the task's wall clock counts it).
    pub compile_timeout: Duration,
}

/// What the packages of one task have left behind for the audit line.
pub(super) type Origins = Arc<Mutex<Vec<ReleaseOrigin>>>;

/// The audit form of an origin: where, which commit, which module digests, who signed.
pub(super) fn origin_json(origin: &ReleaseOrigin) -> Value {
    json!({
        "git": origin.git,
        "path": origin.path,
        "tag": origin.tag,
        "commit": origin.commit,
        "modules": origin.modules,
        "signer": origin.signer,
        "cached": origin.cached,
    })
}

fn unavailable(message: impl Into<String>) -> TaskFailure {
    TaskFailure::PackageUnavailable(message.into())
}

/// Resolves the catalog entries of `spec` (and removes them from it): the verified tools to hand
/// to the loader, or why the task cannot have them. `spec` is a spec that `admit` passed.
pub(super) async fn provide(
    releases: Option<&Releases>,
    envelope: &WorkerEnvelope,
    spec: &mut AgentSpec,
    origins: &Origins,
    event: &(dyn Fn(Value) + Sync),
) -> Result<Vec<ResolvedTool>, TaskFailure> {
    let indexes: Vec<usize> = spec
        .tool_packages
        .iter()
        .enumerate()
        .filter(|(_, entry)| catalog_of(envelope, entry).is_some())
        .map(|(index, _)| index)
        .collect();
    if indexes.is_empty() {
        return Ok(Vec::new());
    }
    let Some(releases) = releases else {
        return Err(unavailable(
            "this worker has no package resolver (the envelope lists package_catalogs, but the worker was started without the trusted keys `allowed_signers` next to its envelope)",
        ));
    };
    let mut packages = BTreeMap::new();
    let mut entries = Vec::new();
    for index in &indexes {
        let entry = spec.tool_packages[*index].clone();
        // The reference was checked by `admit`; the resolver checks it again defensively.
        let catalog = catalog_of(envelope, &entry)
            .ok_or_else(|| unavailable("the package is not from a catalog of the envelope"))?;
        let (path, tag) = match (&entry.path, &entry.tag) {
            (Some(path), Some(tag)) => (path.clone(), tag.clone()),
            _ => {
                return Err(unavailable(
                    "a per-task package needs `git`, `path` and `tag`",
                ));
            }
        };
        let release = ReleaseCatalog {
            git: catalog.git.clone(),
            signers: releases.signers.named(&catalog.signers),
            packages: catalog.packages.clone(),
            module_url: catalog.module_url.clone(),
        };
        let started = std::time::Instant::now();
        let result = releases.resolver.resolve(&release, &path, &tag).await;
        match result {
            Ok(package) => {
                event(json!({
                    "event": "worker_package", "step": "resolved",
                    "git": release.git, "path": path, "tag": tag,
                    "commit": package.origin.commit, "signer": package.origin.signer,
                    "cached": package.origin.cached,
                    "millis": started.elapsed().as_millis() as u64,
                }));
                origins
                    .lock()
                    .expect("origins")
                    .push(package.origin.clone());
                let key = package_key(&entry)
                    .ok_or_else(|| unavailable("the package entry has no source"))?;
                packages.insert(key, package.package.clone());
                entries.push(entry);
            }
            Err(error) => {
                event(json!({
                    "event": "worker_package", "step": "refused",
                    "git": release.git, "path": path, "tag": tag,
                    "reason": error.0,
                }));
                return Err(unavailable(error.0));
            }
        }
    }
    // The tools come out as for locked packages: selection, renaming, config, network declared
    // ∩ grant. The sub-spec has only the catalog entries; the rest of the spec decides the names
    // that are taken.
    let mut sub = spec.clone();
    sub.tool_packages = entries;
    let mut tools =
        resolved_tools(&sub, &packages).map_err(|error| unavailable(error.to_string()))?;
    for tool in &mut tools {
        within_envelope(envelope, tool).map_err(unavailable)?;
    }
    // The entries leave the spec: the loader's own resolution is `--locked` and would not know
    // them; the tools are handed over verified.
    let mut index = 0;
    spec.tool_packages.retain(|_| {
        let keep = !indexes.contains(&index);
        index += 1;
        keep
    });
    Ok(tools)
}

/// The network of a tool inside the envelope: hosts beyond `network.allowed_hosts` are dropped
/// (and a tool left without any host is refused), and a header may only use credentials the
/// envelope names.
fn within_envelope(envelope: &WorkerEnvelope, tool: &mut ResolvedTool) -> Result<(), String> {
    let Some(grant) = &mut tool.network else {
        return Ok(());
    };
    let ceiling = &envelope.network.allowed_hosts;
    grant
        .allowed_hosts
        .retain(|host| host_covered(ceiling, host));
    if grant.allowed_hosts.is_empty() {
        return Err(format!(
            "tool '{}': none of its network hosts is inside the envelope's network.allowed_hosts",
            tool.name
        ));
    }
    let kept = grant.allowed_hosts.clone();
    grant.headers.retain(|host, _| kept.contains(host));
    grant.auth.retain(|host, _| kept.contains(host));
    grant.insecure_http.retain(|entry| {
        let host = entry
            .rsplit_once(':')
            .map_or(entry.as_str(), |(host, _)| host);
        kept.iter().any(|allowed| allowed == host)
    });
    for headers in grant.headers.values() {
        for value in headers.values() {
            for name in placeholder_names(value) {
                if !envelope
                    .credentials
                    .iter()
                    .any(|credential| credential == name)
                {
                    return Err(format!(
                        "tool '{}': a header uses ${{{name}}}, which is not one of the envelope's credentials",
                        tool.name
                    ));
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ahornblatt_spec::NetworkGrantSpec;
    use ahornblatt_tools::ToolArtifact;

    fn tool(grant: NetworkGrantSpec) -> ResolvedTool {
        ResolvedTool {
            name: "lookup".into(),
            description: String::new(),
            args: json!({}),
            artifact: ToolArtifact {
                name: "lookup".into(),
                hash: String::new(),
                bytes: Vec::new(),
            },
            limits: Default::default(),
            network: Some(grant),
            warnings: Vec::new(),
            config: None,
        }
    }

    fn envelope(hosts: &[&str], credentials: &[&str]) -> WorkerEnvelope {
        let mut envelope = WorkerEnvelope::default();
        envelope.network.allowed_hosts = hosts.iter().map(|h| (*h).to_owned()).collect();
        envelope.credentials = credentials.iter().map(|c| (*c).to_owned()).collect();
        envelope
    }

    fn grant(hosts: &[&str], header: Option<(&str, &str)>) -> NetworkGrantSpec {
        let mut grant: NetworkGrantSpec =
            serde_json::from_value(json!({ "allowed_hosts": hosts })).unwrap();
        if let Some((host, value)) = header {
            grant.headers.insert(
                host.to_owned(),
                BTreeMap::from([("Authorization".to_owned(), value.to_owned())]),
            );
        }
        grant
    }

    #[test]
    fn the_network_of_a_tool_is_cut_to_the_envelope_ceiling() {
        let envelope = envelope(&["*.atlassian.net", "api.example.com"], &[]);
        let mut tool = tool(grant(
            &["acme.atlassian.net", "evil.example", "api.example.com"],
            None,
        ));

        within_envelope(&envelope, &mut tool).unwrap();

        assert_eq!(
            tool.network.unwrap().allowed_hosts,
            ["acme.atlassian.net", "api.example.com"]
        );
    }

    #[test]
    fn a_tool_with_no_host_inside_the_ceiling_is_refused() {
        let envelope = envelope(&["api.example.com"], &[]);
        let mut tool = tool(grant(&["evil.example"], None));

        let error = within_envelope(&envelope, &mut tool).unwrap_err();

        assert!(error.contains("network.allowed_hosts"), "{error}");
    }

    #[test]
    fn headers_of_dropped_hosts_go_with_them_and_credentials_must_be_the_envelopes() {
        let ok = envelope(&["a.example"], &["TOKEN"]);
        let mut cut = tool(grant(&["a.example", "b.example"], None));
        cut.network
            .as_mut()
            .unwrap()
            .headers
            .insert("b.example".into(), BTreeMap::new());
        within_envelope(&ok, &mut cut).unwrap();
        assert!(cut.network.unwrap().headers.is_empty());

        let mut uses = tool(grant(
            &["a.example"],
            Some(("a.example", "Bearer ${TOKEN}")),
        ));
        within_envelope(&ok, &mut uses).unwrap();

        let mut other = tool(grant(
            &["a.example"],
            Some(("a.example", "Bearer ${SECRET}")),
        ));
        let error = within_envelope(&ok, &mut other).unwrap_err();
        assert!(error.contains("SECRET"), "{error}");
    }
}
