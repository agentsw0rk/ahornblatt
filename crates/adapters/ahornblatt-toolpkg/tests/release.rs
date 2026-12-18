//! Per-task packages from signed release tags (ADR-0142 stage 4): a local bare repository with a
//! really SSH-signed tag served by the test git server, the modules from a local HTTP server.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ahornblatt_git::AllowedSigners;
use ahornblatt_git::testing::{
    TestGitServer, TestSigner, commit_files, tag, tag_signed_with_message,
};
use ahornblatt_toolpkg::release::{
    ReleaseCatalog, ReleaseEvent, ReleaseLimits, ReleaseResolver, annotation_line,
    parse_annotations,
};
use ahornblatt_toolpkg::sha256_digest;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const CATALOG: &str = "https://catalog.test/owner/packages";
const MANIFEST: &str = r#"{"name":"fetch","version":"1.0.0","tools":[{"name":"fetch","description":"d","args":{"type":"object"}}]}"#;

fn directory(name: &str) -> PathBuf {
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("release-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn hex(bytes: &[u8]) -> String {
    sha256_digest(bytes)
        .trim_start_matches("sha256:")
        .to_owned()
}

struct Fixture {
    repo: PathBuf,
    signer: TestSigner,
    git: TestGitServer,
    modules: MockServer,
    commit: git2::Oid,
    cache: PathBuf,
    events: Arc<Mutex<Vec<ReleaseEvent>>>,
}

impl Fixture {
    async fn new(name: &str) -> Self {
        let root = directory(name);
        let repo = root.join("repo.git");
        let files = BTreeMap::from([
            (
                "fetch/ahornblatt-tools.json".to_owned(),
                MANIFEST.as_bytes().to_vec(),
            ),
            (
                "fetch/src/fetch.rs".to_owned(),
                b"SOURCE MUST NOT BE FETCHED".to_vec(),
            ),
        ]);
        let commit = commit_files(&repo, "main", "one", &files);
        Self {
            git: TestGitServer::start(&repo, None).await,
            repo,
            signer: TestSigner::new(),
            modules: MockServer::start().await,
            commit,
            cache: root.join("cache"),
            events: Arc::default(),
        }
    }

    fn catalog(&self) -> ReleaseCatalog {
        let signers =
            AllowedSigners::parse(&self.signer.allowed_signers("owner-tags", None)).unwrap();
        ReleaseCatalog {
            git: CATALOG.to_owned(),
            signers: signers.named(&["owner-tags".to_owned()]),
            packages: None,
            module_url: None,
        }
    }

    fn resolver(
        &self,
        max_bytes: u64,
        max_packages: usize,
        limits: ReleaseLimits,
    ) -> Arc<ReleaseResolver> {
        let events = Arc::clone(&self.events);
        Arc::new(
            ReleaseResolver::new(&self.cache, max_bytes, max_packages, limits)
                .unwrap()
                .with_url_rewrite(
                    &format!("{CATALOG}/releases/download/"),
                    &format!("{}/", self.modules.uri()),
                )
                .with_url_rewrite(CATALOG, &self.git.url("r"))
                .with_observer(Arc::new(move |event| {
                    events.lock().unwrap().push(event.clone())
                })),
        )
    }

    /// Signs the tag `fetch-v<version>` with the digest line of `module`.
    fn release(&self, version: &str, module: &[u8]) {
        let line = annotation_line("fetch", "fetch.wasm", &hex(module));
        tag_signed_with_message(
            &self.repo,
            &format!("fetch-v{version}"),
            self.commit,
            &self.signer,
            &format!("fetch {version}\n\n{line}"),
        );
    }

    async fn serve(&self, version: &str, module: &[u8]) {
        Mock::given(method("GET"))
            .and(path(format!("/fetch-v{version}/fetch-fetch.wasm")))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(module.to_vec()))
            .mount(&self.modules)
            .await;
    }

    async fn module_requests(&self) -> usize {
        self.modules.received_requests().await.unwrap().len()
    }
}

