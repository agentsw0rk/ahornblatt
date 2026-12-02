//! `"url": "harness:<name>"` in `agent_tools` (ADR-0128 H13): the reference to another harness
//! of the workspace and the one function that resolves it to the target's address and SPIFFE ID,
//! shared by the CLI, the host's project generation, the deployment and the studio.

use std::path::{Path, PathBuf};

use ahornblatt_spec::{ClusterIdentity, DEFAULT_MTLS_PORT, Harness};

use crate::harness_config;

/// Folders that never hold a workspace's harness files: generated projects, dependencies, VCS.
const SKIPPED_DIRS: &[&str] = &["build", "node_modules", "target"];

/// What `harness:<name>` stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HarnessLink {
    /// `https://<cluster name>.<namespace>.svc:<mTLS port>` of the target.
    pub url: String,
    /// The target's SPIFFE ID path `/ns/<namespace>/sa/<cluster name>` (the service account is
    /// named like the agent). The trust domain is the caller's own; the runtime adds it from its
    /// own SVID (`auth.spiffe.id_path`).
    pub spiffe_path: String,
}

/// The harnesses of a workspace as seen from one of them, the caller.
#[derive(Debug, Clone)]
pub struct HarnessLinks {
    root: PathBuf,
    caller: String,
    name_prefix: Option<String>,
    harnesses: Vec<(PathBuf, Harness)>,
    local: bool,
}

impl HarnessLinks {
    /// The links as seen from the harness `file`: the workspace is the folder of the nearest
    /// `ahornblatt.toml` (else the top of the git checkout, else the file's folder), `name_prefix`
    /// comes from its `[harness]` section.
    pub fn for_harness_file(file: &Path) -> Result<Self, String> {
        let json = std::fs::read_to_string(file)
            .map_err(|error| format!("{}: {error}", file.display()))?;
        let caller = Harness::parse_named(&file.display().to_string(), &json)?;
        let config = harness_config(file)?;
        let root = workspace_root(file, config.root);
        Self::in_workspace(&root, config.name_prefix, &caller.name)
    }

    /// The links of the harness named `caller` in the workspace folder `root`: every
    /// `*.harness.json` below it (not in hidden folders, `build`, `node_modules`, `target`) that
    /// parses is a possible target.
    pub fn in_workspace(
        root: &Path,
        name_prefix: Option<String>,
        caller: &str,
    ) -> Result<Self, String> {
        let mut harnesses = Vec::new();
        collect(root, &mut harnesses)?;
        Ok(Self {
            root: root.to_owned(),
            caller: caller.to_owned(),
            name_prefix,
            harnesses,
            local: false,
        })
    }

    /// The links for a local run (`spec run`, `serve`, the studio's Run) of the spec `file`:
    /// the workspace is found like [`for_harness_file`](Self::for_harness_file) does, from the
    /// spec's folder. `harness:<name>` then stands for the target's root spec as a local
    /// sub-agent (ADR-0128 H13, local runs). `None` when no harness file lies in the workspace:
    /// the spec is outside a workspace.
    pub fn for_local_run(file: &Path) -> Result<Option<Self>, String> {
        let config = harness_config(file)?;
        let root = workspace_root(file, config.root);
        let mut links = Self::in_workspace(&root, config.name_prefix, "")?;
        links.local = true;
        Ok((!links.harnesses.is_empty()).then_some(links))
    }

    /// Whether references are run locally (see [`for_local_run`](Self::for_local_run)).
    pub fn is_local(&self) -> bool {
        self.local
    }

    /// The root spec file of the harness `target` (the harness file's folder joined with its
    /// `spec`); unknown and ambiguous names are errors like in [`resolve`](Self::resolve).
    pub fn root_spec(&self, target: &str) -> Result<PathBuf, String> {
        let (file, harness) = self.lookup(target)?;
        Ok(file.parent().unwrap_or(Path::new(".")).join(&harness.spec))
    }

