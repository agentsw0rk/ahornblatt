//! Per-task tool packages from signed release tags (ADR-0142 stage 4, F09.15): a package that
//! is published as a **prebuilt module** next to a signed git tag, never built in the worker.
//!
//! The one trust root is the SSH signature of the annotated tag `<package>-vX.Y.Z`: its message
//! carries one line per module, `ahornblatt-module: <path>/<module file> sha256:<hex>`, and the
//! downloaded bytes must have exactly that digest. What is fetched from git is the declaration
//! `<path>/ahornblatt-tools.json` of the tagged commit and nothing else; the modules come from
//! the module URL (below) and nowhere else.
//!
//! Module URL: `module_url` of the catalog with `{tag}` and `{file}` replaced, default
//! `<git url without .git>/releases/download/{tag}/{file}` (the layout of GitHub, Gitea and
//! Forgejo releases). `{file}` is the release asset name `<package>-<module file>`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use ahornblatt_git::{AllowedSigners, FetchRequest, SignatureError, Wanted, fetch_files};
use ahornblatt_spec::VersionRange;
use ahornblatt_tools::{MANIFEST_FILE, PackageManifest};
use tokio::sync::broadcast;

use crate::{Package, PackedPackage, sha256_digest};

/// The prefix of a module line in the message of a release tag.
pub const MODULE_LINE_PREFIX: &str = "ahornblatt-module:";

/// The annotation line for one module of the package in folder `path`:
/// `ahornblatt-module: <path>/<module> sha256:<hex>`.
pub fn annotation_line(path: &str, module: &str, sha256_hex: &str) -> String {
    format!(
        "{MODULE_LINE_PREFIX} {}/{module} sha256:{sha256_hex}",
        path.trim_matches('/')
    )
}

/// The CI workflow template for package repositories (`ahornblatt-tools release --workflow`).
pub const RELEASE_WORKFLOW: &str = include_str!("../templates/release-workflow.yml");

/// What a release of the package in folder `path` consists of: the module files named as the
/// release assets the resolver downloads (`<package>-<module file>`) and the lines for the tag
/// message (one per module).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseAssets {
    /// Asset name -> module bytes.
    pub assets: BTreeMap<String, Vec<u8>>,
    /// The `ahornblatt-module:` lines, in module order.
    pub annotations: Vec<String>,
}

/// The release files of a packed package (the build is the one of `ahornblatt-tools pack`, so the
/// same sources give the same digests).
pub fn release_assets(package: &Package, path: &str) -> ReleaseAssets {
    let mut assets = BTreeMap::new();
    let mut annotations = Vec::new();
    for (file, module) in &package.modules {
        let hex = module.digest.trim_start_matches("sha256:");
        annotations.push(annotation_line(path, file, hex));
        assets.insert(
            format!("{}-{file}", package.manifest.name),
            module.bytes.clone(),
        );
    }
    ReleaseAssets {
        assets,
        annotations,
    }
}

/// The module digests a tag message announces: `<path>/<module>` → hex SHA-256. A module named
/// twice with different digests is an error.
pub fn parse_annotations(message: &str) -> Result<BTreeMap<String, String>, String> {
    let mut modules = BTreeMap::new();
    for line in message.lines() {
        let Some(rest) = line.strip_prefix(MODULE_LINE_PREFIX) else {
            continue;
        };
        let mut parts = rest.split_whitespace();
        let (Some(file), Some(digest), None) = (parts.next(), parts.next(), parts.next()) else {
            return Err(format!(
                "`{line}`: expected `{MODULE_LINE_PREFIX} <path>/<module> sha256:<hex>`"
            ));
        };
        let hex = digest
            .strip_prefix("sha256:")
            .filter(|hex| {
                hex.len() == 64 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            })
            .ok_or_else(|| {
                format!("`{line}`: the digest must be `sha256:` and 64 lower-case hex digits")
            })?;
        if let Some(earlier) = modules.insert(file.to_owned(), hex.to_owned())
            && earlier != hex
        {
            return Err(format!(
                "the module `{file}` has two different digests in the tag message"
            ));
        }
    }
    Ok(modules)
}

/// A catalog as the resolver needs it: the repository, the keys that may sign its tags (already
/// selected by name), the allow-list and where the modules are published.
#[derive(Debug, Clone)]
pub struct ReleaseCatalog {
    /// Repository URL as the envelope and the task spec write it.
    pub git: String,
    /// The signers of the catalog.
    pub signers: AllowedSigners,
    /// Package name → version range; `None` allows every package.
    pub packages: Option<BTreeMap<String, String>>,
    /// Module URL template with `{tag}` and `{file}`; `None` is the release layout of the host.
    pub module_url: Option<String>,
}

