//! The prepared agent tree, read phase (ADR-0115): one walk over a spec and its sub-agents.

use std::path::{Path, PathBuf};

use ahornblatt_agent_tree::{AgentNode, AgentTree, Child, ReadOptions};

/// The read options of a program that knows the provider `ollama` only.
fn options() -> ReadOptions {
    ReadOptions {
        providers: Some(vec!["ollama".to_owned()]),
        ..ReadOptions::default()
    }
}

fn read(file: &Path) -> Result<AgentTree, ahornblatt_agent_tree::ReadErrors> {
    AgentTree::read(file, &options())
}

fn temp(name: &str) -> ahornblatt_test::TestDir {
    ahornblatt_test::TestDir::new(&format!("tree-{name}"))
}

/// Writes the spec `name` in `dir` (path may have subdirectories) with the sub-agents `subs`
/// (agent name → spec path) and the extra fields `extra`.
fn spec(dir: &Path, name: &str, subs: &[(&str, &str)], extra: serde_json::Value) {
    let mut value = serde_json::json!({
        "spec_version": 1, "name": name.trim_end_matches(".json").replace('/', "_"),
        "model": { "provider": "ollama", "id": "m" },
        "strategy": { "kind": "single_run" }
    });
    if !subs.is_empty() {
        value["agent_tools"] = subs
            .iter()
            .map(|(agent, file)| {
                (
                    (*agent).to_owned(),
                    serde_json::json!({ "spec": file, "description": "d" }),
                )
            })
            .collect::<serde_json::Map<_, _>>()
            .into();
    }
    for (key, field) in extra.as_object().into_iter().flatten() {
        value[key] = field.clone();
    }
    let path = dir.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, value.to_string()).unwrap();
}

fn none() -> serde_json::Value {
    serde_json::json!({})
}

#[test]
fn a_spec_without_sub_agents_is_a_tree_of_one_node() {
    let dir = temp("single");
    spec(&dir, "root.json", &[], none());

    let tree = read(&dir.join("root.json")).unwrap();

    assert_eq!(tree.nodes().len(), 1);
    assert!(tree.root().children().is_empty());
    assert_eq!(tree.root().relative(), Path::new("root.json"));
}

#[test]
fn a_sub_agent_under_two_parents_is_one_node() {
    let dir = temp("diamond");
    spec(
        &dir,
        "coordinator.json",
        &[("writer", "writer.json"), ("reviewer", "reviewer.json")],
        none(),
    );
    spec(
        &dir,
        "writer.json",
        &[("reviewer", "reviewer.json")],
        none(),
    );
    spec(&dir, "reviewer.json", &[], none());

    let tree = read(&dir.join("coordinator.json")).unwrap();

    assert_eq!(tree.nodes().len(), 3);
    let node_of = |parent: &AgentNode, name: &str| {
        parent.children().iter().find_map(|child| match child {
            Child::Local { name: n, node } if n == name => Some(*node),
            _ => None,
        })
    };
    let writer = node_of(tree.root(), "writer").unwrap();
    assert_eq!(
        node_of(tree.root(), "reviewer"),
        node_of(tree.node(writer), "reviewer")
    );
}

#[test]
fn a_cycle_is_an_error_that_names_the_chain() {
    let dir = temp("cycle");
    spec(&dir, "a.json", &[("b", "b.json")], none());
    spec(&dir, "b.json", &[("a", "a.json")], none());

    let error = read(&dir.join("a.json")).unwrap_err().to_string();

    assert!(
        error.contains(
            "b.json:/agent_tools/a/spec: sub-agents form a cycle: a.json → b.json → a.json"
        ),
        "{error}"
    );
}

#[test]
fn a_sub_spec_outside_the_roots_directory_is_an_error() {
    let dir = temp("outside");
    spec(&dir, "elsewhere/other.json", &[], none());
    spec(
        &dir,
        "app/root.json",
        &[("o", "../elsewhere/other.json")],
        none(),
    );

    let error = read(&dir.join("app/root.json")).unwrap_err().to_string();

    assert!(
        error.contains(
            "root.json:/agent_tools/o/spec: sub-agent spec outside the agent's directory"
        ),
        "{error}"
    );
}

