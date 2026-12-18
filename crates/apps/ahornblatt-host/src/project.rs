//! A generated project for an image: the files the service reads at run time in `app/`
//! (ADR-0096, ADR-0115) – shared by `ahornblatt spec generate --dockerfile`, `ahornblatt harness
//! generate` and ahornblatt studio (ADR-0128).

//! The functions that read the agent tree need the features of `agent_tree` (`mcp`, `builtin`,
//! `sandbox`, `a2a`); the file names and `write_crate` are there in every build, because the
//! server and the crates a generated service builds with fewer features use them.

use std::path::Path;
#[cfg(all(
    feature = "mcp",
    feature = "builtin",
    feature = "sandbox",
    feature = "a2a"
))]
use std::path::PathBuf;

use ahornblatt_generator::GeneratedCrate;
#[cfg(all(
    feature = "mcp",
    feature = "builtin",
    feature = "sandbox",
    feature = "a2a"
))]
use ahornblatt_spec::Harness;
#[cfg(all(
    feature = "mcp",
    feature = "builtin",
    feature = "sandbox",
    feature = "a2a"
))]
use ahornblatt_toolbuild::ToolBuilder;

#[cfg(all(
    feature = "mcp",
    feature = "builtin",
    feature = "sandbox",
    feature = "a2a"
))]
use crate::agent_tree::{AgentTree, ResolveOptions};

/// Where the builder image keeps the ahornblatt crates (ADR-0096).
pub const BUILDER_CRATES: &str = "/opt/ahornblatt/crates";

/// The note in every harness project: where it comes from and that it is output only (ADR-0128).
pub const NOTE_FILE: &str = "GENERATED.md";

/// File with the signature written at export time, read by the chat API (ADR-0094).
pub const SIGNATURE_FILE: &str = "agent-signature.json";

/// File that maps spec names to agent names, read by the chat API (ADR-0094).
pub const NAMES_FILE: &str = "agent-names.json";

/// The destinations of the agent tree, in the image's `app/` (ADR-0110).
pub const EGRESS_FILE: &str = "egress.json";

/// Copies what the service reads at run time to `app`: the chat API's signature files next to the
/// root spec, the destinations of the tree and the resolved agent tree (companion files, sub-agent
/// specs, skills, the tool cache of the sub-agents and the lockfile; ADR-0115). The directory
/// exists afterwards.
#[cfg(all(
    feature = "mcp",
    feature = "builtin",
    feature = "sandbox",
    feature = "a2a"
))]
pub fn copy_app_files(tree: &AgentTree, builder: &ToolBuilder, app: &Path) -> Result<(), String> {
    std::fs::create_dir_all(app).map_err(|error| format!("{}: {error}", app.display()))?;
    let base = tree.root().base_dir();
    for name in [SIGNATURE_FILE, NAMES_FILE] {
        if base.join(name).is_file() {
            copy_recursively(&base.join(name), &app.join(name))?;
        }
    }
    // The destinations of the tree, for the deployment's network rules (ADR-0110, addendum B):
    // run and build phase, told apart by `phase`.
    let credentials = ahornblatt_egress::credentials_file(tree);
    let destinations = ahornblatt_egress::derive_tree(
        tree,
        &ahornblatt_egress::Options {
            credentials_toml: credentials.as_deref(),
            otel: false,
        },
    );
    let target = app.join(EGRESS_FILE);
    std::fs::write(&target, ahornblatt_egress::to_json(&destinations))
        .map_err(|error| format!("{}: {error}", target.display()))?;
    tree.copy_into(app, builder)
}

