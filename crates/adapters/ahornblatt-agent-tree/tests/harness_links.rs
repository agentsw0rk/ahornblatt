//! `harness:<name>` references resolved against the harness files of a workspace (ADR-0128 H13).

use ahornblatt_agent_tree::{HarnessLink, HarnessLinks};
use ahornblatt_test::TestDir;

fn harness(dir: &TestDir, path: &str, body: &str) {
    let file = dir.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(
        file,
        format!(r#"{{ "version": 1, "spec": "a.json", {body} }}"#),
    )
    .unwrap();
}

#[test]
fn a_reference_resolves_to_the_service_of_the_target_with_its_spiffe_path() {
    let dir = TestDir::new("links-plain");
    harness(&dir, "agents/caller.harness.json", r#""name": "caller""#);
    harness(&dir, "agents/billing.harness.json", r#""name": "billing""#);

    let links = HarnessLinks::in_workspace(dir.path(), None, "caller").unwrap();

    assert_eq!(
        links.resolve("billing").unwrap(),
        HarnessLink {
            url: "https://billing.billing.svc:8443".to_owned(),
            spiffe_path: "/ns/billing/sa/billing".to_owned(),
        }
    );
}

#[test]
fn the_name_prefix_and_explicit_cluster_name_and_namespace_apply() {
    let dir = TestDir::new("links-identity");
    harness(&dir, "caller.harness.json", r#""name": "caller""#);
    harness(&dir, "billing.harness.json", r#""name": "billing""#);
    harness(
        &dir,
        "tax.harness.json",
        r#""name": "tax", "cluster_name": "vat", "namespace": "finance""#,
    );

    let links = HarnessLinks::in_workspace(dir.path(), Some("acme-".to_owned()), "caller").unwrap();

    assert_eq!(
        links.resolve("billing").unwrap().url,
        "https://acme-billing.acme-billing.svc:8443"
    );
    let tax = links.resolve("tax").unwrap();
    assert_eq!(tax.url, "https://vat.finance.svc:8443");
    assert_eq!(tax.spiffe_path, "/ns/finance/sa/vat");
}

#[test]
fn an_unknown_harness_and_the_caller_itself_are_errors() {
    let dir = TestDir::new("links-errors");
    harness(&dir, "caller.harness.json", r#""name": "caller""#);
    harness(&dir, "billing.harness.json", r#""name": "billing""#);
    let links = HarnessLinks::in_workspace(dir.path(), None, "caller").unwrap();

    let unknown = links.resolve("shipping").unwrap_err();
    assert!(unknown.contains("unknown harness 'shipping'"), "{unknown}");
    assert!(unknown.contains("billing"), "{unknown}");
    let itself = links.resolve("caller").unwrap_err();
    assert!(itself.contains("calls itself"), "{itself}");
}

#[test]
fn from_a_spec_every_harness_rooted_at_it_is_a_caller() {
    let dir = TestDir::new("links-spec");
    harness(&dir, "agents/caller.harness.json", r#""name": "caller""#);
    std::fs::write(dir.join("agents/a.json"), "{}").unwrap();
    harness(&dir, "agents/billing.harness.json", r#""name": "billing""#);
    let links = HarnessLinks::in_workspace(dir.path(), None, "").unwrap();
    let spec = dir.join("agents/a.json");

    assert!(
        links
            .resolve_from_spec("caller", &spec)
            .unwrap_err()
            .contains("calls itself")
    );
    assert!(links.resolve_from_spec("billing", &spec).is_err());
    assert!(
        links
            .resolve_from_spec("billing", &dir.join("other.json"))
            .is_ok()
    );
}

#[test]
fn generated_and_hidden_folders_are_not_searched() {
    let dir = TestDir::new("links-skip");
    harness(&dir, "caller.harness.json", r#""name": "caller""#);
    harness(&dir, "build/old/old.harness.json", r#""name": "old""#);
    harness(&dir, ".hidden/h.harness.json", r#""name": "hidden""#);

    let links = HarnessLinks::in_workspace(dir.path(), None, "caller").unwrap();

    assert!(links.resolve("old").is_err());
    assert!(links.resolve("hidden").is_err());
}

#[test]
fn two_harnesses_with_one_name_are_ambiguous() {
    let dir = TestDir::new("links-twice");
    harness(&dir, "caller.harness.json", r#""name": "caller""#);
    harness(&dir, "a/billing.harness.json", r#""name": "billing""#);
    harness(&dir, "b/billing.harness.json", r#""name": "billing""#);

    let links = HarnessLinks::in_workspace(dir.path(), None, "caller").unwrap();

    assert!(links.resolve("billing").unwrap_err().contains("two"));
}

#[test]
fn for_harness_file_reads_the_prefix_and_the_caller_from_the_workspace() {
    let dir = TestDir::new("links-file");
    std::fs::write(
        dir.join("ahornblatt.toml"),
        "[harness]\nname_prefix = \"acme-\"\n",
    )
    .unwrap();
    harness(&dir, "agents/caller.harness.json", r#""name": "caller""#);
    harness(&dir, "agents/billing.harness.json", r#""name": "billing""#);

    let links = HarnessLinks::for_harness_file(&dir.join("agents/caller.harness.json")).unwrap();

    assert_eq!(
        links.resolve("billing").unwrap().url,
        "https://acme-billing.acme-billing.svc:8443"
    );
    assert!(links.resolve("caller").is_err());
}

#[test]
fn the_references_of_a_tree_are_the_distinct_harness_targets_of_the_root_and_its_sub_agents() {
    let dir = TestDir::new("links-references");
    let tool = |url: &str| serde_json::json!({ "url": url, "description": "d" });
    let spec = |name: &str, tools: serde_json::Value| {
        serde_json::json!({
            "spec_version": 1, "name": name, "model": { "provider": "ollama", "id": "m" },
            "strategy": { "kind": "single_run" }, "agent_tools": tools
        })
        .to_string()
    };
    std::fs::write(
        dir.join("root.json"),
        spec(
            "root",
            serde_json::json!({
                "tax": tool("harness:tax"),
                "far": tool("http://localhost:1/"),
                "mid": { "spec": "mid.json", "description": "d" },
                "bill": tool("harness:billing"),
            }),
        ),
    )
    .unwrap();
    std::fs::write(
        dir.join("mid.json"),
        spec(
            "mid",
            serde_json::json!({ "again": tool("harness:billing") }),
        ),
    )
    .unwrap();

    let references = ahornblatt_agent_tree::harness_references(&dir.join("root.json")).unwrap();

    assert_eq!(references, ["billing", "tax"]);
}

#[test]
fn the_links_know_the_workspace_harnesses_paths_and_identities() {
    let dir = TestDir::new("links-accessors");
    harness(&dir, "agents/caller.harness.json", r#""name": "caller""#);
    harness(&dir, "agents/billing.harness.json", r#""name": "billing""#);
    let links = HarnessLinks::in_workspace(dir.path(), Some("acme-".to_owned()), "caller").unwrap();

    assert_eq!(links.harnesses().len(), 2);
    assert_eq!(
        links.relative(&dir.join("agents/billing.harness.json")),
        "agents/billing.harness.json"
    );
    let identity = links.resolve_identity("billing").unwrap();
    assert_eq!(
        (identity.name.as_str(), identity.namespace.as_str()),
        ("acme-billing", "acme-billing")
    );
}