#[test]
fn an_absolute_sub_spec_path_is_an_error_even_inside_the_directory() {
    let dir = temp("absolute");
    spec(&dir, "child.json", &[], none());
    let absolute = dir.join("child.json").display().to_string();
    spec(&dir, "root.json", &[("c", &absolute)], none());

    let error = read(&dir.join("root.json")).unwrap_err().to_string();

    assert!(
        error.contains("sub-agent spec outside the agent's directory"),
        "{error}"
    );
}

#[test]
fn a_dotdot_that_stays_inside_the_directory_is_fine_and_relative_to_the_root() {
    let dir = temp("inside");
    spec(&dir, "sib.json", &[], none());
    spec(&dir, "sub/mid.json", &[("s", "../sib.json")], none());
    spec(&dir, "root.json", &[("m", "sub/mid.json")], none());

    let tree = read(&dir.join("root.json")).unwrap();

    let relatives: Vec<_> = tree
        .nodes()
        .iter()
        .map(|n| n.relative().to_owned())
        .collect();
    assert_eq!(
        relatives,
        [
            PathBuf::from("root.json"),
            "sub/mid.json".into(),
            "sib.json".into()
        ]
    );
}

#[test]
fn a_remote_sub_agent_is_a_leaf() {
    let dir = temp("a2a");
    let mut root = serde_json::json!({
        "spec_version": 1, "name": "root", "model": { "provider": "ollama", "id": "m" },
        "strategy": { "kind": "single_run" },
        "agent_tools": { "far": { "url": "http://localhost:1/", "description": "d" } }
    });
    root["name"] = "root".into();
    std::fs::write(dir.join("root.json"), root.to_string()).unwrap();

    let tree = read(&dir.join("root.json")).unwrap();

    assert_eq!(tree.nodes().len(), 1);
    assert_eq!(
        tree.root().children(),
        [Child::Remote {
            name: "far".into(),
            url: "http://localhost:1/".into()
        }]
    );
}

/// A root spec whose only sub-agent is `harness:<target>`, in `dir`.
fn harness_caller(dir: &Path, auth: serde_json::Value) -> PathBuf {
    let mut tool = serde_json::json!({ "url": "harness:billing", "description": "d" });
    if !auth.is_null() {
        tool["auth"] = auth;
    }
    let root = serde_json::json!({
        "spec_version": 1, "name": "root", "model": { "provider": "ollama", "id": "m" },
        "strategy": { "kind": "single_run" }, "agent_tools": { "bill": tool }
    });
    std::fs::write(dir.join("root.json"), root.to_string()).unwrap();
    dir.join("root.json")
}

