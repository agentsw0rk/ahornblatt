//! `worker_spec` on a `harness:` entry (ADR-0142 stage 5): the caller's tree reads the spec file,
//! checks it against the envelope of the target worker and keeps it as the call's payload.

use std::path::{Path, PathBuf};

use ahornblatt_agent_tree::{AgentTree, Child, HarnessLinks, ReadOptions, check_worker_specs};
use ahornblatt_test::TestDir;
use serde_json::{Value, json};

fn write(dir: &Path, path: &str, value: Value) -> PathBuf {
    let file = dir.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, value.to_string()).unwrap();
    file
}

fn worker_spec(model: &str) -> Value {
    json!({
        "spec_version": 1, "name": "digest", "model": { "provider": "ollama", "id": model },
        "system_prompt": "Summarize the text.", "strategy": { "kind": "single_run" }
    })
}

/// A workspace: the caller `caller` (root spec `root.json` with the entry `digest`), the worker
/// harness `summarizer` (models `ollama:small*`) and a pool `pool` of `summarizer` and `big`.
fn workspace(name: &str, entry: Value, spec_file: Value) -> (TestDir, PathBuf) {
    let dir = TestDir::new(&format!("worker-spec-{name}"));
    let mut tool = json!({ "url": "harness:summarizer", "description": "Summarises a text",
        "worker_spec": "workers/digest.json" });
    for (key, value) in entry.as_object().into_iter().flatten() {
        tool[key] = value.clone();
    }
    let root = write(
        &dir,
        "root.json",
        json!({
            "spec_version": 1, "name": "root", "model": { "provider": "ollama", "id": "m" },
            "strategy": { "kind": "single_run" }, "agent_tools": { "digest": tool }
        }),
    );
    write(&dir, "workers/digest.json", spec_file);
    let harness = |file: &str, body: Value| {
        let mut document = json!({ "version": 1 });
        for (key, value) in body.as_object().unwrap() {
            document[key] = value.clone();
        }
        write(&dir, file, document);
    };
    harness(
        "caller.harness.json",
        json!({ "name": "caller", "spec": "root.json" }),
    );
    harness(
        "summarizer.harness.json",
        json!({ "name": "summarizer", "mode": "worker", "worker": { "models": ["ollama:small*"] } }),
    );
    harness(
        "big.harness.json",
        json!({ "name": "big", "mode": "worker", "worker": { "models": ["ollama:*"] } }),
    );
    harness(
        "pool.harness.json",
        json!({ "name": "pool", "mode": "worker", "pool": { "envelopes": ["summarizer", "big"] } }),
    );
    (dir, root)
}

fn options(dir: &Path, local: bool) -> ReadOptions {
    let links = if local {
        HarnessLinks::for_local_run(&dir.join("root.json"))
            .unwrap()
            .unwrap()
    } else {
        HarnessLinks::in_workspace(dir, None, "caller").unwrap()
    };
    ReadOptions {
        providers: Some(vec!["ollama".to_owned()]),
        harness_links: Some(links),
        ..ReadOptions::default()
    }
}

fn read(root: &Path, dir: &Path) -> Result<AgentTree, String> {
    AgentTree::read(root, &options(dir, false)).map_err(|errors| errors.to_string())
}

#[test]
fn a_spec_inside_the_envelope_travels_with_the_call() {
    let (dir, root) = workspace("fits", json!({}), worker_spec("small-1"));

    let tree = read(&root, &dir).unwrap();

    let Child::Worker {
        name,
        url,
        spec,
        envelope,
    } = &tree.root().children()[0]
    else {
        panic!("{:?}", tree.root().children());
    };
    assert_eq!(name, "digest");
    assert_eq!(url, "https://summarizer.summarizer.svc:8443");
    assert_eq!(spec["name"], "digest");
    assert_eq!(*envelope, None);
    // The entry is resolved like any harness reference: address and identity.
    let entry = &tree.root().spec().agent_tools["digest"];
    assert_eq!(entry.url.as_deref(), Some(url.as_str()));
    assert!(entry.auth.is_some());
}

#[test]
fn a_spec_that_leaves_the_envelope_is_an_error_with_json_pointers() {
    let (dir, root) = workspace("violates", json!({}), worker_spec("huge-1"));

    let error = read(&root, &dir).unwrap_err();

    assert!(
        error.contains("root.json:/agent_tools/digest/worker_spec/model"),
        "{error}"
    );
}

#[test]
fn a_missing_spec_file_is_an_error_at_the_entry() {
    let (dir, root) = workspace(
        "missing",
        json!({ "worker_spec": "workers/none.json" }),
        json!({}),
    );

    let error = read(&root, &dir).unwrap_err();

    assert!(
        error.contains("root.json:/agent_tools/digest/worker_spec: ")
            && error.contains("none.json"),
        "{error}"
    );
}

