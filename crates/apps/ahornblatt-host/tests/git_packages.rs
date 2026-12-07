//! `tool_packages` with git sources through the host: fetched from a local git server, built
//! with the real tool build, locked, then used offline from the cache.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ahornblatt_git::testing::{TestGitServer, commit_files};
use ahornblatt_host::config::{MapEnv, RegistryConfig};
use ahornblatt_host::packages::resolve_tools_with;
use ahornblatt_spec::{AgentSpec, AgentSpecExt};
use ahornblatt_toolbuild::ToolBuilder;
use serde_json::json;

fn example(name: &str) -> Vec<u8> {
    std::fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../docs/user-guide/examples/03-package")
            .join(name),
    )
    .unwrap()
}

fn temp(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("git-packages-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn spec(url: &str, commit: &str) -> AgentSpec {
    AgentSpec::from_json(
        &json!({
            "spec_version": 1, "name": "agent",
            "model": { "provider": "ollama", "id": "m" },
            "strategy": { "kind": "single_run" },
            "tool_packages": [{ "git": url, "path": "pkg", "rev": commit }]
        })
        .to_string(),
    )
    .unwrap()
}

#[test]
fn a_locked_spec_without_a_lockfile_fails_before_any_request() {
    let root = temp("locked");
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let server = runtime.block_on(async {
        let repository = root.join("repo.git");
        commit_files(
            &repository,
            "main",
            "one",
            &BTreeMap::from([("x".into(), vec![1])]),
        );
        TestGitServer::start(&repository, None).await
    });
    let spec = spec(&server.url("r"), "0123456");
    let error = runtime
        .block_on(resolve_tools_with(
            &root.join("spec.json"),
            &spec,
            &root.join("cache"),
            true,
            &RegistryConfig::from_env(&MapEnv::default()),
            &ToolBuilder::new(root.join("cache")),
        ))
        .unwrap_err();
    assert!(error.contains("is not locked"), "{error}");
    assert!(server.requests().is_empty());
}

#[test]
#[ignore = "slow: builds tool code for WASM with cargo"]
fn builds_a_git_package_locks_it_and_then_works_offline() {
    let root = temp("build");
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let repository = root.join("repo.git");
    let files: BTreeMap<String, Vec<u8>> =
        ["ahornblatt-tools.json", "src/add.rs", "src/count_words.rs"]
            .into_iter()
            .map(|name| (format!("pkg/{name}"), example(name)))
            .collect();
    let commit = commit_files(&repository, "main", "one", &files).to_string();
    let (server, port) = runtime.block_on(async {
        let server = TestGitServer::start(&repository, None).await;
        let port = server.port();
        (server, port)
    });
    let spec = spec(&format!("http://127.0.0.1:{port}/r.git"), &commit[..7]);
    let file = root.join("spec.json");
    let config = RegistryConfig::from_env(&MapEnv::default());
    let builder = ToolBuilder::new(root.join("cache"));
    let tools = runtime
        .block_on(resolve_tools_with(
            &file,
            &spec,
            &root.join("cache"),
            false,
            &config,
            &builder,
        ))
        .unwrap();
    let names: Vec<_> = tools.iter().map(|tool| tool.name.as_str()).collect();
    assert_eq!(names, ["add", "count_words"]);
    assert!(tools[0].artifact.bytes.starts_with(b"\0asm"));
    let lock = std::fs::read_to_string(root.join("ahornblatt.lock")).unwrap();
    assert!(lock.contains(&commit), "{lock}");

    // Server gone, and a builder that cannot build: the cache and the lock are enough.
    runtime.block_on(server.stop());
    let broken = ToolBuilder::new(root.join("cache")).with_wrapper(vec!["false".into()]);
    let again = runtime
        .block_on(resolve_tools_with(
            &file,
            &spec,
            &root.join("cache"),
            true,
            &config,
            &broken,
        ))
        .unwrap();
    assert_eq!(again[0].artifact.hash, tools[0].artifact.hash);
    std::fs::remove_dir_all(&root).unwrap();
}

/// The package `atlassian` of `ahornblatt-tool-packages` (ADR-0141 stage 2), copied into
/// `tests/fixtures/atlassian-package`, served by a local git server: the entry that replaces the
/// built-in Jira and Confluence tools builds offline and offers the selected tools of the entry.
#[test]
#[ignore = "slow: builds tool code for WASM with cargo"]
fn the_atlassian_package_builds_from_a_local_git_repository_into_the_selected_tools() {
    let root = temp("atlassian");
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/atlassian-package");
    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    files.insert(
        "atlassian/ahornblatt-tools.json".into(),
        std::fs::read(source.join("ahornblatt-tools.json")).unwrap(),
    );
    for entry in std::fs::read_dir(source.join("src")).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap().to_owned();
        files.insert(
            format!("atlassian/src/{name}"),
            std::fs::read(&path).unwrap(),
        );
    }
    let repository = root.join("repo.git");
    let commit = commit_files(&repository, "main", "one", &files).to_string();
    let (server, port) = runtime.block_on(async {
        let server = TestGitServer::start(&repository, None).await;
        let port = server.port();
        (server, port)
    });
    let spec = AgentSpec::from_json(
        &json!({
            "spec_version": 1, "name": "agent",
            "model": { "provider": "ollama", "id": "m" },
            "strategy": { "kind": "single_run" },
            "tool_packages": [{
                "git": format!("http://127.0.0.1:{port}/r.git"),
                "path": "atlassian", "rev": &commit[..7],
                "tools": ["jira_get_issue", "confluence_get_page"],
                "config": { "base_url": "https://acme.atlassian.net" },
                "network": {
                    "jira_get_issue": { "allowed_hosts": ["acme.atlassian.net"], "methods": ["GET"], "headers": { "acme.atlassian.net": { "Authorization": "${basic:ATLASSIAN_EMAIL:ATLASSIAN_API_TOKEN}" } } },
                    "confluence_get_page": { "allowed_hosts": ["acme.atlassian.net"], "methods": ["GET"], "headers": { "acme.atlassian.net": { "Authorization": "${basic:ATLASSIAN_EMAIL:ATLASSIAN_API_TOKEN}" } } }
                }
            }]
        })
        .to_string(),
    )
    .unwrap();
    let tools = runtime
        .block_on(resolve_tools_with(
            &root.join("spec.json"),
            &spec,
            &root.join("cache"),
            false,
            &RegistryConfig::from_env(&MapEnv::default()),
            &ToolBuilder::new(root.join("cache")),
        ))
        .unwrap();
    let mut names: Vec<_> = tools.iter().map(|tool| tool.name.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, ["confluence_get_page", "jira_get_issue"]);
    assert!(tools[0].artifact.bytes.starts_with(b"\0asm"));
    runtime.block_on(server.stop());
    std::fs::remove_dir_all(&root).unwrap();
}
