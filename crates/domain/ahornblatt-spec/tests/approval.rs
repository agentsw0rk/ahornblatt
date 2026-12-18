//! The `approval` section: tools that need a person's approval (ADR-0149, F09.24).

use ahornblatt_spec::AgentSpecExt;
use ahornblatt_spec::{AgentSpec, ValidationError, ValidationErrorKind, approval_matches};
use serde_json::{Value, json};

fn spec(extra: Value) -> AgentSpec {
    let mut doc = json!({
        "spec_version": 1, "name": "jira",
        "model": { "provider": "ollama", "id": "m" },
        "mcp_servers": { "jira": { "command": "x", "tools": ["jira_create_issue", "jira_search"] } },
        "strategy": { "kind": "single_run" }
    });
    doc.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    AgentSpec::from_json(&doc.to_string()).unwrap()
}

#[test]
fn the_section_lists_tools_and_joins_the_special_cases_without_duplicates() {
    let spec = spec(json!({
        "approval": { "tools": ["jira_create_issue", "run_command", "jira_create_issue"] },
        "builtin_tools": { "tools": ["run_command"], "root": "w", "command": { "allowed": ["*"], "shell": true, "i_understand_shell": true } }
    }));

    assert_eq!(spec.validate(), Ok(()));
    assert_eq!(
        spec.approval_tools(),
        ["jira_create_issue", "run_command"],
        "the section first, the special case once"
    );
}

#[test]
fn patterns_match_with_a_star_and_exact_names_only_themselves() {
    assert!(approval_matches("jira_*", "jira_create_issue"));
    assert!(approval_matches("*_delete_*", "jira_delete_issue"));
    assert!(approval_matches("*", "anything"));
    assert!(approval_matches("run_command", "run_command"));
    assert!(!approval_matches("run_command", "run_command2"));
    assert!(!approval_matches("jira_*", "confluence_jira"));
}

#[test]
fn an_unknown_exact_name_is_an_error_but_patterns_are_not() {
    let errors = spec(json!({ "approval": { "tools": ["jira_create_isue", "jira_*", ""] } }))
        .validate()
        .unwrap_err();

    assert_eq!(
        errors,
        [
            ValidationError {
                path: "/approval/tools/0".into(),
                kind: ValidationErrorKind::UnknownApprovalTool {
                    name: "jira_create_isue".into()
                },
            },
            ValidationError {
                path: "/approval/tools/2".into(),
                kind: ValidationErrorKind::EmptyApprovalTool,
            },
        ]
    );
}

#[test]
fn a_star_server_accepts_any_exact_name() {
    let spec = spec(json!({
        "mcp_servers": { "jira": { "url": "https://j.example/mcp", "tools": "*" } },
        "approval": { "tools": ["jira_create_issue"] }
    }));

    assert_eq!(spec.validate(), Ok(()));
}