    /// Like [`resolve`](Self::resolve) for the spec file `spec_file` instead of a named caller:
    /// `target` must not be a harness whose root spec is that file (the spec would call
    /// itself). For validating a spec that may belong to no harness, or to several.
    pub fn resolve_from_spec(&self, target: &str, spec_file: &Path) -> Result<HarnessLink, String> {
        let canonical = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_owned());
        let spec_file = canonical(spec_file);
        let rooted = self.harnesses.iter().any(|(file, harness)| {
            harness.name == target
                && canonical(&file.parent().unwrap_or(Path::new(".")).join(&harness.spec))
                    == spec_file
        });
        if rooted {
            return Err(format!(
                "harness '{target}' calls itself: `harness:{target}` must name another harness"
            ));
        }
        self.resolve(target)
    }

    /// Every harness of the workspace with its file, sorted by path.
    pub fn harnesses(&self) -> &[(PathBuf, Harness)] {
        &self.harnesses
    }

    /// The workspace folder the harnesses were collected from.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// `file` relative to the workspace folder, `/`-separated (the file name alone if it is not
    /// below it): the harness path of the owner annotation (ADR-0128 H12).
    pub fn relative(&self, file: &Path) -> String {
        let canonical = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_owned());
        let below = canonical(file)
            .strip_prefix(canonical(&self.root))
            .ok()
            .map(Path::to_path_buf);
        let path = below.unwrap_or_else(|| file.file_name().map(PathBuf::from).unwrap_or_default());
        path.components()
            .map(|part| part.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/")
    }

    /// The name and namespace in the cluster of `harness` (ADR-0128 H12), with the workspace's
    /// `name_prefix`.
    pub fn identity_of(&self, harness: &Harness) -> Result<ClusterIdentity, String> {
        harness.cluster_identity(self.name_prefix.as_deref())
    }

    /// The address and SPIFFE ID path of the harness `target`.
    pub fn resolve(&self, target: &str) -> Result<HarnessLink, String> {
        let (file, harness) = self.lookup(target)?;
        let ClusterIdentity { name, namespace } = self
            .identity_of(harness)
            .map_err(|message| format!("{}: {message}", file.display()))?;
        Ok(HarnessLink {
            url: format!("https://{name}.{namespace}.svc:{DEFAULT_MTLS_PORT}"),
            spiffe_path: format!("/ns/{namespace}/sa/{name}"),
        })
    }

    /// The name and namespace in the cluster of the harness `target` (same checks as
    /// [`resolve`](Self::resolve)).
    pub fn resolve_identity(&self, target: &str) -> Result<ClusterIdentity, String> {
        let (file, harness) = self.lookup(target)?;
        self.identity_of(harness)
            .map_err(|message| format!("{}: {message}", file.display()))
    }

    fn lookup(&self, target: &str) -> Result<(&Path, &Harness), String> {
        if target == self.caller {
            return Err(format!(
                "harness '{target}' calls itself: `harness:{target}` must name another harness"
            ));
        }
        let mut found = self.harnesses.iter().filter(|(_, h)| h.name == target);
        let Some((file, harness)) = found.next() else {
            let mut names: Vec<&str> = self
                .harnesses
                .iter()
                .map(|(_, h)| h.name.as_str())
                .collect();
            names.sort_unstable();
            names.dedup();
            return Err(format!(
                "unknown harness '{target}': no `*.harness.json` of the workspace has this name (known: {})",
                if names.is_empty() {
                    "none".to_owned()
                } else {
                    names.join(", ")
                }
            ));
        };
        if let Some((other, _)) = found.next() {
            return Err(format!(
                "harness name '{target}' is ambiguous: two files have it ({} and {})",
                file.display(),
                other.display()
            ));
        }
        Ok((file, harness))
    }
}

/// The distinct harnesses the agent tree of the root spec `spec_file` calls with
/// `"url": "harness:<name>"` (the root and every local sub-agent), sorted: the targets of the
/// automatic call grants (ADR-0128 H13). The tree is read without links, so the references are
/// what the files say.
pub fn harness_references(spec_file: &Path) -> Result<Vec<String>, String> {
    let tree = crate::AgentTree::read(spec_file, &crate::ReadOptions::default())
        .map_err(|errors| errors.to_string())?;
    let mut names: Vec<String> = tree
        .nodes()
        .iter()
        .flat_map(|node| node.children())
        .filter_map(|child| match child {
            crate::Child::Harness { harness, .. } => Some(harness.clone()),
            _ => None,
        })
        .collect();
    names.sort_unstable();
    names.dedup();
    Ok(names)
}

/// Puts the resolved link into the entry: the address, and `auth.spiffe` expecting the target –
/// an explicit `id` is kept if its path is the target's, else `id_path` is set (the runtime adds
/// its own trust domain). A given `id` of another workload is an error.
pub(crate) fn apply(
    tool: &mut ahornblatt_spec::AgentToolSpec,
    link: &HarnessLink,
) -> Result<(), String> {
    if let Some(id) = tool
        .auth
        .as_ref()
        .and_then(|auth| auth.spiffe.id.as_deref())
    {
        let path = id
            .strip_prefix("spiffe://")
            .and_then(|rest| rest.split_once('/'))
            .map(|(_, path)| format!("/{path}"));
        if path.as_deref() != Some(link.spiffe_path.as_str()) {
            return Err(format!(
                "'{id}' is not the ID of the target; the harness is {}",
                link.spiffe_path
            ));
        }
    } else {
        tool.auth = Some(ahornblatt_spec::AuthSpec {
            spiffe: ahornblatt_spec::SpiffeAuthSpec {
                mode: None,
                id: None,
                ids: Vec::new(),
                trust_domain: None,
                id_path: Some(link.spiffe_path.clone()),
                audience: None,
            },
        });
    }
    tool.url = Some(link.url.clone());
    Ok(())
}

fn collect(dir: &Path, out: &mut Vec<(PathBuf, Harness)>) -> Result<(), String> {
    let fail = |error: std::io::Error| format!("{}: {error}", dir.display());
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .map_err(fail)?
        .collect::<Result<_, _>>()
        .map_err(fail)?;
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if !name.starts_with('.') && !SKIPPED_DIRS.contains(&name.as_str()) {
                collect(&path, out)?;
            }
        } else if name.ends_with(".harness.json")
            && let Ok(json) = std::fs::read_to_string(&path)
            && let Ok(harness) = Harness::parse(&json)
        {
            out.push((path, harness));
        }
    }
    Ok(())
}

/// The workspace root of a harness file: the folder of the nearest `ahornblatt.toml`
/// (`config_root`), else the top of the git checkout the file lies in, else the file's folder.
pub fn workspace_root(file: &Path, config_root: Option<PathBuf>) -> PathBuf {
    let folder = match file.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    };
    config_root
        .or_else(|| {
            let absolute = folder.canonicalize().ok()?;
            absolute
                .ancestors()
                .find(|dir| dir.join(".git").exists())
                .map(Path::to_path_buf)
        })
        .unwrap_or(folder)
}
