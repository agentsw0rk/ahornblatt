//! The environment variables a spec names itself (ADR-0110 addendum): `${NAME}` placeholders in the
//! headers of MCP servers and sub-agents, and the variables `builtin_tools.command.env` hands to
//! programs. Besides ahornblatt's own variables these are the ones a credential source may supply.

use std::collections::BTreeSet;

use crate::AgentSpec;

/// The names of the `${NAME}` placeholders in `value`, in order (an unterminated `${` is ignored:
/// resolving it is an error elsewhere).
pub fn placeholder_names(value: &str) -> Vec<&str> {
    let mut names = Vec::new();
    let mut rest = value;
    while let Some(start) = rest.find("${") {
        let Some(end) = rest[start..].find('}') else {
            break;
        };
        names.push(&rest[start + 2..start + end]);
        rest = &rest[start + end + 1..];
    }
    names
}

impl AgentSpec {
    /// The environment variables this spec (not its sub-agents' specs) names itself: placeholders
    /// in `mcp_servers.*.headers` and `agent_tools.*.headers`, and the names in
    /// `builtin_tools.command.env`.
    pub fn external_variables(&self) -> BTreeSet<String> {
        let mut names = BTreeSet::new();
        let headers = self
            .mcp_servers
            .values()
            .flat_map(|server| server.headers.values())
            .chain(
                self.agent_tools
                    .values()
                    .flat_map(|tool| tool.headers.values()),
            );
        for value in headers {
            names.extend(placeholder_names(value).into_iter().map(str::to_owned));
        }
        let fetch_headers = self
            .builtin_tools
            .as_ref()
            .and_then(|tools| tools.fetch.as_ref())
            .into_iter()
            .flat_map(|fetch| fetch.headers.values().flat_map(|headers| headers.values()));
        for value in fetch_headers {
            names.extend(placeholder_names(value).into_iter().map(str::to_owned));
        }
        if let Some(command) = self
            .builtin_tools
            .as_ref()
            .and_then(|tools| tools.command.as_ref())
        {
            names.extend(command.env.iter().flatten().cloned());
        }
        names
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn spec(extra: serde_json::Value) -> AgentSpec {
        let mut doc = json!({
            "spec_version": 1,
            "name": "t",
            "model": { "provider": "p", "id": "m" },
            "system_prompt": "s",
            "graph": { "nodes": [], "edges": [] }
        });
        doc.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        AgentSpec::parse(&doc.to_string()).unwrap()
    }

    fn names(spec: &AgentSpec) -> Vec<String> {
        spec.external_variables().into_iter().collect()
    }

    #[test]
    fn placeholders_in_mcp_headers_are_variables_of_the_spec() {
        let spec = spec(json!({ "mcp_servers": { "miro": {
            "url": "https://mcp.miro.com/",
            "headers": { "Authorization": "Bearer ${MIRO_TOKEN}", "X-Plain": "x", "X-Two": "${A}-${B}" },
            "tools": ["board_list"]
        } } }));
        assert_eq!(names(&spec), ["A", "B", "MIRO_TOKEN"]);
    }

    #[test]
    fn placeholders_in_sub_agent_headers_are_variables_of_the_spec() {
        let spec = spec(json!({ "agent_tools": { "helper": {
            "url": "https://helper.example.com/",
            "headers": { "Authorization": "Bearer ${HELPER_TOKEN}" }
        } } }));
        assert_eq!(names(&spec), ["HELPER_TOKEN"]);
    }

    #[test]
    fn the_names_in_the_command_env_are_variables_of_the_spec() {
        let spec = spec(json!({ "builtin_tools": {
            "root": ".",
            "tools": ["run_command"],
            "command": { "allowed": ["gh"], "env": ["GH_TOKEN", "PATH"] }
        } }));
        assert_eq!(names(&spec), ["GH_TOKEN", "PATH"]);
    }

    #[test]
    fn placeholders_in_the_fetch_headers_are_variables_of_the_spec() {
        let spec = spec(json!({ "builtin_tools": {
            "tools": ["fetch"],
            "fetch": {
                "allowed_hosts": ["api.miro.com"],
                "headers": { "api.miro.com": { "Authorization": "Bearer ${MIRO_TOKEN}", "X-Plain": "x" } }
            }
        } }));
        assert_eq!(names(&spec), ["MIRO_TOKEN"]);
    }

    #[test]
    fn a_spec_without_placeholders_names_no_variable() {
        assert!(names(&spec(json!({}))).is_empty());
    }
}