fn links_for(dir: &Path, caller: &str) -> ahornblatt_agent_tree::HarnessLinks {
    for name in ["billing", "root-h"] {
        std::fs::write(
            dir.join(format!("{name}.harness.json")),
            format!(r#"{{ "version": 1, "name": "{name}", "spec": "root.json" }}"#),
        )
        .unwrap();
    }
    ahornblatt_agent_tree::HarnessLinks::in_workspace(dir, None, caller).unwrap()
}

fn options_with(links: ahornblatt_agent_tree::HarnessLinks) -> ReadOptions {
    ReadOptions {
        harness_links: Some(links),
        ..options()
    }
}

#[test]
fn a_harness_reference_without_links_is_a_leaf_of_its_own_kind() {
    let dir = temp("harness-leaf");
    let file = harness_caller(&dir, serde_json::Value::Null);

    let tree = read(&file).unwrap();

    assert_eq!(
        tree.root().children(),
        [Child::Harness {
            name: "bill".into(),
            harness: "billing".into()
        }]
    );
    assert_eq!(
        tree.root().spec().agent_tools["bill"].url.as_deref(),
        Some("harness:billing")
    );
}

#[test]
fn with_links_the_reference_is_resolved_in_the_tree_and_the_image_document() {
    let dir = temp("harness-resolved");
    let file = harness_caller(&dir, serde_json::Value::Null);

    let tree = AgentTree::read(&file, &options_with(links_for(&dir, "root-h"))).unwrap();

    assert_eq!(
        tree.root().children(),
        [Child::Remote {
            name: "bill".into(),
            url: "https://billing.billing.svc:8443".into()
        }]
    );
    let tool = &tree.root().image_spec().agent_tools["bill"];
    assert_eq!(
        tool.url.as_deref(),
        Some("https://billing.billing.svc:8443")
    );
    assert_eq!(
        tool.auth.as_ref().unwrap().spiffe.id_path.as_deref(),
        Some("/ns/billing/sa/billing")
    );
    // The file the author wrote is untouched.
    assert!(
        std::fs::read_to_string(&file)
            .unwrap()
            .contains("harness:billing")
    );
}

#[test]
fn an_explicit_id_must_match_the_target_and_is_kept() {
    let dir = temp("harness-explicit");
    let ok = harness_caller(
        &dir,
        serde_json::json!({ "spiffe": { "id": "spiffe://x.org/ns/billing/sa/billing" } }),
    );
    let links = links_for(&dir, "root-h");

    let tree = AgentTree::read(&ok, &options_with(links.clone())).unwrap();
    let spiffe = &tree.root().spec().agent_tools["bill"]
        .auth
        .as_ref()
        .unwrap()
        .spiffe;
    assert_eq!(
        spiffe.id.as_deref(),
        Some("spiffe://x.org/ns/billing/sa/billing")
    );
    assert_eq!(spiffe.id_path, None);

    let wrong = harness_caller(
        &dir,
        serde_json::json!({ "spiffe": { "id": "spiffe://x.org/ns/other/sa/other" } }),
    );
    let errors = AgentTree::read(&wrong, &options_with(links)).unwrap_err();
    assert!(
        errors.errors[0].contains("root.json:/agent_tools/bill/auth/spiffe/id")
            && errors.errors[0].contains("/ns/billing/sa/billing"),
        "{errors}"
    );
}

#[test]
fn unknown_harness_and_self_reference_are_errors_at_the_entry_url() {
    let dir = temp("harness-errors");
    let file = harness_caller(&dir, serde_json::Value::Null);

    let itself = AgentTree::read(&file, &options_with(links_for(&dir, "billing"))).unwrap_err();
    assert!(
        itself.errors[0].contains("root.json:/agent_tools/bill/url: "),
        "{itself}"
    );
    assert!(itself.errors[0].contains("calls itself"), "{itself}");

    let empty = temp("harness-none");
    let missing = ahornblatt_agent_tree::HarnessLinks::in_workspace(&empty, None, "x").unwrap();
    let errors = AgentTree::read(&file, &options_with(missing)).unwrap_err();
    assert!(
        errors.errors[0].contains("unknown harness 'billing'"),
        "{errors}"
    );
}

#[test]
fn companions_are_the_paths_below_the_spec_directory() {
    let dir = temp("companions");
    spec(
        &dir,
        "root.json",
        &[],
        serde_json::json!({ "knowledge": {
            "sources": ["docs", "../outside.md"], "embedding_model": { "provider": "ollama", "id": "e" } } }),
    );

    let tree = read(&dir.join("root.json")).unwrap();

    assert_eq!(tree.root().companions(), [PathBuf::from("docs")]);
}

#[test]
fn errors_of_all_nodes_come_together_as_file_pointer_message() {
    let dir = temp("errors");
    spec(
        &dir,
        "root.json",
        &[("a", "a.json"), ("m", "missing.json")],
        none(),
    );
    std::fs::write(
        dir.join("a.json"),
        r#"{ "spec_version": 1, "name": "a", "model": { "provider": "nope", "id": "m" },
            "graph": { "edges": [ { "from": "start", "to": "nowhere" } ] } }"#,
    )
    .unwrap();

    let error = read(&dir.join("root.json")).unwrap_err().to_string();

    assert!(error.contains("a.json:/graph/edges/0/to"), "{error}");
    assert!(
        error.contains("a.json:/model/provider: unknown provider 'nope'"),
        "{error}"
    );
    assert!(error.contains("missing.json: not readable"), "{error}");
}