impl ReleaseCatalog {
    /// Checks `path` and `tag` against the catalog: `<package>-vX.Y.Z`, `path` ending in the
    /// package name, package and version inside the allow-list. Returns `(package, version)`.
    pub fn check_reference(&self, path: &str, tag: &str) -> Result<(String, String), String> {
        let (name, version) = tag
            .rsplit_once("-v")
            .ok_or_else(|| format!("tag '{tag}' does not look like `<package>-vX.Y.Z`"))?;
        let folder = path
            .trim_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or_default();
        if folder != name {
            return Err(format!(
                "`path` must end in the package '{name}' named by the tag (it ends in '{folder}')"
            ));
        }
        if let Some(packages) = &self.packages {
            let range = packages
                .get(name)
                .ok_or_else(|| format!("package '{name}' is not in the catalog's allow-list"))?;
            let inside = VersionRange::parse(range).is_ok_and(|range| range.matches(version));
            if !inside {
                return Err(format!(
                    "version {version} of '{name}' is outside the allowed range '{range}'"
                ));
            }
        }
        Ok((name.to_owned(), version.to_owned()))
    }

    fn module_url_for(&self, tag: &str, file: &str) -> String {
        let template = self.module_url.clone().unwrap_or_else(|| {
            let base = self.git.trim_end_matches('/');
            let base = base.strip_suffix(".git").unwrap_or(base);
            format!("{base}/releases/download/{{tag}}/{{file}}")
        });
        template.replace("{tag}", tag).replace("{file}", file)
    }
}

/// Time and size limits of one package.
#[derive(Debug, Clone, Copy)]
pub struct ReleaseLimits {
    /// For the git fetch and the module downloads together.
    pub fetch_timeout: Duration,
    /// Largest module (and declaration) in bytes.
    pub max_module_bytes: u64,
}

impl Default for ReleaseLimits {
    fn default() -> Self {
        Self {
            fetch_timeout: Duration::from_secs(30),
            max_module_bytes: 8 * 1024 * 1024,
        }
    }
}

/// Where a package came from, for the audit line and the events.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseOrigin {
    pub git: String,
    pub path: String,
    pub tag: String,
    /// The full commit the tag points to.
    pub commit: String,
    /// `<path>/<module>` → hex SHA-256, as the signed tag announced.
    pub modules: BTreeMap<String, String>,
    /// `SHA256:…` fingerprint of the key that signed the tag.
    pub signer: String,
    /// Whether the verified module bytes came from the cache.
    pub cached: bool,
}

/// A verified package and its origin.
#[derive(Debug, Clone)]
pub struct ReleasePackage {
    pub package: Package,
    pub origin: ReleaseOrigin,
}

/// Why a per-task package is unavailable; the text names the step and never a secret.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct ReleaseError(pub String);

/// A step of the resolution, reported to the observer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReleaseEvent {
    /// The tag was fetched and its signature verified.
    Verified {
        git: String,
        tag: String,
        commit: String,
        signer: String,
    },
    /// The modules were downloaded and matched their digests.
    Downloaded { tag: String, bytes: u64 },
    /// The modules came from the cache.
    CacheHit { tag: String, commit: String },
    /// Entries left the cache to make room.
    Evicted { entries: usize },
}

/// Receives the steps of the resolution.
pub type ReleaseObserver = Arc<dyn Fn(&ReleaseEvent) + Send + Sync>;

type Outcome = Result<Arc<ReleasePackage>, ReleaseError>;

/// Resolves per-task packages: verification, download, cache and single flight.
pub struct ReleaseResolver {
    cache: ReleaseCache,
    limits: ReleaseLimits,
    rewrites: Vec<(String, String)>,
    observer: Option<ReleaseObserver>,
    flights: Mutex<BTreeMap<String, broadcast::Sender<Outcome>>>,
}

impl ReleaseResolver {
    /// A resolver with a cache in `dir` (created) of at most `max_bytes` and `max_packages`.
    pub fn new(
        dir: &Path,
        max_bytes: u64,
        max_packages: usize,
        limits: ReleaseLimits,
    ) -> Result<Self, ReleaseError> {
        Ok(Self {
            cache: ReleaseCache::open(dir, max_bytes, max_packages)?,
            limits,
            rewrites: Vec::new(),
            observer: None,
            flights: Mutex::new(BTreeMap::new()),
        })
    }