#[test]
fn the_annotation_line_round_trips() {
    let line = annotation_line("tools/fetch/", "fetch.wasm", &hex(b"x"));
    assert!(line.starts_with("ahornblatt-module: tools/fetch/fetch.wasm sha256:"));
    let parsed = parse_annotations(&format!("release\n\n{line}\n")).unwrap();
    assert_eq!(parsed["tools/fetch/fetch.wasm"], hex(b"x"));
    assert!(parse_annotations("ahornblatt-module: a sha256:xyz").is_err());
    assert!(parse_annotations("ahornblatt-module: a").is_err());
}

#[tokio::test]
async fn a_signed_tag_with_a_matching_digest_gives_the_package() {
    let f = Fixture::new("ok").await;
    f.release("1.0.0", b"module bytes");
    f.serve("1.0.0", b"module bytes").await;
    let resolver = f.resolver(1 << 20, 8, ReleaseLimits::default());
    let package = resolver
        .resolve(&f.catalog(), "fetch", "fetch-v1.0.0")
        .await
        .unwrap();
    assert_eq!(package.origin.commit, f.commit.to_string());
    assert_eq!(package.origin.signer, f.signer.fingerprint());
    assert_eq!(
        package.origin.modules["fetch/fetch.wasm"],
        hex(b"module bytes")
    );
    assert_eq!(package.package.modules["fetch.wasm"].bytes, b"module bytes");
    assert!(!package.origin.cached);
}

#[tokio::test]
async fn an_unsigned_a_lightweight_and_a_foreign_tag_are_refused() {
    let f = Fixture::new("refused").await;
    f.serve("1.0.0", b"m").await;
    f.serve("1.1.0", b"m").await;
    f.serve("1.2.0", b"m").await;
    tag(&f.repo, "fetch-v1.0.0", f.commit, true);
    tag(&f.repo, "fetch-v1.1.0", f.commit, false);
    let stranger = TestSigner::new();
    let line = annotation_line("fetch", "fetch.wasm", &hex(b"m"));
    tag_signed_with_message(&f.repo, "fetch-v1.2.0", f.commit, &stranger, &line);
    let resolver = f.resolver(1 << 20, 8, ReleaseLimits::default());
    for version in ["1.0.0", "1.1.0", "1.2.0"] {
        let error = resolver
            .resolve(&f.catalog(), "fetch", &format!("fetch-v{version}"))
            .await
            .unwrap_err();
        assert!(error.0.contains("signature"), "{version}: {error}");
    }
    assert_eq!(
        f.module_requests().await,
        0,
        "nothing is downloaded before the signature holds"
    );
}

#[tokio::test]
async fn a_tampered_module_is_refused() {
    let f = Fixture::new("tampered").await;
    f.release("1.0.0", b"the signed module");
    f.serve("1.0.0", b"another module").await;
    let resolver = f.resolver(1 << 20, 8, ReleaseLimits::default());
    let error = resolver
        .resolve(&f.catalog(), "fetch", "fetch-v1.0.0")
        .await
        .unwrap_err();
    assert!(error.0.contains("digest"), "{error}");
}

#[tokio::test]
async fn a_tag_without_a_digest_line_is_refused() {
    let f = Fixture::new("noline").await;
    tag_signed_with_message(
        &f.repo,
        "fetch-v1.0.0",
        f.commit,
        &f.signer,
        "no digest here",
    );
    f.serve("1.0.0", b"m").await;
    let resolver = f.resolver(1 << 20, 8, ReleaseLimits::default());
    let error = resolver
        .resolve(&f.catalog(), "fetch", "fetch-v1.0.0")
        .await
        .unwrap_err();
    assert!(error.0.contains("tag message"), "{error}");
}

