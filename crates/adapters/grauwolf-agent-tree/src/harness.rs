//! The registry of a harness's default image (ADR-0128 H7). A harness is one agent tree (decision
//! 2); its image without an `image` of its own is `<registry>/<name>:<version>`, the registry from
//! `[harness] registry` of the nearest `grauwolf.toml` above the harness file.

use std::path::{Path, PathBuf};

/// The file with the workspace's settings.
const CONFIG_FILE: &str = "grauwolf.toml";

/// The `[harness]` section of the nearest `grauwolf.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HarnessConfig {
    /// `registry`: the registry of a harness's default image.
    pub registry: Option<String>,
    /// `builder_image`: the `FROM` of the generated Dockerfile instead of the default builder image.
    pub builder_image: Option<String>,
    /// `name_prefix`: put in front of a harness's `name` to give its name in the cluster
    /// (ADR-0128 H12); checked by `grauwolf_spec::check_name_prefix`.
    pub name_prefix: Option<String>,
    /// `ollama_host`: the address of the Ollama server for deployed agents (ADR-0128 H14), a URL;
    /// checked by `grauwolf_spec::check_ollama_host`.
    pub ollama_host: Option<String>,
    /// The folder of the `grauwolf.toml` that was read: the workspace root of the owner's
    /// harness path (H12). `None` without a file.
    pub root: Option<PathBuf>,
}

/// `[harness] registry` and `builder_image` of the nearest `grauwolf.toml` in the folder of
/// `harness_file` or a folder above it; empty when there is none or the nearest has no such entry.
/// A file that is not TOML, a value that is no text, or one with a URL scheme (`https://…`) is an
/// error naming the file and the key.
pub fn harness_config(harness_file: &Path) -> Result<HarnessConfig, String> {
    let start = harness_file.parent().unwrap_or(Path::new("."));
    let Some(config) = start
        .ancestors()
        .map(|dir| dir.join(CONFIG_FILE))
        .find(|file| file.is_file())
    else {
        return Ok(HarnessConfig::default());
    };
    let fail = |message: String| format!("{}: {message}", config.display());
    let text = std::fs::read_to_string(&config).map_err(|error| fail(error.to_string()))?;
    let table: toml::Table = text
        .parse()
        .map_err(|error: toml::de::Error| fail(error.to_string()))?;
    let section = table.get("harness");
    let read = |key: &str| -> Result<Option<String>, String> {
        match section.and_then(|section| section.get(key)) {
            None => Ok(None),
            Some(toml::Value::String(value)) => match value.split_once("://") {
                Some((scheme, rest))
                    if !scheme.is_empty() && scheme.chars().all(|c| c.is_ascii_alphabetic()) =>
                {
                    Err(fail(format!(
                        "[harness] {key} has no scheme: write {rest} without {scheme}://"
                    )))
                }
                _ => Ok(Some(value.clone())),
            },
            Some(_) => Err(fail(format!("[harness] {key} must be text"))),
        }
    };
    let name_prefix = read("name_prefix")?;
    if let Some(prefix) = &name_prefix {
        grauwolf_spec::check_name_prefix(prefix)
            .map_err(|message| fail(format!("[harness] name_prefix {message}")))?;
    }
    let ollama_host = match section.and_then(|section| section.get("ollama_host")) {
        None => None,
        Some(toml::Value::String(value)) => {
            grauwolf_spec::check_ollama_host(value)
                .map_err(|message| fail(format!("[harness] ollama_host {message}")))?;
            Some(value.clone())
        }
        Some(_) => return Err(fail("[harness] ollama_host must be text".to_owned())),
    };
    Ok(HarnessConfig {
        ollama_host,
        registry: read("registry")?,
        builder_image: read("builder_image")?,
        name_prefix,
        root: config.parent().map(Path::to_path_buf),
    })
}

/// `[harness] registry` alone, see [`harness_config`].
pub fn harness_registry(harness_file: &Path) -> Result<Option<String>, String> {
    Ok(harness_config(harness_file)?.registry)
}
