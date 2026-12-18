//! Per-task packages of a worker (ADR-0142 stage 4, F09.15): a task spec names a package of a
//! catalog by `git` + `path` + `tag`; the worker verifies the SSH-signed tag, checks the module
//! against the digest of the tag message, caches it and gives the tool to that one task.
//! Everything is local: a bare repository with a really signed tag on the test git server, the
//! module on wiremock, the model as an Ollama stand-in.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ahornblatt_git::AllowedSigners;
use ahornblatt_git::testing::{TestGitServer, TestSigner, commit_files, tag_signed_with_message};
use ahornblatt_host::config::MapEnv;
use ahornblatt_host::loader::AgentLoader;
use ahornblatt_server::worker::{self, AuditSink, Releases, Worker, WorkerOptions};
use ahornblatt_spec::WorkerEnvelope;
use ahornblatt_test::TestDir;
use ahornblatt_toolbuild::ToolBuilder;
use ahornblatt_toolpkg::release::{ReleaseLimits, ReleaseResolver, annotation_line};
use ahornblatt_toolpkg::sha256_digest;
use ahornblatt_toolpkg::testing::PONG_MODULE;
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const CATALOG: &str = "https://catalog.test/owner/packages";
const MANIFEST: &str = r#"{"name":"ping","version":"1.0.0","tools":[{"name":"ping","description":"Answers pong.","args":{"type":"object"}}]}"#;

struct Script(Mutex<VecDeque<ResponseTemplate>>);

impl wiremock::Respond for Script {
    fn respond(&self, _: &wiremock::Request) -> ResponseTemplate {
        let mut replies = self.0.lock().unwrap();
        if replies.len() > 1 {
            replies.pop_front().unwrap()
        } else {
            replies.front().unwrap().clone()
        }
    }
}

fn answer(text: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({
        "message": { "role": "assistant", "content": text }, "done": true
    }))
}

fn tool_call(name: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({
        "message": { "role": "assistant", "content": "",
                     "tool_calls": [ { "function": { "name": name, "arguments": {} } } ] },
        "done": true
    }))
}

fn hex(bytes: &[u8]) -> String {
    sha256_digest(bytes)
        .trim_start_matches("sha256:")
        .to_owned()
}

struct Setup {
    url: String,
    git: TestGitServer,
    modules: MockServer,
    llm: MockServer,
    audit: Arc<Mutex<Vec<String>>>,
    work: TestDir,
    repo: std::path::PathBuf,
    commit: git2::Oid,
    signer: TestSigner,
    _dirs: Vec<TestDir>,
}

struct Options {
    fetch_timeout: Duration,
    compile_timeout: Duration,
    signer_in_keys: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            fetch_timeout: Duration::from_secs(10),
            compile_timeout: Duration::from_secs(60),
            signer_in_keys: true,
        }
    }
}

async fn setup(options: Options) -> Setup {
    let dirs = vec![
        TestDir::new("wp-repo"),
        TestDir::new("wp-base"),
        TestDir::new("wp-cache"),
    ];
    let work = TestDir::new("wp-tasks");
    let repo = dirs[0].join("repo.git");
    let files = BTreeMap::from([
        (
            "ping/ahornblatt-tools.json".to_owned(),
            MANIFEST.as_bytes().to_vec(),
        ),
        ("ping/src/ping.rs".to_owned(), b"NEVER FETCHED".to_vec()),
    ]);
    let commit = commit_files(&repo, "main", "one", &files);
    let signer = TestSigner::new();
    let git = TestGitServer::start(&repo, None).await;
    let modules = MockServer::start().await;
    let llm = MockServer::start().await;
    let replies = Script(Mutex::new(
        [tool_call("ping"), answer("it said pong")].into(),
    ));
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .respond_with(replies)
        .mount(&llm)
        .await;
    let resolver = ReleaseResolver::new(
        &dirs[2].join("packages"),
        64 << 20,
        8,
        ReleaseLimits {
            fetch_timeout: options.fetch_timeout,
            max_module_bytes: 1 << 20,
        },
    )
    .unwrap()
    .with_url_rewrite(
        &format!("{CATALOG}/releases/download/"),
        &format!("{}/", modules.uri()),
    )
    .with_url_rewrite(CATALOG, &git.url("r"));
    let keys = if options.signer_in_keys {
        signer.allowed_signers("owner-tags", None)
    } else {
        TestSigner::new().allowed_signers("owner-tags", None)
    };
    let envelope = json!({
        "models": ["ollama:*"], "concurrency": 2, "queue": 2,
        "credentials": ["GITHUB_TOKEN"],
        "package_catalogs": [ { "git": CATALOG, "signers": ["owner-tags"],
                                "packages": { "ping": "^1" } } ]
    });
    let env = Arc::new(MapEnv::new([
        ("OLLAMA_HOST", llm.uri().as_str()),
        ("GITHUB_TOKEN", "ghp_secret_value"),
    ]));
    let audit: Arc<Mutex<Vec<String>>> = Arc::default();
    let sink = Arc::clone(&audit);
    let audit_sink: AuditSink =
        Arc::new(move |line: &str| sink.lock().unwrap().push(line.to_owned()));
    let worker = Worker::new(WorkerOptions {
        name: "research-worker".into(),
        envelope: WorkerEnvelope::parse(&envelope.to_string()).unwrap(),
        loader: AgentLoader::new(ToolBuilder::new(dirs[1].path())).with_env(env.clone()),
        env,
        work_dir: work.path().to_path_buf(),
        audit: audit_sink,
        carried: Vec::new(),
        releases: Some(Releases {
            resolver: Arc::new(resolver),
            signers: AllowedSigners::parse(&keys).unwrap(),
            compile_timeout: options.compile_timeout,
        }),
    })
    .unwrap();
    let router = worker::http::router(worker, "http://worker.test");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    Setup {
        url,
        git,
        modules,
        llm,
        audit,
        work,
        repo,
        commit,
        signer,
        _dirs: dirs,
    }
}

