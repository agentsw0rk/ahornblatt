//! The type check of `harness:<name>` entries against the target's root spec (ADR-0128, note
//! "H13 type check"). The rule for the types a flow step declares is the one of local
//! sub-agents (ADR-0101, `check_sub_agent_types`), so a spec that runs locally agrees with
//! validation; only the target's root spec is read, never its sub-agents (no loop through
//! harnesses).

use std::collections::BTreeMap;

use ahornblatt_spec::{AgentSpec, AgentSpecExt, ValidationErrorKind};

use crate::{HarnessLinks, read_spec};

/// How bad a finding is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypeSeverity {
    /// The call fails or the types contradict each other.
    Error,
    /// The call works, but probably not as meant.
    Warning,
}

/// A finding at the entry `/agent_tools/<tool>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HarnessTypeProblem {
    /// Error or warning.
    pub severity: TypeSeverity,
    /// The entry of `agent_tools`.
    pub tool: String,
    /// Readable message naming both types.
    pub message: String,
}

/// Checks every `harness:<name>` entry of `spec` against the target's root spec: what the
/// flow steps (`agent`, `for_each` with an agent body) declare for the entry must be the
/// target's input and output type. A target that cannot be found or read is not reported here
/// (the reference and the target are validated on their own).
pub fn check_harness_types(spec: &AgentSpec, links: &HarnessLinks) -> Vec<HarnessTypeProblem> {
    let mut problems = Vec::new();
    for (tool, entry) in &spec.agent_tools {
        // A worker has no root spec of its own: the entry ships a spec and takes text.
        if entry.worker_spec.is_some() {
            continue;
        }
        let Some(Ok(harness)) = entry
            .url
            .as_deref()
            .and_then(ahornblatt_spec::parse_harness_reference)
        else {
            continue;
        };
        let Ok(file) = links.root_spec(harness) else {
            continue;
        };
        let Ok(target) = read_spec(&file) else {
            continue;
        };
        let name = format!("harness:{harness} ({})", links.relative(&file));
        if target.input != "string" {
            problems.push(HarnessTypeProblem {
                severity: TypeSeverity::Warning,
                tool: tool.clone(),
                message: format!(
                    "{name} has the input type '{}': over A2A the calling model sends it as JSON text in `request`, not as typed arguments",
                    target.input
                ),
            });
        }
        let signature =
            BTreeMap::from([(tool.clone(), (target.input.clone(), target.output.clone()))]);
        let mut reported = Vec::new();
        for error in spec.check_sub_agent_types(&signature) {
            reported.push(error.path.clone());
            if let ValidationErrorKind::SubAgentTypeMismatch {
                field,
                declared,
                actual,
                ..
            } = &error.kind
            {
                let node = error.path.rsplit_once('/').map_or("", |(node, _)| node);
                problems.push(HarnessTypeProblem {
                    severity: TypeSeverity::Error,
                    tool: tool.clone(),
                    message: format!(
                        "{name} has the {field} type '{actual}', but the node at {node} declares '{declared}'"
                    ),
                });
            }
        }
        // An A2A call carries text: a flow step that passes or receives a typed value would
        // fail when deployed, although it runs locally. Whatever is reported above is not
        // repeated.
        let text = BTreeMap::from([(tool.clone(), ("string".to_owned(), "string".to_owned()))]);
        for error in spec.check_sub_agent_types(&text) {
            if reported.contains(&error.path) {
                continue;
            }
            if let ValidationErrorKind::SubAgentTypeMismatch {
                field, declared, ..
            } = &error.kind
            {
                let node = error.path.rsplit_once('/').map_or("", |(node, _)| node);
                problems.push(HarnessTypeProblem {
                    severity: TypeSeverity::Error,
                    tool: tool.clone(),
                    message: format!(
                        "{name}: an A2A call carries text only, but the node at {node} declares the {field} type '{declared}'; declare 'string'"
                    ),
                });
            }
        }
    }
    problems
}