/// Writes the files of a generated crate into `out`, creating folders as needed.
pub fn write_crate(generated: &GeneratedCrate, out: &Path) -> Result<(), String> {
    let text = generated
        .files
        .iter()
        .map(|(path, content)| (path, content.as_bytes()));
    let binary = generated
        .binary_files
        .iter()
        .map(|(path, content)| (path, content.as_slice()));
    for (path, content) in text.chain(binary) {
        let target = out.join(path);
        let write = |target: &Path| -> std::io::Result<()> {
            std::fs::create_dir_all(target.parent().unwrap_or(out))?;
            std::fs::write(target, content)
        };
        write(&target).map_err(|error| format!("{}: {error}", target.display()))?;
    }
    Ok(())
}

#[cfg(all(
    feature = "mcp",
    feature = "builtin",
    feature = "sandbox",
    feature = "a2a"
))]
/// A harness project that was written.
#[derive(Debug, Clone)]
pub struct HarnessProject {
    /// The harness file as read.
    pub harness: Harness,
    /// The project folder, `<out_dir>/<name>`.
    pub project: PathBuf,
    /// Warnings of the agent tree (unused files, …).
    pub warnings: Vec<String>,
}

/// What `ahornblatt harness validate` found.
pub struct HarnessCheck {
    /// One line: what the file is.
    pub summary: String,
    /// Things to look at but not to refuse.
    pub warnings: Vec<String>,
}

/// Reads the harness file `file` with every rule of the format; for a worker harness (ADR-0142)
/// also what it serves: its envelope, or for a pool the harnesses it names in the same workspace
/// (they must exist, be worker harnesses and ask for one sandbox class). Errors are lines
/// `<file>:<pointer>: <message>`.
pub fn check_harness(file: &Path) -> Result<HarnessCheck, String> {
    let json =
        std::fs::read_to_string(file).map_err(|error| format!("{}: {error}", file.display()))?;
    let harness = ahornblatt_spec::Harness::parse_named(&file.display().to_string(), &json)?;
    if !harness.is_worker() {
        return Ok(HarnessCheck {
            summary: format!("{}: harness '{}' is valid", file.display(), harness.name),
            warnings: Vec::new(),
        });
    }
    let links = ahornblatt_agent_tree::HarnessLinks::for_harness_file(file)?;
    let source = ahornblatt_agent_tree::worker_source(file, &harness, &links)?;
    let names: Vec<&str> = source.members.iter().map(|m| m.name.as_str()).collect();
    let class = source
        .members
        .first()
        .and_then(|member| member.envelope.sandbox.as_ref())
        .map(|sandbox| format!(", sandbox class {}", sandbox.runtime_class))
        .unwrap_or_default();
    Ok(HarnessCheck {
        summary: format!(
            "{}: worker harness '{}' is valid (serves {}{class})",
            file.display(),
            harness.name,
            names.join(", ")
        ),
        warnings: source.warnings,
    })
}

/// Generates the project of the harness file `file` into `<out_dir>/<name>/` (ADR-0128): the
/// service crate of its root spec with the `Dockerfile` for the builder image of this version,
/// `app/` (see [`copy_app_files`]) and [`NOTE_FILE`]. An earlier project there is removed first –
/// but only after the harness file was read without errors. The agent tree is resolved with
/// `builder` (its tool cache) and `locked`, so that the image build needs neither network nor
/// toolchain. The registries are the ones of the environment (`AHORNBLATT_REGISTRY_AUTH`, the Docker
/// configuration); see [`generate_harness_with`].
#[cfg(all(
    feature = "mcp",
    feature = "builtin",
    feature = "sandbox",
    feature = "a2a"
))]
pub async fn generate_harness(
    file: &Path,
    out_dir: &Path,
    builder: &ToolBuilder,
    locked: bool,
) -> Result<HarnessProject, String> {
    generate_harness_with(
        file,
        out_dir,
        builder,
        locked,
        &crate::config::RegistryConfig::from_env(&crate::config::ProcessEnv),
    )
    .await
}

