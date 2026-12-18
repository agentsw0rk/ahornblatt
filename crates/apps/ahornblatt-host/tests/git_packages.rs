//! `tool_packages` with git sources through the host: fetched from a local git server, built
//! with the real tool build, locked, then used offline from the cache.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ahornblatt_git::testing::{TestGitServer, commit_files};
use ahornblatt_host::config::{MapEnv, RegistryConfig};
use ahornblatt_host::packages::resolve_tools_with;
use ahornblatt_host::tool_network::runtime_for;
use ahornblatt_spec::{AgentSpec, AgentSpecExt};
use ahornblatt_toolbuild::ToolBuilder;
use ahornblatt_tools::{ToolDescriptor, ToolRuntime};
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

/// The package `fetch` of `ahornblatt-tool-packages` (ADR-0141 stage 4), copied into
/// `tests/fixtures/fetch-package`, served by a local git server: the entry that replaces the
/// built-in fetch tool builds offline, takes its hosts from the grant of the spec and reads a
/// granted host but no other.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "slow: builds tool code for WASM with cargo"]
async fn the_fetch_package_builds_from_a_local_git_repository_and_serves_a_granted_host() {
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let root = temp("fetch");
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fetch-package");
    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    files.insert(
        "fetch/ahornblatt-tools.json".into(),
        std::fs::read(source.join("ahornblatt-tools.json")).unwrap(),
    );
    for entry in std::fs::read_dir(source.join("src")).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap().to_owned();
        files.insert(format!("fetch/src/{name}"), std::fs::read(&path).unwrap());
    }
    let repository = root.join("repo.git");
    let commit = commit_files(&repository, "main", "one", &files).to_string();
    let server = TestGitServer::start(&repository, None).await;
    let docs = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/page"))
        .and(header("authorization", "Bearer tok-1"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(
            "<html><body><h1>Title</h1><p>Hello <b>world</b></p></body></html>",
            "text/html",
        ))
        .mount(&docs)
        .await;
    let spec = AgentSpec::from_json(
        &json!({
            "spec_version": 1, "name": "agent",
            "model": { "provider": "ollama", "id": "m" },
            "strategy": { "kind": "single_run" },
            "tool_packages": [{
                "git": format!("http://127.0.0.1:{}/r.git", server.port()),
                "path": "fetch", "rev": &commit[..7],
                "network": { "fetch": {
                    "allowed_hosts": ["127.0.0.1"], "insecure_http": ["127.0.0.1"],
                    "methods": ["GET"],
                    "headers": { "127.0.0.1": { "Authorization": "Bearer ${DOCS_TOKEN}" } }
                } }
            }]
        })
        .to_string(),
    )
    .unwrap();
    let cache = root.join("cache");
    let builder = ToolBuilder::new(cache.clone());
    let tools = resolve_tools_with(
        &root.join("spec.json"),
        &spec,
        &cache,
        false,
        &RegistryConfig::from_env(&MapEnv::default()),
        &builder,
    )
    .await
    .unwrap();
    assert_eq!(tools[0].name, "fetch");
    assert_eq!(
        tools[0].network.as_ref().unwrap().allowed_hosts,
        ["127.0.0.1"]
    );

    let env = MapEnv::new([("DOCS_TOKEN", "tok-1")]);
    let runtime = runtime_for(&spec, &tools, &env).await.unwrap();
    let tool = runtime
        .instantiate_limited(
            &tools[0].artifact,
            ToolDescriptor {
                name: "fetch".into(),
                description: "t".into(),
                parameters: json!({ "type": "object" }),
            },
            &tools[0].limits,
        )
        .unwrap();
    let answer = tool
        .call_json(json!({ "url": format!("{}/page", docs.uri()) }))
        .await
        .unwrap();
    assert!(answer.starts_with("HTTP 200"), "{answer}");
    assert!(
        answer.contains("Title") && answer.contains("Hello world"),
        "{answer}"
    );
    assert!(!answer.contains("<b>"), "{answer}");

    let error = tool
        .call_json(json!({ "url": "https://evil.example/" }))
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("is not in allowed_hosts"), "{error}");
    server.stop().await;
    std::fs::remove_dir_all(&root).unwrap();
}

