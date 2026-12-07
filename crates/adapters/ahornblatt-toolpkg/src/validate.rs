//! Checking a tool package folder without building it (ADR-0118), shared by
//! `ahornblatt-tools validate` and the studio's *Build & Test*.

use std::path::Path;

use ahornblatt_spec::ToolSpec;
use ahornblatt_tools::{MANIFEST_FILE, PackageManifest};

/// Every problem of the package folder `dir`: the manifest as `tools pack` reads it (limits,
/// capabilities under tool ABI v1), then per tool the code file `src/<tool>.rs` – present, UTF-8,
/// free of forbidden constructs – and modules that more than one tool names. Nothing is compiled.
/// Returns the manifest when there is no problem.
pub fn check_folder(dir: &Path) -> Result<PackageManifest, Vec<String>> {
    let label = |relative: &str| dir.join(relative).display().to_string();
    let text = std::fs::read(dir.join(MANIFEST_FILE))
        .map_err(|error| vec![format!("{}: {error}", label(MANIFEST_FILE))])?;
    let manifest = PackageManifest::from_source_json(&String::from_utf8_lossy(&text))
        .map_err(|error| vec![format!("{}: {error}", label(MANIFEST_FILE))])?;
    let mut errors = Vec::new();
    let shared = match std::fs::read(dir.join(crate::SHARED_FILE)) {
        Ok(bytes) => match String::from_utf8(bytes) {
            Ok(text) => Some(text),
            Err(_) => {
                errors.push(format!("{}: not UTF-8 text", label(crate::SHARED_FILE)));
                None
            }
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => {
            errors.push(format!("{}: {error}", label(crate::SHARED_FILE)));
            None
        }
    };
    let mut modules = std::collections::BTreeSet::new();
    for tool in &manifest.tools {
        if tool.name == "shared" {
            errors.push(format!(
                "{}: a tool cannot be called 'shared': `{}` is the shared code",
                label(MANIFEST_FILE),
                crate::SHARED_FILE
            ));
        }
        if !modules.insert(tool.module.as_str()) {
            errors.push(format!(
                "{}: the module '{}' is used by more than one tool",
                label(MANIFEST_FILE),
                tool.module
            ));
        }
        let relative = format!("src/{}.rs", tool.name);
        let code = match std::fs::read(dir.join(&relative)) {
            Ok(bytes) => match String::from_utf8(bytes) {
                Ok(code) => code,
                Err(_) => {
                    errors.push(format!("{}: not UTF-8 text", label(&relative)));
                    continue;
                }
            },
            Err(error) => {
                errors.push(format!("{}: {error}", label(&relative)));
                continue;
            }
        };
        let spec = ToolSpec {
            name: tool.name.clone(),
            description: tool.description.clone(),
            args: tool.args.clone(),
            code,
            network: None,
        };
        let checked = match &shared {
            Some(shared) => ahornblatt_toolbuild::guest_crate_with_shared(&spec, shared),
            None => ahornblatt_toolbuild::guest_crate(&spec),
        };
        if let Err(error) = checked {
            errors.push(format!("{}: {error}", label(&relative)));
        }
    }
    if errors.is_empty() {
        Ok(manifest)
    } else {
        Err(errors)
    }
}