#[test]
fn agent_types_must_match_the_sub_agents_signature() {
    let dir = temp("signature");
    spec(&dir, "echo.json", &[], none());
    std::fs::write(
        dir.join("flow.json"),
        r#"{ "spec_version": 1, "name": "flow", "model": { "provider": "ollama", "id": "m" },
             "output": "Topic",
             "types": { "Topic": { "type": "object", "properties": { "title": { "type": "string" } } } },
             "agent_tools": { "worker": { "spec": "echo.json", "description": "Echoes" } },
             "graph": {
               "nodes": [ { "id": "work", "kind": "agent", "params": { "agent": "worker", "output": "Topic" } } ],
               "edges": [ { "from": "start", "to": "work" }, { "from": "work", "to": "finish" } ] } }"#,
    )
    .unwrap();

    let error = read(&dir.join("flow.json")).unwrap_err().to_string();

    assert!(error.contains("flow.json:"), "{error}");
    assert!(
        error.contains(
            "the agent 'worker' has the output type 'string', but the node declares 'Topic'"
        ),
        "{error}"
    );
}

#[test]
fn a_root_in_memory_reads_its_sub_agents_from_the_base_directory() {
    let dir = temp("memory");
    spec(&dir, "child.json", &[], none());
    spec(&dir, "root.json", &[("c", "child.json")], none());
    let root = ahornblatt_agent_tree::read_spec(&dir.join("root.json")).unwrap();
    std::fs::remove_file(dir.join("root.json")).unwrap();

    let tree = AgentTree::read_spec(root, &dir, &options()).unwrap();

    assert_eq!(tree.nodes().len(), 2);
}

#[test]
fn providers_are_checked_only_when_the_program_names_them() {
    let dir = temp("providers");
    std::fs::write(
        dir.join("root.json"),
        r#"{ "spec_version": 1, "name": "root", "model": { "provider": "nope", "id": "m" },
             "strategy": { "kind": "single_run" } }"#,
    )
    .unwrap();

    assert!(read(&dir.join("root.json")).is_err());
    assert!(AgentTree::read(&dir.join("root.json"), &ReadOptions::default()).is_ok());
}