/// The package github of ahornblatt-tool-packages (ADR-0141 stage 5), copied into
/// tests/fixtures/github-package, served by a local git server: the package builds offline from its
/// sources and a tool reaches the fake API host of the grant with the headers of the grant, but no
/// other host. The test replaces the declared host api.github.com by the fake one in its copy of the
/// manifest, and allows plain http for it, because a grant is narrowed to the declaration.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "slow: builds tool code for WASM with cargo"]
async fn the_github_package_builds_from_a_local_git_repository_and_reaches_a_granted_host() {
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let root = temp("github");
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/github-package");
    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let manifest = std::fs::read_to_string(source.join("ahornblatt-tools.json")).unwrap();
    assert!(manifest.contains("api.github.com"));
    let mut manifest: serde_json::Value =
        serde_json::from_str(&manifest.replace("api.github.com", "127.0.0.1")).unwrap();
    for tool in manifest["tools"].as_array_mut().unwrap() {
        tool["network"]["insecure_http"] = json!(["127.0.0.1"]);
    }
    files.insert(
        "github/ahornblatt-tools.json".into(),
        manifest.to_string().into_bytes(),
    );
    for entry in std::fs::read_dir(source.join("src")).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap().to_owned();
        files.insert(format!("github/src/{name}"), std::fs::read(&path).unwrap());
    }
    let repository = root.join("repo.git");
    let commit = commit_files(&repository, "main", "one", &files).to_string();
    let server = TestGitServer::start(&repository, None).await;
    let api = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/repos/acme/app/issues/12"))
        .and(header("authorization", "Bearer tok-1"))
        .and(header("x-github-api-version", "2022-11-28"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "title": "It breaks", "state": "open", "user": { "login": "ann" }, "comments": 0,
            "html_url": "https://github.com/acme/app/issues/12", "body": "Steps"
        })))
        .mount(&api)
        .await;
    let grant = json!({
        "allowed_hosts": ["127.0.0.1"], "insecure_http": ["127.0.0.1"], "methods": ["GET"],
        "headers": { "127.0.0.1": {
            "Authorization": "Bearer ${GITHUB_TOKEN}",
            "Accept": "application/vnd.github+json",
            "X-GitHub-Api-Version": "2022-11-28"
        } }
    });
    let spec = AgentSpec::from_json(
        &json!({
            "spec_version": 1, "name": "agent",
            "model": { "provider": "ollama", "id": "m" },
            "strategy": { "kind": "single_run" },
            "tool_packages": [{
                "git": format!("http://127.0.0.1:{}/r.git", server.port()),
                "path": "github", "rev": &commit[..7],
                "tools": ["github_get_issue"],
                "config": { "base_url": api.uri() },
                "network": { "github_get_issue": grant }
            }]
        })
        .to_string(),
    )
    .unwrap();
    let cache = root.join("cache");
    let tools = resolve_tools_with(
        &root.join("spec.json"),
        &spec,
        &cache,
        false,
        &RegistryConfig::from_env(&MapEnv::default()),
        &ToolBuilder::new(cache.clone()),
    )
    .await
    .unwrap();
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].name, "github_get_issue");

    let env = MapEnv::new([("GITHUB_TOKEN", "tok-1")]);
    let runtime = runtime_for(&spec, &tools, &env).await.unwrap();
    let tool = runtime
        .instantiate_limited(
            &tools[0].artifact,
            ToolDescriptor {
                name: "github_get_issue".into(),
                description: "t".into(),
                parameters: json!({ "type": "object" }),
            },
            &tools[0].limits,
        )
        .unwrap();
    let tool = ahornblatt_tools::ConfiguredTool::wrap(tool, tools[0].config.clone().unwrap());
    let answer = tool
        .call_json(json!({ "owner": "acme", "repo": "app", "number": 12 }))
        .await
        .unwrap();
    assert!(
        answer.starts_with("#12 It breaks [open, issue]"),
        "{answer}"
    );

    let error = tool
        .call_json(json!({ "owner": "acme", "repo": "app", "number": 13 }))
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("404"), "{error}");
    server.stop().await;
    std::fs::remove_dir_all(&root).unwrap();
}