impl Setup {
    /// Signs `ping-v<version>` with the digest line of `module` and serves `served`.
    async fn release(&self, version: &str, module: &[u8], served: &[u8]) {
        let line = annotation_line("ping", "ping.wasm", &hex(module));
        tag_signed_with_message(
            &self.repo,
            &format!("ping-v{version}"),
            self.commit,
            &self.signer,
            &format!("ping {version}\n\n{line}"),
        );
        Mock::given(method("GET"))
            .and(path(format!("/ping-v{version}/ping-ping.wasm")))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(served.to_vec()))
            .mount(&self.modules)
            .await;
    }

    async fn run(&self, task: &Value) -> (u16, Value) {
        let response = reqwest::Client::new()
            .post(format!("{}/run", self.url))
            .json(task)
            .send()
            .await
            .unwrap();
        let status = response.status().as_u16();
        (status, response.json().await.unwrap())
    }

    fn lines(&self) -> Vec<Value> {
        self.audit
            .lock()
            .unwrap()
            .iter()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    async fn module_requests(&self) -> usize {
        self.modules.received_requests().await.unwrap().len()
    }
}

fn task(tag: &str) -> Value {
    json!({
        "spec": {
            "spec_version": 1, "name": "pinger",
            "model": { "provider": "ollama", "id": "m" },
            "tool_packages": [ { "git": CATALOG, "path": "ping", "tag": tag } ],
            "strategy": { "kind": "single_run" }
        },
        "input": "ping please"
    })
}

fn git_fetches(setup: &Setup) -> usize {
    setup
        .git
        .requests()
        .iter()
        .filter(|request| request.line.starts_with("POST") && request.line.contains("upload-pack"))
        .count()
}

#[tokio::test]
async fn a_task_uses_a_package_of_a_signed_tag_and_the_audit_line_names_commit_and_digest() {
    let s = setup(Options::default()).await;
    s.release("1.0.0", PONG_MODULE.as_bytes(), PONG_MODULE.as_bytes())
        .await;

    let (status, reply) = s.run(&task("ping-v1.0.0")).await;

    assert_eq!(status, 200, "{reply}");
    assert_eq!(reply["output"], "it said pong");
    let requests = s.llm.received_requests().await.unwrap();
    let second = String::from_utf8(requests[1].body.clone()).unwrap();
    assert!(second.contains("pong"), "the tool ran: {second}");
    let audit = s.lines();
    let task_line = audit.iter().find(|l| l["event"] == "worker_task").unwrap();
    let released = &task_line["released"][0];
    assert_eq!(released["commit"], s.commit.to_string());
    assert_eq!(released["tag"], "ping-v1.0.0");
    assert_eq!(
        released["modules"]["ping/ping.wasm"],
        hex(PONG_MODULE.as_bytes())
    );
    assert_eq!(released["signer"], s.signer.fingerprint());
    let event = audit
        .iter()
        .find(|l| l["event"] == "worker_package" && l["step"] == "resolved")
        .unwrap();
    assert_eq!(event["task_id"], task_line["task_id"]);
    assert_eq!(event["cached"], false);
    // Nothing is left behind: the task directory is gone and the module server was asked once.
    assert_eq!(std::fs::read_dir(s.work.path()).unwrap().count(), 0);
    assert_eq!(s.module_requests().await, 1);
}

#[tokio::test]
async fn the_second_task_takes_the_module_from_the_cache_but_checks_the_tag_again() {
    let s = setup(Options::default()).await;
    s.release("1.0.0", PONG_MODULE.as_bytes(), PONG_MODULE.as_bytes())
        .await;

    s.run(&task("ping-v1.0.0")).await;
    let (status, _) = s.run(&task("ping-v1.0.0")).await;

    assert_eq!(status, 200);
    assert_eq!(s.module_requests().await, 1);
    assert_eq!(git_fetches(&s), 2);
    let cached: Vec<bool> = s
        .lines()
        .iter()
        .filter(|l| l["event"] == "worker_package" && l["step"] == "resolved")
        .map(|l| l["cached"].as_bool().unwrap())
        .collect();
    assert_eq!(cached, [false, true]);
}