#[test]
fn a_spec_file_must_stay_below_the_callers_directory_and_be_self_contained() {
    let (dir, root) = workspace(
        "path",
        json!({ "worker_spec": "../digest.json" }),
        worker_spec("small"),
    );
    let error = read(&root, &dir).unwrap_err();
    assert!(error.contains("/agent_tools/digest/worker_spec"), "{error}");
    assert!(error.contains("outside"), "{error}");

    let mut with_tool_file = worker_spec("small");
    with_tool_file["tool_files"] = json!(["tool.json"]);
    let (dir, root) = workspace("self-contained", json!({}), with_tool_file);
    let error = read(&root, &dir).unwrap_err();
    assert!(error.contains("self-contained"), "{error}");
}

#[test]
fn the_target_must_be_a_worker_harness() {
    let (dir, root) = workspace(
        "other",
        json!({ "url": "harness:other" }),
        worker_spec("small"),
    );
    write(
        &dir,
        "other.harness.json",
        json!({ "version": 1, "name": "other", "spec": "root.json" }),
    );
    let error = read(&root, &dir).unwrap_err();
    assert!(error.contains("is not a worker harness"), "{error}");
}

#[test]
fn a_pool_needs_the_envelope_named_and_checks_against_that_one() {
    let (dir, root) = workspace(
        "pool",
        json!({ "url": "harness:pool" }),
        worker_spec("huge-1"),
    );
    let error = read(&root, &dir).unwrap_err();
    assert!(error.contains("`envelope`"), "{error}");

    let (dir, root) = workspace(
        "pool-big",
        json!({ "url": "harness:pool", "envelope": "big" }),
        worker_spec("huge-1"),
    );
    let tree = read(&root, &dir).unwrap();
    assert!(matches!(
        &tree.root().children()[0],
        Child::Worker { envelope: Some(name), .. } if name == "big"
    ));

    let (dir, root) = workspace(
        "pool-small",
        json!({ "url": "harness:pool", "envelope": "summarizer" }),
        worker_spec("huge-1"),
    );
    let error = read(&root, &dir).unwrap_err();
    assert!(error.contains("worker_spec/model"), "{error}");

    let (dir, root) = workspace(
        "pool-unknown",
        json!({ "url": "harness:pool", "envelope": "nobody" }),
        worker_spec("small"),
    );
    let error = read(&root, &dir).unwrap_err();
    assert!(error.contains("/agent_tools/digest/envelope"), "{error}");
}

#[test]
fn without_links_the_reference_stays_a_leaf_but_the_file_is_read() {
    let (dir, root) = workspace("leaf", json!({}), worker_spec("small"));
    let tree = AgentTree::read(&root, &ReadOptions::default()).unwrap();
    assert!(matches!(tree.root().children()[0], Child::Harness { .. }));
    assert_eq!(
        tree.root().companions(),
        [PathBuf::from("workers/digest.json")]
    );

    std::fs::remove_file(dir.join("workers/digest.json")).unwrap();
    let error = AgentTree::read(&root, &ReadOptions::default()).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("/agent_tools/digest/worker_spec")
    );
}

#[test]
fn an_entry_with_the_workers_address_ships_the_spec_without_a_workspace() {
    // What an image holds: the reference resolved, the file next to the spec.
    let (_dir, root) = workspace(
        "resolved",
        json!({ "url": "https://summarizer.summarizer.svc:8443" }),
        worker_spec("small"),
    );

    let tree = AgentTree::read(&root, &ReadOptions::default()).unwrap();

    assert!(matches!(
        &tree.root().children()[0],
        Child::Worker { url, spec, .. }
            if url == "https://summarizer.summarizer.svc:8443" && spec["name"] == "digest"
    ));
}

#[test]
fn spec_validate_checks_a_tree_read_without_links_against_the_workspace() {
    let (dir, root) = workspace("validate", json!({}), worker_spec("huge-1"));
    let tree = AgentTree::read(&root, &ReadOptions::default()).unwrap();
    let links = HarnessLinks::for_local_run(&root).unwrap().unwrap();

    let problems = check_worker_specs(&tree, &links);

    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].contains("root.json:/agent_tools/digest/worker_spec/model"),
        "{problems:?}"
    );
    std::fs::write(
        dir.join("workers/digest.json"),
        worker_spec("small-2").to_string(),
    )
    .unwrap();
    assert_eq!(check_worker_specs(&tree, &links), Vec::<String>::new());
}

#[test]
fn a_local_run_uses_the_spec_as_a_sub_agent() {
    let (dir, root) = workspace("local", json!({}), worker_spec("small"));

    let tree = AgentTree::read(&root, &options(&dir, true)).unwrap();

    assert!(matches!(
        &tree.root().children()[0],
        Child::Local { name, .. } if name == "digest"
    ));
    let entry = &tree.root().spec().agent_tools["digest"];
    assert_eq!(entry.spec.as_deref(), Some("workers/digest.json"));
    assert_eq!(entry.url, None);
    assert_eq!(entry.worker_spec, None);
}