    /// Tells `observer` about every step.
    pub fn with_observer(mut self, observer: ReleaseObserver) -> Self {
        self.observer = Some(observer);
        self
    }

    /// Test hook: every URL that starts with `from` is fetched from `to` instead (the catalog
    /// names `https://…`, the test servers speak `http://127.0.0.1:…`). Never set in production.
    pub fn with_url_rewrite(mut self, from: &str, to: &str) -> Self {
        self.rewrites.push((from.to_owned(), to.to_owned()));
        self
    }

    fn actual(&self, url: &str) -> String {
        for (from, to) in &self.rewrites {
            if let Some(rest) = url.strip_prefix(from.as_str()) {
                return format!("{to}{rest}");
            }
        }
        url.to_owned()
    }

    fn notify(&self, event: ReleaseEvent) {
        if let Some(observer) = &self.observer {
            observer(&event);
        }
    }

    /// The verified package `path`@`tag` of `catalog`. Concurrent calls for the same reference
    /// share one fetch.
    pub async fn resolve(
        self: &Arc<Self>,
        catalog: &ReleaseCatalog,
        path: &str,
        tag: &str,
    ) -> Result<Arc<ReleasePackage>, ReleaseError> {
        catalog
            .check_reference(path, tag)
            .map_err(|reason| ReleaseError(format!("`{tag}`: {reason}")))?;
        let key = format!("{}#{}@{}", catalog.git, path.trim_matches('/'), tag);
        let mut receiver = {
            let mut flights = self.flights.lock().expect("flights");
            match flights.get(&key) {
                Some(sender) => Some(sender.subscribe()),
                None => {
                    let (sender, _) = broadcast::channel(1);
                    flights.insert(key.clone(), sender);
                    None
                }
            }
        };
        if let Some(receiver) = receiver.as_mut() {
            return match receiver.recv().await {
                Ok(outcome) => outcome,
                Err(_) => Err(ReleaseError(format!(
                    "`{tag}`: the fetch in flight was dropped"
                ))),
            };
        }
        // The leader. A guard removes the flight even if this future is dropped.
        struct Done<'a>(&'a ReleaseResolver, String);
        impl Drop for Done<'_> {
            fn drop(&mut self) {
                self.0.flights.lock().expect("flights").remove(&self.1);
            }
        }
        let done = Done(self, key.clone());
        let outcome = self
            .fetch(catalog, path.trim_matches('/'), tag)
            .await
            .map(Arc::new);
        let sender = self.flights.lock().expect("flights").get(&key).cloned();
        drop(done);
        if let Some(sender) = sender {
            let _ = sender.send(outcome.clone());
        }
        outcome
    }

    async fn fetch(
        &self,
        catalog: &ReleaseCatalog,
        path: &str,
        tag: &str,
    ) -> Result<ReleasePackage, ReleaseError> {
        let fail = |step: &str, reason: String| {
            ReleaseError(format!("{}#{path}@{tag}: {step}: {reason}", catalog.git))
        };
        let limits = self.limits;
        let request = {
            let mut request =
                FetchRequest::new(self.actual(&catalog.git), Wanted::Tag(tag.to_owned()));
            request.timeout = limits.fetch_timeout;
            request
        };
        let folder = path.to_owned();
        let fetched = tokio::time::timeout(
            limits.fetch_timeout,
            tokio::task::spawn_blocking(move || {
                fetch_files(&request, Some(&folder), &|name| name == MANIFEST_FILE)
            }),
        )
        .await
        .map_err(|_| {
            fail(
                "fetch",
                format!("timed out after {} s", limits.fetch_timeout.as_secs()),
            )
        })?
        .map_err(|error| fail("fetch", error.to_string()))?
        .map_err(|error| fail("fetch", error.to_string()))?;
        let verified =
            ahornblatt_git::verify_tag(&fetched.objects, &fetched.commit, tag, &catalog.signers)
                .map_err(|error| match error {
                    SignatureError::Unsigned => fail(
                        "signature",
                        "the tag is not an annotated, signed tag".to_owned(),
                    ),
                    SignatureError::Invalid(reason) => fail("signature", reason),
                })?;
        let signer = verified.verified.fingerprint.clone();
        self.notify(ReleaseEvent::Verified {
            git: catalog.git.clone(),
            tag: tag.to_owned(),
            commit: fetched.commit.clone(),
            signer: signer.clone(),
        });
        let announced =
            parse_annotations(&verified.message).map_err(|reason| fail("tag message", reason))?;
        let manifest_bytes = fetched.files.get(MANIFEST_FILE).ok_or_else(|| {
            fail(
                "declaration",
                format!("{path}/{MANIFEST_FILE} is not in the tagged commit"),
            )
        })?;
        if manifest_bytes.len() as u64 > limits.max_module_bytes {
            return Err(fail(
                "declaration",
                "larger than max_module_bytes".to_owned(),
            ));
        }
        let manifest = PackageManifest::from_source_json(&String::from_utf8_lossy(manifest_bytes))
            .map_err(|error| fail("declaration", error.to_string()))?;
        let package_name = path.rsplit('/').next().unwrap_or(path);
        let mut wanted = BTreeMap::new();
        for tool in &manifest.tools {
            if tool.module.contains(['/', '\\']) || tool.module.starts_with('.') {
                return Err(fail(
                    "declaration",
                    format!(
                        "the module name '{}' must be a plain file name",
                        tool.module
                    ),
                ));
            }
            let file = format!("{path}/{}", tool.module);
            let digest = announced.get(&file).ok_or_else(|| {
                fail(
                    "tag message",
                    format!("no `{MODULE_LINE_PREFIX} {file} sha256:<hex>` line: the release tool writes one per module"),
                )
            })?;
            wanted.insert(tool.module.clone(), (file, digest.clone()));
        }
        let origin_modules: BTreeMap<String, String> = wanted.values().cloned().collect();
        let mut origin = ReleaseOrigin {
            git: catalog.git.clone(),
            path: path.to_owned(),
            tag: tag.to_owned(),
            commit: fetched.commit.clone(),
            modules: origin_modules,
            signer,
            cached: false,
        };
        let key = cache_key(&fetched.commit, &origin.modules);
        let mut modules: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        if let Some(cached) = self.cache.load(&key, &wanted) {
            origin.cached = true;
            modules = cached;
            self.notify(ReleaseEvent::CacheHit {
                tag: tag.to_owned(),
                commit: fetched.commit.clone(),
            });
        } else {
            let client = reqwest::Client::builder()
                .timeout(limits.fetch_timeout)
                .redirect(reqwest::redirect::Policy::limited(3))
                .build()
                .map_err(|error| fail("download", error.to_string()))?;
            let mut total = 0u64;
            for (module, (file, digest)) in &wanted {
                let asset = format!("{package_name}-{module}");
                let url = self.actual(&catalog.module_url_for(tag, &asset));
                let bytes = download(&client, &url, limits.max_module_bytes)
                    .await
                    .map_err(|reason| fail("download", format!("{asset}: {reason}")))?;
                let actual = sha256_digest(&bytes);
                if actual.trim_start_matches("sha256:") != digest {
                    return Err(fail(
                        "digest",
                        format!("{file} has {actual}, the signed tag announces sha256:{digest}"),
                    ));
                }
                total += bytes.len() as u64;
                modules.insert(module.clone(), bytes);
            }
            self.notify(ReleaseEvent::Downloaded {
                tag: tag.to_owned(),
                bytes: total,
            });
            match self.cache.store(&key, &modules) {
                Ok(0) => {}
                Ok(evicted) => self.notify(ReleaseEvent::Evicted { entries: evicted }),
                Err(_) => {}
            }
        }
        let packed = PackedPackage::new(&manifest, &modules, None)
            .map_err(|error| fail("package", error.to_string()))?;
        let package = packed
            .package()
            .map_err(|error| fail("package", error.to_string()))?;
        Ok(ReleasePackage { package, origin })
    }
}