#[tokio::test]
async fn the_allow_list_and_the_tag_shape_are_checked_again() {
    let f = Fixture::new("allow").await;
    f.release("2.0.0", b"m");
    f.serve("2.0.0", b"m").await;
    let resolver = f.resolver(1 << 20, 8, ReleaseLimits::default());
    let mut catalog = f.catalog();
    catalog.packages = Some(BTreeMap::from([("fetch".to_owned(), "^1".to_owned())]));
    let outside = resolver
        .resolve(&catalog, "fetch", "fetch-v2.0.0")
        .await
        .unwrap_err();
    assert!(outside.0.contains("outside the allowed range"), "{outside}");
    catalog.packages = Some(BTreeMap::from([("other".to_owned(), "^1".to_owned())]));
    let unlisted = resolver
        .resolve(&catalog, "fetch", "fetch-v2.0.0")
        .await
        .unwrap_err();
    assert!(unlisted.0.contains("allow-list"), "{unlisted}");
    let shape = resolver
        .resolve(&f.catalog(), "fetch", "v2.0.0")
        .await
        .unwrap_err();
    assert!(shape.0.contains("<package>-vX.Y.Z"), "{shape}");
    let folder = resolver
        .resolve(&f.catalog(), "other", "fetch-v2.0.0")
        .await
        .unwrap_err();
    assert!(folder.0.contains("path"), "{folder}");
    assert_eq!(f.module_requests().await, 0);
}

#[tokio::test]
async fn the_second_resolution_comes_from_the_cache_and_verifies_the_tag_again() {
    let f = Fixture::new("cache").await;
    f.release("1.0.0", b"module bytes");
    f.serve("1.0.0", b"module bytes").await;
    let resolver = f.resolver(1 << 20, 8, ReleaseLimits::default());
    resolver
        .resolve(&f.catalog(), "fetch", "fetch-v1.0.0")
        .await
        .unwrap();
    let again = resolver
        .resolve(&f.catalog(), "fetch", "fetch-v1.0.0")
        .await
        .unwrap();
    assert!(again.origin.cached);
    assert_eq!(f.module_requests().await, 1);
    let events = f.events.lock().unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, ReleaseEvent::Verified { .. }))
            .count(),
        2
    );
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, ReleaseEvent::CacheHit { .. }))
            .count(),
        1
    );
}

#[tokio::test]
async fn a_damaged_cache_entry_is_fetched_again() {
    let f = Fixture::new("damaged").await;
    f.release("1.0.0", b"module bytes");
    f.serve("1.0.0", b"module bytes").await;
    let resolver = f.resolver(1 << 20, 8, ReleaseLimits::default());
    resolver
        .resolve(&f.catalog(), "fetch", "fetch-v1.0.0")
        .await
        .unwrap();
    for entry in std::fs::read_dir(&f.cache).unwrap() {
        std::fs::write(entry.unwrap().path().join("fetch.wasm"), b"damaged").unwrap();
    }
    let again = resolver
        .resolve(&f.catalog(), "fetch", "fetch-v1.0.0")
        .await
        .unwrap();
    assert!(!again.origin.cached);
    assert_eq!(again.package.modules["fetch.wasm"].bytes, b"module bytes");
}

#[tokio::test]
async fn the_least_recently_used_entry_leaves_when_max_packages_is_reached() {
    let f = Fixture::new("lru").await;
    for (version, bytes) in [
        ("1.0.0", &b"one"[..]),
        ("1.1.0", b"two"),
        ("1.2.0", b"three"),
    ] {
        f.release(version, bytes);
        f.serve(version, bytes).await;
    }
    let resolver = f.resolver(1 << 20, 2, ReleaseLimits::default());
    let catalog = f.catalog();
    resolver
        .resolve(&catalog, "fetch", "fetch-v1.0.0")
        .await
        .unwrap();
    resolver
        .resolve(&catalog, "fetch", "fetch-v1.1.0")
        .await
        .unwrap();
    // 1.0.0 is used again, so 1.1.0 is the oldest when 1.2.0 arrives.
    assert!(
        resolver
            .resolve(&catalog, "fetch", "fetch-v1.0.0")
            .await
            .unwrap()
            .origin
            .cached
    );
    resolver
        .resolve(&catalog, "fetch", "fetch-v1.2.0")
        .await
        .unwrap();
    assert_eq!(std::fs::read_dir(&f.cache).unwrap().count(), 2);
    assert!(
        f.events
            .lock()
            .unwrap()
            .iter()
            .any(|e| matches!(e, ReleaseEvent::Evicted { entries: 1 }))
    );
    assert!(
        resolver
            .resolve(&catalog, "fetch", "fetch-v1.0.0")
            .await
            .unwrap()
            .origin
            .cached
    );
    assert!(
        !resolver
            .resolve(&catalog, "fetch", "fetch-v1.1.0")
            .await
            .unwrap()
            .origin
            .cached
    );
}