#[tokio::test]
async fn a_tag_of_an_unknown_signer_fails_the_task_not_the_pod() {
    let s = setup(Options {
        signer_in_keys: false,
        ..Options::default()
    })
    .await;
    s.release("1.0.0", PONG_MODULE.as_bytes(), PONG_MODULE.as_bytes())
        .await;

    let (status, reply) = s.run(&task("ping-v1.0.0")).await;

    assert_eq!(status, 502, "{reply}");
    assert_eq!(reply["code"], "package_unavailable");
    assert!(reply["error"].as_str().unwrap().contains("signature"));
    assert_eq!(s.llm.received_requests().await.unwrap().len(), 0);
    assert_eq!(s.module_requests().await, 0);
    let audit = s.lines();
    let line = audit.iter().find(|l| l["event"] == "worker_task").unwrap();
    assert_eq!(line["outcome"], "failed");
    assert_eq!(line["code"], "package_unavailable");
    // The pod is fine: a task without packages still runs.
    let plain = json!({ "spec": { "spec_version": 1, "name": "p",
        "model": { "provider": "ollama", "id": "m" }, "strategy": { "kind": "single_run" } },
        "input": "hi" });
    let (status, _) = s.run(&plain).await;
    assert_eq!(status, 200);
}

#[tokio::test]
async fn a_module_that_is_not_the_signed_one_is_refused() {
    let s = setup(Options::default()).await;
    s.release("1.0.0", PONG_MODULE.as_bytes(), b"(module) tampered")
        .await;

    let (status, reply) = s.run(&task("ping-v1.0.0")).await;

    assert_eq!(status, 502, "{reply}");
    assert_eq!(reply["code"], "package_unavailable");
    assert!(reply["error"].as_str().unwrap().contains("digest"));
    assert_eq!(s.llm.received_requests().await.unwrap().len(), 0);
}

#[tokio::test]
async fn a_tag_outside_the_range_or_a_foreign_repository_is_refused_before_any_fetch() {
    let s = setup(Options::default()).await;
    s.release("2.0.0", PONG_MODULE.as_bytes(), PONG_MODULE.as_bytes())
        .await;

    let (status, reply) = s.run(&task("ping-v2.0.0")).await;
    assert_eq!(status, 422, "{reply}");
    assert_eq!(reply["violations"][0]["pointer"], "/tool_packages/0/tag");

    let mut foreign = task("ping-v1.0.0");
    foreign["spec"]["tool_packages"][0]["git"] = json!("https://elsewhere.test/other/packages");
    let (status, reply) = s.run(&foreign).await;
    assert_eq!(status, 422, "{reply}");
    assert_eq!(reply["violations"][0]["pointer"], "/tool_packages/0/git");

    assert_eq!(git_fetches(&s), 0);
    assert_eq!(s.module_requests().await, 0);
}

#[tokio::test]
async fn a_slow_module_server_fails_the_task_with_package_unavailable() {
    let s = setup(Options {
        fetch_timeout: Duration::from_millis(500),
        ..Options::default()
    })
    .await;
    let line = annotation_line("ping", "ping.wasm", &hex(PONG_MODULE.as_bytes()));
    tag_signed_with_message(&s.repo, "ping-v1.0.0", s.commit, &s.signer, &line);
    Mock::given(method("GET"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_bytes(PONG_MODULE.as_bytes().to_vec())
                .set_delay(Duration::from_secs(5)),
        )
        .mount(&s.modules)
        .await;
    let started = std::time::Instant::now();

    let (status, reply) = s.run(&task("ping-v1.0.0")).await;

    assert!(started.elapsed() < Duration::from_secs(4));
    assert_eq!(status, 502, "{reply}");
    assert_eq!(reply["code"], "package_unavailable");
}

// Compiling blocks a thread: only a runtime with another thread can run the clock beside it, as
// in production.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn compiling_too_long_fails_the_task_with_package_unavailable() {
    let s = setup(Options {
        compile_timeout: Duration::from_millis(1),
        ..Options::default()
    })
    .await;
    s.release("1.0.0", PONG_MODULE.as_bytes(), PONG_MODULE.as_bytes())
        .await;

    let (status, reply) = s.run(&task("ping-v1.0.0")).await;

    assert_eq!(status, 502, "{reply}");
    assert_eq!(reply["code"], "package_unavailable");
    assert!(
        reply["error"]
            .as_str()
            .unwrap()
            .contains("compile_timeout_s")
    );
}

#[tokio::test]
async fn secrets_do_not_appear_in_audit_lines_or_answers() {
    let s = setup(Options::default()).await;
    s.release("1.0.0", PONG_MODULE.as_bytes(), PONG_MODULE.as_bytes())
        .await;

    let (_, reply) = s.run(&task("ping-v1.0.0")).await;

    let everything = format!("{reply}{}", s.audit.lock().unwrap().join("\n"));
    assert!(!everything.contains("ghp_secret_value"));
}