async fn download(client: &reqwest::Client, url: &str, max: u64) -> Result<Vec<u8>, String> {
    let mut response = client
        .get(url)
        .send()
        .await
        .map_err(|error| error.without_url().to_string())?;
    if !response.status().is_success() {
        return Err(format!("HTTP {}", response.status().as_u16()));
    }
    if response.content_length().is_some_and(|length| length > max) {
        return Err(format!("larger than max_module_bytes ({max})"));
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| error.without_url().to_string())?
    {
        body.extend_from_slice(&chunk);
        if body.len() as u64 > max {
            return Err(format!("larger than max_module_bytes ({max})"));
        }
    }
    Ok(body)
}

fn cache_key(commit: &str, modules: &BTreeMap<String, String>) -> String {
    let mut text = String::new();
    for (file, digest) in modules {
        text.push_str(file);
        text.push(' ');
        text.push_str(digest);
        text.push('\n');
    }
    let digest = sha256_digest(text.as_bytes());
    format!("{commit}-{}", &digest.trim_start_matches("sha256:")[..16])
}

/// The per-pod cache of verified modules: a directory per entry (`<commit>-<digests>`), the
/// module files and a `used` marker whose modification time orders the least recently used.
struct ReleaseCache {
    dir: PathBuf,
    max_bytes: u64,
    max_packages: usize,
    lock: Mutex<()>,
}

