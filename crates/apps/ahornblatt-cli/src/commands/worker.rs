//! `ahornblatt worker …`: worker agents (ADR-0142, stage 2, F09.13) – a service whose agent spec
//! arrives with every task and runs once, in a fresh session, inside an envelope.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use ahornblatt_host::config::{ProcessEnv, SpiffeServiceConfig};
use ahornblatt_host::features::JsonlEventLog;
use ahornblatt_host::loader::AgentLoader;
use ahornblatt_host::otel::OtelTracing;
use ahornblatt_server::SpiffeInbound;
use ahornblatt_server::worker::{AuditSink, Releases, Worker, WorkerOptions};
use ahornblatt_spec::{AgentSpec, AgentSpecExt as _, WorkerEnvelope};
use ahornblatt_toolpkg::AllowedSigners;
use ahornblatt_toolpkg::release::{ReleaseEvent, ReleaseLimits, ReleaseObserver, ReleaseResolver};
use ahornblatt_tools::ToolPolicy;
use clap::Subcommand;
use serde_json::{Value, json};
use std::time::Duration;

use super::spec::SpiffeFlags;
use crate::options::BuildOptions;
use crate::output::{Io, errln, report};

/// Environment variable with the token of the service, as for `spec serve`.
const SERVER_TOKEN: &str = "AHORNBLATT_SERVER_TOKEN";

/// The files next to the envelope that every task directory gets a copy of: the lockfile of the
/// envelope's tool packages and the tool policy.
const CARRIED: [&str; 2] = ["ahornblatt.lock", "ahornblatt.toml"];

#[derive(Subcommand)]
pub enum WorkerCommand {
    /// Serves a worker: `POST /run`, `POST /run/stream`, A2A (`POST /a2a`) and `GET /health`;
    /// every task brings its agent spec (`{ spec, input, context?, limits? }`, as the `data`
    /// part of an A2A message or as the body of `/run`), runs once in a fresh session and is
    /// checked against the envelope before any model call. Authentication as `spec serve`
    /// (`AHORNBLATT_SERVER_TOKEN`, `--users`, `--spiffe`); without any, only local addresses.
    Serve(ServeArgs),
}

#[derive(clap::Args)]
pub struct ServeArgs {
    /// The envelope (JSON): what a task spec may use at most – a bare envelope or a worker
    /// harness file (`<name>.harness.json` with `mode: "worker"`). Its tool packages are resolved
    /// from the `ahornblatt.lock` next to it (and the tool policy `ahornblatt.toml`) at start.
    /// Repeat the option to serve several envelopes from one process (a shared pool, ADR-0142
    /// D4): each task then names its envelope.
    #[arg(long, required = true)]
    envelope: Vec<PathBuf>,
    /// Name of the envelope (a task may name it); default: the name of the harness file, else
    /// the file name without `.json`. Only with one envelope.
    #[arg(long)]
    name: Option<String>,
    /// Address of the service; without authentication, hence local only by default.
    #[arg(long, default_value = "127.0.0.1:8080")]
    addr: String,
    /// Public base URL for the A2A agent card; defaults to the bound address.
    #[arg(long)]
    public_url: Option<String>,
    /// Users file `{ "<user>": "sha256:<hex>" }` (entries from `ahornblatt token`).
    #[arg(long)]
    users: Option<PathBuf>,
    /// Parent of the temporary directories of the tasks [default: a folder of the system temp
    /// directory].
    #[arg(long)]
    work_dir: Option<PathBuf>,
    /// Writes all events of the runs as JSON lines to stderr (the audit lines go there anyway).
    #[arg(long)]
    events: bool,
    /// Price table, as for `spec run`: events, spans and the audit line name the cost.
    #[arg(long)]
    prices: Option<PathBuf>,
    /// Exports the runs as OpenTelemetry spans over OTLP/HTTP (ADR-0049).
    #[arg(long)]
    otel: bool,
    /// Also records content in the spans.
    #[arg(long, requires = "otel")]
    otel_content: bool,
    #[command(flatten)]
    spiffe: SpiffeFlags,
    /// Tool packages are always `--locked` at a worker; the cache and the build wrapper apply.
    #[command(flatten)]
    build: BuildOptions,
}