/// A workspace with the caller `caller/root.json` (`reviewer: harness:reviewer`) and the
/// harnesses `caller` and `reviewer`; the reviewer's root spec is `reviewer/review.json`, which
/// calls `back` (a harness reference, if given).
fn local_workspace(
    name: &str,
    reviewer_calls: Option<&str>,
) -> (ahornblatt_test::TestDir, PathBuf) {
    let dir = temp(name);
    let caller = serde_json::json!({
        "spec_version": 1, "name": "caller", "model": { "provider": "ollama", "id": "m" },
        "strategy": { "kind": "single_run" },
        "agent_tools": { "reviewer": { "url": "harness:reviewer", "description": "Reviews drafts" } }
    });
    std::fs::create_dir_all(dir.join("caller")).unwrap();
    std::fs::write(dir.join("caller/root.json"), caller.to_string()).unwrap();
    let mut reviewer = serde_json::json!({
        "spec_version": 1, "name": "review", "model": { "provider": "ollama", "id": "m" },
        "strategy": { "kind": "single_run" }
    });
    if let Some(back) = reviewer_calls {
        reviewer["agent_tools"] = serde_json::json!({
            "back": { "url": format!("harness:{back}"), "description": "d" }
        });
    }
    std::fs::create_dir_all(dir.join("reviewer")).unwrap();
    std::fs::write(dir.join("reviewer/review.json"), reviewer.to_string()).unwrap();
    for (folder, name, spec) in [
        ("caller", "caller", "root.json"),
        ("reviewer", "reviewer", "review.json"),
    ] {
        std::fs::write(
            dir.join(format!("{folder}/{name}.harness.json")),
            format!(r#"{{ "version": 1, "name": "{name}", "spec": "{spec}" }}"#),
        )
        .unwrap();
    }
    std::fs::write(dir.join("ahornblatt.toml"), "").unwrap();
    let file = dir.join("caller/root.json");
    (dir, file)
}

#[test]
fn with_local_links_the_reference_is_a_local_sub_agent_of_the_targets_root_spec() {
    let (dir, file) = local_workspace("harness-local", None);
    let links = ahornblatt_agent_tree::HarnessLinks::for_local_run(&file)
        .unwrap()
        .expect("the spec lies in a workspace");

    let tree = AgentTree::read(&file, &options_with(links)).unwrap();

    assert_eq!(tree.nodes().len(), 2);
    assert_eq!(
        tree.root().children(),
        [Child::Local {
            name: "reviewer".into(),
            node: 1
        }]
    );
    assert_eq!(tree.node(1).spec().name, "review");
    let tool = &tree.root().spec().agent_tools["reviewer"];
    assert_eq!(tool.description.as_deref(), Some("Reviews drafts"));
    assert_eq!(
        tree.notes(),
        [
            "reviewer: harness:reviewer runs locally as a sub-agent (reviewer/review.json); \
             deployed it is an A2A call to https://reviewer.reviewer.svc:8443"
        ]
    );
    // The file the author wrote is untouched.
    assert!(
        std::fs::read_to_string(&file)
            .unwrap()
            .contains("harness:reviewer")
    );
    drop(dir);
}

#[test]
fn a_cycle_through_harness_references_is_refused_at_the_entry_naming_the_chain() {
    let (_dir, file) = local_workspace("harness-local-cycle", Some("caller"));
    let links = ahornblatt_agent_tree::HarnessLinks::for_local_run(&file)
        .unwrap()
        .unwrap();

    let errors = AgentTree::read(&file, &options_with(links)).unwrap_err();

    assert_eq!(errors.errors.len(), 1, "{errors}");
    assert!(
        errors.errors[0].contains("review.json:/agent_tools/back/url: sub-agents form a cycle: ")
            && errors.errors[0].contains("caller/root.json → ")
            && errors.errors[0].contains("reviewer/review.json → ")
            && errors.errors[0].ends_with("caller/root.json"),
        "{errors}"
    );
}

#[test]
fn the_auth_of_a_locally_run_reference_is_ignored_and_the_note_says_so() {
    let (dir, file) = local_workspace("harness-local-auth", None);
    let mut caller: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    caller["agent_tools"]["reviewer"]["auth"] =
        serde_json::json!({ "spiffe": { "id": "spiffe://x.org/ns/reviewer/sa/reviewer" } });
    std::fs::write(&file, caller.to_string()).unwrap();
    let links = ahornblatt_agent_tree::HarnessLinks::for_local_run(&file)
        .unwrap()
        .unwrap();

    let tree = AgentTree::read(&file, &options_with(links)).unwrap();

    assert!(
        tree.notes()[0].ends_with("(auth is ignored locally)"),
        "{:?}",
        tree.notes()
    );
    assert!(tree.root().spec().agent_tools["reviewer"].auth.is_none());
    drop(dir);
}

#[test]
fn a_spec_outside_a_workspace_has_no_local_links() {
    let dir = temp("harness-local-none");
    let file = harness_caller(&dir, serde_json::Value::Null);

    assert!(
        ahornblatt_agent_tree::HarnessLinks::for_local_run(&file)
            .unwrap()
            .is_none()
    );
}