impl ReleaseCache {
    fn open(dir: &Path, max_bytes: u64, max_packages: usize) -> Result<Self, ReleaseError> {
        std::fs::create_dir_all(dir)
            .map_err(|error| ReleaseError(format!("{}: {error}", dir.display())))?;
        Ok(Self {
            dir: dir.to_owned(),
            max_bytes,
            max_packages: max_packages.max(1),
            lock: Mutex::new(()),
        })
    }

    /// The modules of entry `key` if all are there and still match their digests.
    fn load(
        &self,
        key: &str,
        wanted: &BTreeMap<String, (String, String)>,
    ) -> Option<BTreeMap<String, Vec<u8>>> {
        let _guard = self.lock.lock().expect("cache");
        let entry = self.dir.join(key);
        let mut modules = BTreeMap::new();
        for (module, (_, digest)) in wanted {
            let bytes = std::fs::read(entry.join(module)).ok()?;
            if sha256_digest(&bytes).trim_start_matches("sha256:") != digest {
                let _ = std::fs::remove_dir_all(&entry);
                return None;
            }
            modules.insert(module.clone(), bytes);
        }
        let _ = std::fs::write(entry.join("used"), b"");
        Some(modules)
    }

    /// Stores the modules and evicts the least recently used entries beyond the limits (never
    /// the one just stored); returns how many left.
    fn store(&self, key: &str, modules: &BTreeMap<String, Vec<u8>>) -> Result<usize, ReleaseError> {
        let _guard = self.lock.lock().expect("cache");
        let size: u64 = modules.values().map(|bytes| bytes.len() as u64).sum();
        if size > self.max_bytes {
            return Ok(0);
        }
        let entry = self.dir.join(key);
        let io = |error: std::io::Error| ReleaseError(format!("{}: {error}", entry.display()));
        std::fs::create_dir_all(&entry).map_err(io)?;
        for (module, bytes) in modules {
            std::fs::write(entry.join(module), bytes).map_err(io)?;
        }
        std::fs::write(entry.join("used"), b"").map_err(io)?;
        let mut entries = self.entries();
        let mut evicted = 0;
        entries.sort_by_key(|(_, used, _)| *used);
        let mut total: u64 = entries.iter().map(|(_, _, size)| size).sum();
        let mut count = entries.len();
        for (path, _, size) in entries {
            if count <= self.max_packages && total <= self.max_bytes {
                break;
            }
            if path == entry {
                continue;
            }
            let _ = std::fs::remove_dir_all(&path);
            total -= size;
            count -= 1;
            evicted += 1;
        }
        Ok(evicted)
    }

    fn entries(&self) -> Vec<(PathBuf, SystemTime, u64)> {
        let Ok(read) = std::fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        read.filter_map(Result::ok)
            .filter(|entry| entry.path().is_dir())
            .map(|entry| {
                let path = entry.path();
                let used = std::fs::metadata(path.join("used"))
                    .and_then(|meta| meta.modified())
                    .unwrap_or(SystemTime::UNIX_EPOCH);
                let size = std::fs::read_dir(&path)
                    .map(|files| {
                        files
                            .filter_map(Result::ok)
                            .filter_map(|file| file.metadata().ok())
                            .map(|meta| meta.len())
                            .sum()
                    })
                    .unwrap_or(0);
                (path, used, size)
            })
            .collect()
    }
}

/// The tools of the `tool_packages` entries of `spec` whose verified packages are in `packages`
/// (key: [`package_key`] of the entry): selection, `as` renaming, `config` check and the network
/// grant narrowed to what the package declares, exactly as for locked packages. Every entry of
/// `spec` that has a key must have its package in `packages`.
pub fn resolved_tools(
    spec: &ahornblatt_spec::AgentSpec,
    packages: &BTreeMap<String, Package>,
) -> Result<Vec<ahornblatt_tools::ResolvedTool>, crate::PackageFetchError> {
    crate::resolve::tools_of(spec, packages)
}

/// The key of a `tool_packages` entry in the map given to [`resolved_tools`].
pub fn package_key(entry: &ahornblatt_spec::ToolPackageSpec) -> Option<String> {
    crate::resolve::entry_key(entry)
}