#[tokio::test]
async fn the_cache_keeps_to_max_bytes() {
    let f = Fixture::new("bytes").await;
    for (version, bytes) in [("1.0.0", &b"12345678"[..]), ("1.1.0", b"abcdefgh")] {
        f.release(version, bytes);
        f.serve(version, bytes).await;
    }
    let resolver = f.resolver(10, 8, ReleaseLimits::default());
    let catalog = f.catalog();
    resolver
        .resolve(&catalog, "fetch", "fetch-v1.0.0")
        .await
        .unwrap();
    resolver
        .resolve(&catalog, "fetch", "fetch-v1.1.0")
        .await
        .unwrap();
    assert_eq!(std::fs::read_dir(&f.cache).unwrap().count(), 1);
}

#[tokio::test]
async fn two_concurrent_tasks_share_one_fetch() {
    let f = Fixture::new("flight").await;
    f.release("1.0.0", b"module bytes");
    Mock::given(method("GET"))
        .and(path("/fetch-v1.0.0/fetch-fetch.wasm"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_bytes(b"module bytes".to_vec())
                .set_delay(Duration::from_millis(300)),
        )
        .mount(&f.modules)
        .await;
    let resolver = f.resolver(1 << 20, 8, ReleaseLimits::default());
    let catalog = f.catalog();
    let (a, b) = tokio::join!(
        resolver.resolve(&catalog, "fetch", "fetch-v1.0.0"),
        resolver.resolve(&catalog, "fetch", "fetch-v1.0.0"),
    );
    assert_eq!(a.unwrap().origin.commit, b.unwrap().origin.commit);
    assert_eq!(f.module_requests().await, 1);
    let upload_pack = f
        .git
        .requests()
        .iter()
        .filter(|r| r.line.starts_with("POST") && r.line.contains("git-upload-pack"))
        .count();
    assert_eq!(upload_pack, 1, "one git fetch for both tasks");
}

#[tokio::test]
async fn a_slow_module_server_runs_into_the_fetch_timeout() {
    let f = Fixture::new("slow").await;
    f.release("1.0.0", b"m");
    Mock::given(method("GET"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_bytes(b"m".to_vec())
                .set_delay(Duration::from_secs(5)),
        )
        .mount(&f.modules)
        .await;
    let limits = ReleaseLimits {
        fetch_timeout: Duration::from_millis(500),
        ..ReleaseLimits::default()
    };
    let resolver = f.resolver(1 << 20, 8, limits);
    let started = std::time::Instant::now();
    let error = resolver
        .resolve(&f.catalog(), "fetch", "fetch-v1.0.0")
        .await
        .unwrap_err();
    assert!(started.elapsed() < Duration::from_secs(3));
    assert!(error.0.contains("download"), "{error}");
}

#[tokio::test]
async fn a_module_over_max_module_bytes_is_refused() {
    let f = Fixture::new("big").await;
    f.release("1.0.0", b"0123456789");
    f.serve("1.0.0", b"0123456789").await;
    let limits = ReleaseLimits {
        max_module_bytes: 4,
        ..ReleaseLimits::default()
    };
    let resolver = f.resolver(1 << 20, 8, limits);
    let error = resolver
        .resolve(&f.catalog(), "fetch", "fetch-v1.0.0")
        .await
        .unwrap_err();
    assert!(error.0.contains("max_module_bytes"), "{error}");
}

#[tokio::test]
async fn only_the_git_host_and_the_module_url_are_asked() {
    let f = Fixture::new("hosts").await;
    f.release("1.0.0", b"m");
    f.serve("1.0.0", b"m").await;
    let resolver = f.resolver(1 << 20, 8, ReleaseLimits::default());
    resolver
        .resolve(&f.catalog(), "fetch", "fetch-v1.0.0")
        .await
        .unwrap();
    let asked: Vec<String> = f
        .modules
        .received_requests()
        .await
        .unwrap()
        .iter()
        .map(|r| r.url.path().to_owned())
        .collect();
    assert_eq!(asked, vec!["/fetch-v1.0.0/fetch-fetch.wasm".to_owned()]);
    for entry in std::fs::read_dir(&f.cache).unwrap() {
        let names: Vec<String> = std::fs::read_dir(entry.unwrap().path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert!(
            names.iter().all(|n| n == "fetch.wasm" || n == "used"),
            "{names:?}"
        );
    }
}

#[tokio::test]
async fn a_released_package_becomes_the_tools_of_the_spec_entry() {
    let f = Fixture::new("tools").await;
    f.release("1.0.0", b"module bytes");
    f.serve("1.0.0", b"module bytes").await;
    let resolver = f.resolver(1 << 20, 8, ReleaseLimits::default());
    let package = resolver
        .resolve(&f.catalog(), "fetch", "fetch-v1.0.0")
        .await
        .unwrap();
    let spec = ahornblatt_spec::AgentSpec::parse(
        &serde_json::json!({ "spec_version": 1, "name": "t", "model": { "provider": "ollama", "id": "m" },
            "tool_packages": [ { "git": CATALOG, "path": "fetch", "tag": "fetch-v1.0.0", "as": { "fetch": "get" } } ] })
        .to_string(),
    )
    .unwrap();
    let key = ahornblatt_toolpkg::release::package_key(&spec.tool_packages[0]).unwrap();
    let tools = ahornblatt_toolpkg::release::resolved_tools(
        &spec,
        &BTreeMap::from([(key, package.package.clone())]),
    )
    .unwrap();
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].name, "get");
    assert_eq!(tools[0].artifact.bytes, b"module bytes");
}

#[tokio::test]
async fn what_the_release_tool_writes_is_accepted_by_the_resolver() {
    use ahornblatt_toolpkg::PackedPackage;
    use ahornblatt_toolpkg::release::release_assets;
    use ahornblatt_tools::PackageManifest;

    let f = Fixture::new("tool").await;
    let manifest = PackageManifest::from_source_json(MANIFEST).unwrap();
    let modules = BTreeMap::from([("fetch.wasm".to_owned(), b"built module".to_vec())]);
    let packed = PackedPackage::new(&manifest, &modules, None).unwrap();

    let release = release_assets(&packed.package().unwrap(), "fetch");

    assert_eq!(
        release.assets.keys().collect::<Vec<_>>(),
        ["fetch-fetch.wasm"]
    );
    assert_eq!(release.annotations.len(), 1);
    tag_signed_with_message(
        &f.repo,
        "fetch-v1.0.0",
        f.commit,
        &f.signer,
        &format!("fetch 1.0.0\n\n{}", release.annotations.join("\n")),
    );
    f.serve("1.0.0", &release.assets["fetch-fetch.wasm"]).await;
    let resolver = f.resolver(1 << 20, 8, ReleaseLimits::default());
    let package = resolver
        .resolve(&f.catalog(), "fetch", "fetch-v1.0.0")
        .await
        .unwrap();
    assert_eq!(package.package.modules["fetch.wasm"].bytes, b"built module");
}
