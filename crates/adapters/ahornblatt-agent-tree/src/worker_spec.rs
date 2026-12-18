//! `worker_spec` on a `harness:` entry of `agent_tools` (ADR-0142 stage 5): the caller's tree
//! owns a spec file that every call sends to a worker. This module reads that file and checks it
//! against the envelope of the target (`ahornblatt_spec::admit`), so a spec outside the envelope
//! is found when the tree is read, not when the worker refuses the task.

use std::path::{Component, Path, PathBuf};

use ahornblatt_spec::{AgentSpec, AgentSpecExt, AgentToolSpec, escape_pointer_token};
use serde_json::Value;

use crate::{AgentTree, HarnessLinks, worker_source};

/// The spec file of a `worker_spec` entry: where it is and what it says as written.
pub(crate) struct Loaded {
    pub file: PathBuf,
    pub document: Value,
}

/// Reads the spec `relative` (to the folder of `node_file`). It must lie below that folder and be
/// self-contained: the worker gets the document alone, no neighbouring files.
pub(crate) fn load(node_file: &Path, relative: &str) -> Result<Loaded, String> {
    let path = Path::new(relative);
    if path.is_absolute()
        || path
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
    {
        return Err(format!(
            "worker spec outside the agent's directory: {relative}"
        ));
    }
    let file = node_file.parent().unwrap_or(Path::new(".")).join(path);
    let text = std::fs::read_to_string(&file)
        .map_err(|error| format!("{}: not readable: {error}", file.display()))?;
    let document: Value = serde_json::from_str(&text)
        .map_err(|error| format!("{}: not JSON: {error}", file.display()))?;
    for key in ["tool_files", "definition_file"] {
        if document.get(key).is_some() {
            return Err(format!(
                "{relative}: a worker spec must be self-contained, but it names `{key}`; write the content into the spec"
            ));
        }
    }
    AgentSpec::from_json(&document.to_string())
        .map_err(|error| format!("{relative}: not a valid spec: {error}"))?;
    Ok(Loaded { file, document })
}

/// Checks the spec `document` of the entry `tool` against the envelope of its target. Returns
/// `(pointer below the entry, message)` per problem; `base` is the pointer of the entry.
pub(crate) fn check(
    links: &HarnessLinks,
    tool: &AgentToolSpec,
    document: &Value,
    base: &str,
) -> Vec<(String, String)> {
    let at = |field: &str| format!("{base}/{field}");
    let name = tool
        .url
        .as_deref()
        .and_then(ahornblatt_spec::parse_harness_reference)
        .and_then(Result::ok)
        .unwrap_or_default();
    let Some((file, harness)) = links
        .harnesses()
        .iter()
        .find(|(_, harness)| harness.name == name)
    else {
        return vec![(at("url"), format!("unknown harness '{name}'"))];
    };
    if !harness.is_worker() {
        return vec![(
            at("worker_spec"),
            format!(
                "'{name}' is not a worker harness (`mode` is not \"worker\"): `worker_spec` sends a spec to a worker; drop it to call the agent as it is"
            ),
        )];
    }
    let source = match worker_source(file, harness, links) {
        Ok(source) => source,
        Err(message) => return vec![(at("worker_spec"), message)],
    };
    let names: Vec<&str> = source
        .members
        .iter()
        .map(|member| member.name.as_str())
        .collect();
    let member = match (&tool.envelope, source.members.as_slice()) {
        (Some(wanted), members) => match members.iter().find(|member| member.name == *wanted) {
            Some(member) => member,
            None => {
                return vec![(
                    at("envelope"),
                    format!(
                        "'{wanted}' is not an envelope of '{name}' (it serves: {})",
                        names.join(", ")
                    ),
                )];
            }
        },
        (None, [only]) => only,
        (None, _) => {
            return vec![(
                at("envelope"),
                format!(
                    "'{name}' serves several envelopes ({}): name one with `envelope`",
                    names.join(", ")
                ),
            )];
        }
    };
    let Ok(spec) = AgentSpec::from_json(&document.to_string()) else {
        return Vec::new();
    };
    match ahornblatt_spec::admit(&member.envelope, &spec) {
        Ok(_) => Vec::new(),
        Err(violations) => violations
            .into_iter()
            .map(|violation| {
                (
                    format!("{}{}", at("worker_spec"), violation.pointer),
                    format!(
                        "outside the envelope '{}': {}",
                        member.name, violation.message
                    ),
                )
            })
            .collect(),
    }
}

/// The `worker_spec` entries of every node of `tree` checked against the harnesses of the
/// workspace in `links`, as lines `<file>:<pointer>: <message>`. For a program that read the tree
/// without links (`spec validate`); a read with links does the same while reading.
pub fn check_worker_specs(tree: &AgentTree, links: &HarnessLinks) -> Vec<String> {
    let mut lines = Vec::new();
    for node in tree.nodes() {
        for (name, tool) in &node.spec().agent_tools {
            let Some(relative) = &tool.worker_spec else {
                continue;
            };
            if tool
                .url
                .as_deref()
                .is_none_or(|url| !url.starts_with(ahornblatt_spec::HARNESS_REFERENCE_PREFIX))
            {
                continue;
            }
            let base = format!("/agent_tools/{}", escape_pointer_token(name));
            let file = node.file().display();
            match load(node.file(), relative) {
                Err(message) => lines.push(format!("{file}:{base}/worker_spec: {message}")),
                Ok(loaded) => {
                    for (pointer, message) in check(links, tool, &loaded.document, &base) {
                        lines.push(format!("{file}:{pointer}: {message}"));
                    }
                }
            }
        }
    }
    lines
}
