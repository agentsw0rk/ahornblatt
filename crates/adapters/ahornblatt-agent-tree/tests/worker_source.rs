//! The envelopes a worker harness serves, read from the workspace's harness files (ADR-0142
//! stage 3): its own, or for a pool those of the harnesses it names.

use ahornblatt_agent_tree::{HarnessLinks, worker_source};
use ahornblatt_spec::Harness;
use ahornblatt_test::TestDir;

fn write(dir: &TestDir, path: &str, body: &str) -> std::path::PathBuf {
    let file = dir.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, format!(r#"{{ "version": 1, {body} }}"#)).unwrap();
    file
}

fn source(dir: &TestDir, path: &str) -> Result<ahornblatt_agent_tree::WorkerSource, String> {
    let file = dir.join(path);
    let harness = Harness::parse(&std::fs::read_to_string(&file).unwrap()).unwrap();
    let links = HarnessLinks::in_workspace(dir.path(), None, &harness.name).unwrap();
    worker_source(&file, &harness, &links)
}

#[test]
fn a_worker_harness_serves_its_own_envelope_and_the_lock_next_to_it() {
    let dir = TestDir::new("ws-own");
    write(
        &dir,
        "research.harness.json",
        r#""name": "research", "mode": "worker", "worker": { "models": ["ollama:*"] }"#,
    );
    std::fs::write(dir.join("ahornblatt.lock"), "{\"lock_version\":1}").unwrap();
    std::fs::write(dir.join("allowed_signers"), "owner-tags ssh-ed25519 AAAA\n").unwrap();

    let source = source(&dir, "research.harness.json").unwrap();
    assert_eq!(
        source.members[0].signers.as_deref(),
        Some("owner-tags ssh-ed25519 AAAA\n")
    );

    assert_eq!(source.members.len(), 1);
    assert_eq!(source.members[0].name, "research");
    assert_eq!(
        source.members[0].lock.as_deref(),
        Some("{\"lock_version\":1}")
    );
    assert!(source.warnings.is_empty());
}

#[test]
fn a_pool_serves_the_envelopes_of_the_harnesses_it_names_in_order() {
    let dir = TestDir::new("ws-pool");
    write(
        &dir,
        "pool.harness.json",
        r#""name": "pool", "mode": "worker",
           "pool": { "envelopes": ["summarizer", "research"] }"#,
    );
    write(
        &dir,
        "workers/research.harness.json",
        r#""name": "research", "mode": "worker", "worker": { "credentials": ["A"] }"#,
    );
    write(
        &dir,
        "workers/summarizer.harness.json",
        r#""name": "summarizer", "mode": "worker", "worker": { "credentials": ["B"] }"#,
    );

    let source = source(&dir, "pool.harness.json").unwrap();

    let names: Vec<&str> = source.members.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(names, ["summarizer", "research"]);
    assert_eq!(source.warnings.len(), 1, "{:?}", source.warnings);
    assert!(
        source.warnings[0].contains("credentials"),
        "{:?}",
        source.warnings
    );
}

#[test]
fn a_pool_that_names_a_missing_or_a_different_harness_is_refused_with_pointers() {
    let dir = TestDir::new("ws-pool-bad");
    write(
        &dir,
        "pool.harness.json",
        r#""name": "pool", "mode": "worker", "pool": { "envelopes": ["ghost", "agent"] }"#,
    );
    write(
        &dir,
        "agent.harness.json",
        r#""name": "agent", "spec": "a.json""#,
    );

    let error = source(&dir, "pool.harness.json").unwrap_err();

    assert!(
        error.contains("pool.harness.json:/pool/envelopes/0"),
        "{error}"
    );
    assert!(
        error.contains("pool.harness.json:/pool/envelopes/1"),
        "{error}"
    );
}

#[test]
fn pool_members_that_ask_for_different_sandbox_classes_are_refused() {
    let dir = TestDir::new("ws-pool-class");
    write(
        &dir,
        "pool.harness.json",
        r#""name": "pool", "mode": "worker", "pool": { "envelopes": ["a", "b"] }"#,
    );
    write(
        &dir,
        "a.harness.json",
        r#""name": "a", "mode": "worker", "worker": { "sandbox": { "runtime_class": "gvisor" } }"#,
    );
    write(
        &dir,
        "b.harness.json",
        r#""name": "b", "mode": "worker", "worker": {}"#,
    );

    let error = source(&dir, "pool.harness.json").unwrap_err();

    assert!(error.contains("/pool/envelopes"), "{error}");
    assert!(error.contains("gvisor"), "{error}");
}

#[test]
fn an_ordinary_harness_is_no_worker_source() {
    let dir = TestDir::new("ws-agent");
    write(
        &dir,
        "bot.harness.json",
        r#""name": "bot", "spec": "a.json""#,
    );

    let error = source(&dir, "bot.harness.json").unwrap_err();

    assert!(error.contains("not a worker harness"), "{error}");
}

#[test]
fn the_tool_policy_of_the_workspace_comes_along_with_every_member() {
    let dir = TestDir::new("ws-policy");
    write(
        &dir,
        "research.harness.json",
        r#""name": "research", "mode": "worker", "worker": { "models": ["ollama:*"] }"#,
    );
    let plain = source(&dir, "research.harness.json").unwrap();
    assert!(plain.members[0].policy.is_none());

    std::fs::write(
        dir.join("ahornblatt.toml"),
        "[tool_packages]\nallowed_git_hosts = [\"github.com/acme\"]\n",
    )
    .unwrap();
    let source = source(&dir, "research.harness.json").unwrap();

    let files = source.members[0].policy.as_ref().unwrap().files();
    assert!(files[0].1.contains("github.com/acme"), "{files:?}");
}
