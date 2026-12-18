//! The `approval` section: tools that need a person's approval before every call (ADR-0149).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Tools that need an approval (ADR-0149).
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ApprovalSpec {
    /// Tool names or `*` patterns (`jira_*`).
    #[serde(default)]
    pub tools: Vec<String>,
}

/// Does `pattern` match the tool name `name`? `*` matches any run of characters, also none;
/// everything else must be equal (ADR-0149 D2).
pub fn approval_matches(pattern: &str, name: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return pattern == name;
    }
    let (first, last) = (parts[0], parts[parts.len() - 1]);
    if name.len() < first.len() + last.len() || !name.starts_with(first) || !name.ends_with(last) {
        return false;
    }
    let mut rest = &name[first.len()..name.len() - last.len()];
    for part in &parts[1..parts.len() - 1] {
        match rest.find(part) {
            Some(at) => rest = &rest[at + part.len()..],
            None => return false,
        }
    }
    true
}

/// Is `name` matched by one of `patterns`?
pub fn approval_listed(patterns: &[String], name: &str) -> bool {
    patterns
        .iter()
        .any(|pattern| approval_matches(pattern, name))
}