pub fn run(io: &Io, command: WorkerCommand) -> ExitCode {
    match command {
        WorkerCommand::Serve(args) => serve(io, args),
    }
}

/// The name and the envelope of `file`: the file itself, or a worker harness file
/// (`mode: "worker"`, parsed like every harness file; a pool is not an envelope: serve its
/// members); every content problem with its pointer.
pub fn read_envelope(file: &Path, name: Option<&str>) -> Result<(String, WorkerEnvelope), String> {
    let at = |message: String| format!("{}: {message}", file.display());
    let text = std::fs::read_to_string(file).map_err(|error| at(error.to_string()))?;
    let document: Value = serde_json::from_str(&text).map_err(|error| at(error.to_string()))?;
    let harnessed = document.get("worker").is_some() || document.get("mode").is_some();
    let (derived, envelope) = if harnessed {
        let harness = ahornblatt_spec::Harness::parse_named(&file.display().to_string(), &text)?;
        match harness.worker {
            Some(envelope) => (Some(harness.name), envelope),
            None => {
                return Err(at(
                    "is not a worker harness with an envelope (a pool is served by naming the files of its envelopes with --envelope)"
                        .to_owned(),
                ));
            }
        }
    } else {
        let envelope =
            WorkerEnvelope::parse(&document.to_string()).map_err(|error| at(error.to_string()))?;
        let problems = envelope.check();
        if !problems.is_empty() {
            return Err(problems
                .iter()
                .map(|problem| at(format!("{}: {}", problem.pointer, problem.message)))
                .collect::<Vec<_>>()
                .join("\n"));
        }
        (None, envelope)
    };
    let name = name
        .map(str::to_owned)
        .or(derived)
        .or_else(|| {
            file.file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| "worker".to_owned());
    Ok((name, envelope))
}

fn serve(io: &Io, args: ServeArgs) -> ExitCode {
    if args.name.is_some() && args.envelope.len() > 1 {
        return report(
            io,
            Err("--name names one envelope: leave it out when serving several".to_owned()),
        );
    }
    let mut envelopes = Vec::new();
    for file in &args.envelope {
        match read_envelope(file, args.name.as_deref()) {
            Ok((name, envelope)) => {
                if envelopes.iter().any(|(other, _, _)| *other == name) {
                    return report(io, Err(format!("the envelope '{name}' is given twice")));
                }
                envelopes.push((name, envelope, file.clone()));
            }
            Err(error) => return report(io, Err(error)),
        }
    }
    let tracing = match args
        .otel
        .then(|| {
            OtelTracing::init_with(
                None,
                &ahornblatt_host::config::TelemetryConfig::from_env(&ProcessEnv),
            )
        })
        .transpose()
    {
        Ok(tracing) => tracing,
        Err(error) => return report(io, Err(error)),
    };
    let result = (|| {
        let runtime = crate::errors::runtime()?;
        runtime.block_on(run_worker(io, &args, envelopes, tracing.as_ref()))
    })();
    let flushed = tracing.map_or(Ok(()), OtelTracing::shutdown);
    report(io, result.and(flushed))
}

/// An envelope with the name it is served under and the file it was read from.
type Served = (String, WorkerEnvelope, PathBuf);

async fn run_worker(
    io: &Io,
    args: &ServeArgs,
    envelopes: Vec<Served>,
    tracing: Option<&OtelTracing>,
) -> Result<(), String> {
    let env = ahornblatt_host::credentials::env_for_image(
        Arc::new(ProcessEnv),
        envelopes.first().map(|(_, _, file)| file.as_path()),
    )?;
    let work_root = args.work_dir.clone().unwrap_or_else(|| {
        std::env::temp_dir().join(format!("ahornblatt-worker-{}", std::process::id()))
    });
    let several = envelopes.len() > 1;
    let mut workers = Vec::new();
    for (name, envelope, file) in envelopes {
        let loader = loader(io, args, Arc::clone(&env), tracing)?;
        // A pool keeps the task directories of each envelope apart.
        let work_dir = if several {
            work_root.join(&name)
        } else {
            work_root.clone()
        };
        let envelope_dir = file
            .parent()
            .filter(|dir| !dir.as_os_str().is_empty())
            .unwrap_or(Path::new("."))
            .to_path_buf();
        let mut carried: Vec<PathBuf> = CARRIED
            .iter()
            .map(|file| envelope_dir.join(file))
            .filter(|path| path.is_file())
            .collect();
        apply_tool_policy(&name, &envelope, &envelope_dir, &mut carried)?;
        std::fs::create_dir_all(&work_dir)
            .map_err(|error| format!("{}: {error}", work_dir.display()))?;
        if !envelope.tool_packages.is_empty() {
            resolve_packages(&loader, &envelope, &work_dir, &carried).await?;
        }
        let audit_io = io.clone();
        let audit: AuditSink = Arc::new(move |line: &str| errln!(audit_io, "{line}"));
        let releases = releases_of(&envelope, &envelope_dir, &work_root, &name, &audit)?;
        workers.push(Worker::new(WorkerOptions {
            name,
            envelope,
            loader,
            env: Arc::clone(&env),
            work_dir,
            audit,
            carried,
            releases,
        })?);
    }
    let name = workers
        .iter()
        .map(|worker| worker.name())
        .collect::<Vec<_>>()
        .join(", ");
    let worker = ahornblatt_server::worker::WorkerPool::new(workers)?;

    let listener = tokio::net::TcpListener::bind(&args.addr)
        .await
        .map_err(|error| format!("{}: {error}", args.addr))?;
    let bound = listener.local_addr().map_err(|error| error.to_string())?;
    let token = env.var(SERVER_TOKEN).filter(|token| !token.is_empty());
    let users = args
        .users
        .as_deref()
        .map(|path| {
            ahornblatt_server::Users::watch(path, ahornblatt_server::spiffe::RELOAD_INTERVAL)
        })
        .transpose()?;
    let mut spiffe_config = SpiffeServiceConfig::from_env(&*env)?;
    spiffe_config.enabled |= args.spiffe.spiffe;
    if let Some(port) = args.spiffe.spiffe_port {
        spiffe_config.port = port;
    }
    if let Some(file) = &args.spiffe.spiffe_users {
        spiffe_config.users_file = Some(file.display().to_string());
    }
    spiffe_config.check_identity()?;
    let anonymous = token.is_none() && users.is_none();
    let inbound = if spiffe_config.enabled {
        Some(Arc::new(
            SpiffeInbound::start(&spiffe_config, &*env, anonymous && bound.ip().is_loopback())
                .await?,
        ))
    } else {
        None
    };
    if token.is_none() && users.is_none() && inbound.is_none() && !bound.ip().is_loopback() {
        return Err(format!(
            "{bound} is reachable from outside: set a token in {SERVER_TOKEN}, pass --users or bind to 127.0.0.1"
        ));
    }
    errln!(io, "ahornblatt worker '{name}' on http://{bound}");
    let base_url = args
        .public_url
        .clone()
        .unwrap_or_else(|| format!("http://{bound}"));
    let gate = inbound.as_ref().map(|inbound| Arc::clone(&inbound.gate));
    let secure = |router: axum::Router| match (&token, &users, &gate) {
        (None, None, None) => router,
        (token, users, gate) => ahornblatt_server::with_spiffe_auth(
            router,
            token.clone(),
            users.clone().unwrap_or_default(),
            gate.clone(),
        ),
    };
    let mtls_router = inbound.as_ref().map(|inbound| {
        let url = spiffe_config
            .public_url
            .clone()
            .unwrap_or_else(|| format!("https://localhost:{}", inbound.port));
        secure(ahornblatt_server::worker::http::pool_router(
            Arc::clone(&worker),
            &url,
        ))
    });
    let router = secure(ahornblatt_server::worker::http::pool_router(
        worker, &base_url,
    ));
    let mtls = match inbound {
        Some(inbound) => {
            let secure = tokio::net::TcpListener::bind((bound.ip(), inbound.port))
                .await
                .map_err(|error| format!("SPIFFE port {}: {error}", inbound.port))?;
            errln!(io, "ahornblatt mTLS (SPIFFE) on port {}", inbound.port);
            let router = mtls_router.expect("the mTLS routes exist with the inbound");
            Some(tokio::spawn(async move {
                inbound
                    .serve(
                        secure,
                        router,
                        ahornblatt_server::service::shutdown_signal(),
                    )
                    .await
            }))
        }
        None => None,
    };
    let served = axum::serve(listener, router)
        .with_graceful_shutdown(ahornblatt_server::service::shutdown_signal())
        .await
        .map_err(|error| error.to_string());
    let drained = match mtls {
        Some(mtls) => mtls.await.map_err(|error| error.to_string())?,
        None => Ok(()),
    };
    served.and(drained)
}

/// The loader of the tasks: tool packages always `--locked`, events, prices and tracing from the
/// flags.
fn loader(
    io: &Io,
    args: &ServeArgs,
    env: Arc<dyn ahornblatt_host::config::Env>,
    tracing: Option<&OtelTracing>,
) -> Result<AgentLoader, String> {
    let notices = io.clone();
    let mut loader = AgentLoader::new(args.build.tool_builder())
        .with_locked(true)
        .with_env(env)
        .with_notice(Arc::new(move |line: &str| errln!(notices, "{line}")));
    if let Some(path) = &args.prices {
        loader = loader.with_prices(Arc::new(ahornblatt_host::prices::load(path)?));
    }
    if args.events {
        loader = loader.with_feature(Arc::new(JsonlEventLog::new(io.err_writer())));
    }
    if let Some(tracing) = tracing {
        let (tracing, content) = (tracing.clone(), args.otel_content);
        loader = loader.with_agent_features(Arc::new(move |spec: &AgentSpec| {
            vec![tracing.feature(&spec.name, content)]
        }));
    }
    Ok(loader)
}

/// Resolves the tool packages of the envelope from its lockfile (`--locked`, signatures as the
/// tool policy requires) by loading a spec that lists them; the worker does not start when that
/// fails.
async fn resolve_packages(
    loader: &AgentLoader,
    envelope: &WorkerEnvelope,
    work_dir: &Path,
    carried: &[PathBuf],
) -> Result<(), String> {
    if !carried.iter().any(|path| {
        path.file_name()
            .is_some_and(|name| name == "ahornblatt.lock")
    }) {
        return Err(
            "the envelope lists tool_packages: put their ahornblatt.lock next to the envelope (`ahornblatt tools lock` on a spec that lists the same packages)"
                .to_owned(),
        );
    }
    let spec = AgentSpec::from_json(
        &json!({
            "spec_version": 1, "name": "envelope_packages",
            "model": { "provider": "ollama", "id": "envelope" },
            "tool_packages": envelope.tool_packages,
            "strategy": { "kind": "single_run" }
        })
        .to_string(),
    )
    .map_err(|error| error.to_string())?;
    let dir = work_dir.join(".envelope");
    std::fs::create_dir_all(&dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    for path in carried {
        if let Some(name) = path.file_name() {
            std::fs::copy(path, dir.join(name))
                .map_err(|error| format!("{}: {error}", path.display()))?;
        }
    }
    let loaded = loader.load_in_memory(spec, &dir, None).await;
    let _ = std::fs::remove_dir_all(&dir);
    loaded
        .map(|_| ())
        .map_err(|error| format!("the tool packages of the envelope: {error}"))
}

/// The tool policy of the pod (ADR-0142 gaps, part 3): the `ahornblatt.toml` next to the envelope.
/// The loader applies it to the envelope's locked `tool_packages` and, as the file is carried into
/// every task directory, to the packages of a task spec; here the key files it names are carried
/// along (they must sit next to it, as they are copied flat) and the catalogs are checked against
/// `allowed_git_hosts`. The policy only tightens: catalog tags are always verified with the
/// `allowed_signers` keys, whatever the policy says.
fn apply_tool_policy(
    name: &str,
    envelope: &WorkerEnvelope,
    envelope_dir: &Path,
    carried: &mut Vec<PathBuf>,
) -> Result<(), String> {
    let file = envelope_dir.join("ahornblatt.toml");
    if !file.is_file() {
        return Ok(());
    }
    let text =
        std::fs::read_to_string(&file).map_err(|error| format!("{}: {error}", file.display()))?;
    let policy =
        ToolPolicy::parse(&text).map_err(|error| format!("{}: {error}", file.display()))?;
    for key in policy.oci_keys.iter().chain(&policy.git_allowed_signers) {
        if key.contains('/') || key.contains('\\') {
            return Err(format!(
                "{}: `{key}` is in another folder; a worker copies the policy into every task directory, so put the key file next to ahornblatt.toml",
                file.display()
            ));
        }
        let path = envelope_dir.join(key);
        if path.is_file() && !carried.contains(&path) {
            carried.push(path);
        }
    }
    for (index, catalog) in envelope.package_catalogs.iter().enumerate() {
        policy.check_git(&catalog.git).map_err(|violation| {
            format!(
                "the envelope '{name}': /package_catalogs/{index}/git: {violation} ({})",
                file.display()
            )
        })?;
    }
    Ok(())
}

/// The file next to an envelope with the keys its package catalogs trust, by name (the lines
/// `<key name> <ssh public key>`; the studio-wide trusted keys of the workspace).
const SIGNERS_FILE: &str = "allowed_signers";

/// What resolves the per-task packages of an envelope with `package_catalogs` (ADR-0142 D5,
/// stage 4): the trusted keys from `allowed_signers` next to the envelope and the per-pod package
/// cache below the work directory, sized by `package_cache`. `None` without catalogs. The steps
/// of the resolution go to the audit sink as `worker_package_step` lines.
fn releases_of(
    envelope: &WorkerEnvelope,
    envelope_dir: &Path,
    work_root: &Path,
    name: &str,
    audit: &AuditSink,
) -> Result<Option<Releases>, String> {
    if envelope.package_catalogs.is_empty() {
        return Ok(None);
    }
    let file = envelope_dir.join(SIGNERS_FILE);
    let text = std::fs::read_to_string(&file).map_err(|error| {
        format!(
            "{}: {error} (the envelope '{name}' lists package_catalogs: put the keys that sign the tags there, one `<key name> <ssh public key>` line each)",
            file.display()
        )
    })?;
    let signers =
        AllowedSigners::parse(&text).map_err(|error| format!("{}: {error}", file.display()))?;
    let cache = envelope.package_cache.clone().unwrap_or_default();
    let limits = ReleaseLimits {
        fetch_timeout: Duration::from_secs(cache.fetch_timeout_s.unwrap_or(30)),
        max_module_bytes: cache.max_module_bytes_value(),
    };
    let sink = Arc::clone(audit);
    let envelope_name = name.to_owned();
    let observer: ReleaseObserver = Arc::new(move |event: &ReleaseEvent| {
        let line = match event {
            ReleaseEvent::Verified {
                git,
                tag,
                commit,
                signer,
            } => json!({
                "step": "verified", "git": git, "tag": tag, "commit": commit, "signer": signer }),
            ReleaseEvent::Downloaded { tag, bytes } => {
                json!({ "step": "downloaded", "tag": tag, "bytes": bytes })
            }
            ReleaseEvent::CacheHit { tag, commit } => {
                json!({ "step": "cache_hit", "tag": tag, "commit": commit })
            }
            ReleaseEvent::Evicted { entries } => json!({ "step": "evicted", "entries": entries }),
        };
        let mut line = line;
        line["event"] = json!("worker_package_step");
        line["envelope"] = json!(envelope_name);
        sink(&line.to_string());
    });
    let resolver = ReleaseResolver::new(
        &work_root.join(".package-cache").join(name),
        cache.max_bytes_value(),
        cache.max_packages_value(),
        limits,
    )
    .map_err(|error| error.to_string())?
    .with_observer(observer);
    Ok(Some(Releases {
        resolver: Arc::new(resolver),
        signers,
        compile_timeout: Duration::from_secs(cache.compile_timeout_s.unwrap_or(60)),
    }))
}