/// Like [`generate_harness`] with the registry settings in `config` (the studio passes the
/// credentials stored for the workspace).
#[cfg(all(
    feature = "mcp",
    feature = "builtin",
    feature = "sandbox",
    feature = "a2a"
))]
pub async fn generate_harness_with(
    file: &Path,
    out_dir: &Path,
    builder: &ToolBuilder,
    locked: bool,
    config: &crate::config::RegistryConfig,
) -> Result<HarnessProject, String> {
    let json =
        std::fs::read_to_string(file).map_err(|error| format!("{}: {error}", file.display()))?;
    let harness = Harness::parse_named(&file.display().to_string(), &json)?;
    if harness.is_worker() {
        return Err(format!(
            "{}: '{}' is a worker harness: it needs no generated project and no image build; `ahornblatt-k8-ops agent deploy --harness {}` runs `ahornblatt worker serve` of the CLI image",
            file.display(),
            harness.name,
            file.display()
        ));
    }
    let spec_file = file.parent().unwrap_or(Path::new(".")).join(&harness.spec);
    let harness_config = ahornblatt_agent_tree::harness_config(file)?;
    let project = out_dir.join(&harness.name);
    // The folder is output only (ADR-0128 decision 3): a file the generator no longer writes must
    // not survive.
    match std::fs::remove_dir_all(&project) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            return Err(format!("{}: {error}", project.display()));
        }
        _ => {}
    }
    let links = ahornblatt_agent_tree::HarnessLinks::for_harness_file(file)?;
    let mut tree = crate::agent_tree::read_in_workspace(&spec_file, links)
        .map_err(|errors| errors.to_string())?;
    tree.resolve(&ResolveOptions {
        builder,
        locked,
        config,
        build_code: true,
        resolve_root: true,
    })
    .await?;
    let spec = tree.root().image_spec();
    let resolution = tree.root().resolution().expect("the tree is resolved");
    let version = env!("CARGO_PKG_VERSION");
    let generated = ahornblatt_generator::generate_crate_with(
        &spec,
        &ahornblatt_generator::AhornblattDependency::Path(PathBuf::from(BUILDER_CRATES)),
        &resolution.artifacts,
        &ahornblatt_generator::GenerateOptions {
            package_tools: resolution.package_tools.clone(),
            service: true,
            full_facade: true,
            tool_sources: None,
            dockerfile: Some(ahornblatt_generator::DockerfileOptions {
                builder_image: harness_config
                    .builder_image
                    .unwrap_or_else(|| ahornblatt_generator::default_builder_image(version)),
                expected_builder_version: Some(version.to_owned()),
            }),
        },
    )
    .map_err(|error| format!("{}: {error}", spec_file.display()))?;
    write_crate(&generated, &project)?;
    copy_app_files(&tree, builder, &project.join(ahornblatt_generator::APP_DIR))?;
    let note = project.join(NOTE_FILE);
    let text = format!(
        "# Generated project\n\nGenerated from the harness `{}` (ADR-0128). Do not edit: \
         ahornblatt harness generate replaces this folder completely. Change the harness file or \
         its specs instead.\n",
        file.display()
    );
    std::fs::write(&note, text).map_err(|error| format!("{}: {error}", note.display()))?;
    Ok(HarnessProject {
        harness,
        project,
        warnings: tree.warnings().to_vec(),
    })
}

#[cfg(all(
    feature = "mcp",
    feature = "builtin",
    feature = "sandbox",
    feature = "a2a"
))]
fn copy_recursively(source: &Path, target: &Path) -> Result<(), String> {
    let fail = |error: std::io::Error| format!("{}: {error}", source.display());
    if source.is_dir() {
        std::fs::create_dir_all(target).map_err(fail)?;
        for entry in std::fs::read_dir(source).map_err(fail)? {
            let entry = entry.map_err(fail)?;
            copy_recursively(&entry.path(), &target.join(entry.file_name()))?;
        }
    } else {
        std::fs::create_dir_all(target.parent().unwrap_or(Path::new("."))).map_err(fail)?;
        std::fs::copy(source, target).map_err(fail)?;
    }
    Ok(())
}
