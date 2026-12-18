//! The prepared agent tree (ADR-0115) lives in `ahornblatt-agent-tree`, shared with `ahornblatt-tools`
//! (ADR-0118); this module re-exports it and reads trees with the checks only the host can make:
//! the built-in model providers and the local skill directories.

pub use ahornblatt_agent_tree::{
    APP_TOOL_CACHE, AgentNode, AgentTree, Child, ReadErrors, ReadOptions, Resolution,
    ResolveOptions, ResolvedSkill, check_network_policy, load_network_policy,
};

/// The read options of the host: every check, with the providers of [`crate::providers::BUILTIN`].
pub fn read_options() -> ReadOptions {
    ReadOptions {
        providers: Some(
            crate::providers::BUILTIN
                .iter()
                .map(|name| (*name).to_owned())
                .collect(),
        ),
        skill_dirs: true,
        harness_links: None,
    }
}

/// Reads the spec `file` and its local sub-agents ([`AgentTree::read`] with [`read_options`]).
pub fn read(file: &std::path::Path) -> Result<AgentTree, ReadErrors> {
    AgentTree::read(file, &read_options())
}

/// Like [`read`], with the `harness:<name>` references resolved against the workspace of the
/// harness file `links` come from (ADR-0128 H13).
pub fn read_in_workspace(
    file: &std::path::Path,
    links: ahornblatt_agent_tree::HarnessLinks,
) -> Result<AgentTree, ReadErrors> {
    let options = ReadOptions {
        harness_links: Some(links),
        ..read_options()
    };
    AgentTree::read(file, &options)
}

/// The `worker_spec` entries of `tree` (read from `file` without links) checked against the
/// envelopes of the workspace `file` lies in (ADR-0142 stage 5): lines `<file>:<pointer>: <message>`.
/// Empty outside a workspace, where no worker is known; `spec validate` calls it.
pub fn check_worker_specs_in_workspace(
    file: &std::path::Path,
    tree: &AgentTree,
) -> Result<Vec<String>, String> {
    Ok(
        match ahornblatt_agent_tree::HarnessLinks::for_local_run(file)? {
            Some(links) => ahornblatt_agent_tree::check_worker_specs(tree, &links),
            None => Vec::new(),
        },
    )
}

/// Like [`read`] for a local run (`spec run`, `serve`, `chat`, the studio's Run): when the spec
/// lies in a workspace (a harness file below its root) a `harness:<name>` reference is read as a
/// local sub-agent of the target's root spec, see [`AgentTree::notes`] (ADR-0128 H13, local runs).
/// Outside a workspace it is [`read`].
pub fn read_for_run(file: &std::path::Path) -> Result<AgentTree, ReadErrors> {
    let links =
        ahornblatt_agent_tree::HarnessLinks::for_local_run(file).map_err(|message| ReadErrors {
            errors: vec![message],
            warnings: Vec::new(),
        })?;
    match links {
        Some(links) => read_in_workspace(file, links),
        None => read(file),
    }
}

/// Fails for a tree that still has `harness:<name>` references: a spec outside a workspace
/// cannot reach another harness (`spec generate`, `run`, `serve`).
pub fn refuse_harness_references(tree: &AgentTree) -> Result<(), String> {
    let refused = tree.unresolved_harness_references();
    if refused.is_empty() {
        Ok(())
    } else {
        Err(refused.join("\n"))
    }
}

/// Like [`read`] for a root in memory ([`AgentTree::read_spec`] with [`read_options`]).
pub fn read_spec(
    spec: ahornblatt_spec::AgentSpec,
    base_dir: &std::path::Path,
) -> Result<AgentTree, ReadErrors> {
    AgentTree::read_spec(spec, base_dir, &read_options())
}
