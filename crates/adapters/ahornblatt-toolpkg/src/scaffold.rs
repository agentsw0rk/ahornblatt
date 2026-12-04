//! The scaffold of a tool package folder (ADR-0124): manifest with the metadata fields, one
//! example tool, its test, a README and a CI workflow. Shared by `ahornblatt-tools new` and the
//! studio's *New tool package* (ADR-0138 stage 3).

use std::path::Path;

const MANIFEST: &str = include_str!("../templates/ahornblatt-tools.json");
const TOOL: &str = include_str!("../templates/tool.rs");
const TEST: &str = include_str!("../templates/test.rs");
const CARGO: &str = include_str!("../templates/Cargo.toml.template");
const BUILD: &str = include_str!("../templates/support-build.rs");
const LIB: &str = include_str!("../templates/support-lib.rs");
const README: &str = include_str!("../templates/README.md");
const WORKFLOW: &str = include_str!("../templates/workflow.yml");
const GITIGNORE: &str = include_str!("../templates/gitignore");

/// Is `name` a package name: a-z first, then a-z, 0-9, `-` and `_`?
pub fn valid_package_name(name: &str) -> bool {
    name.chars()
        .next()
        .is_some_and(|first| first.is_ascii_lowercase())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

/// Is `tool` a tool name: snake_case, a-z first, then a-z, 0-9 and `_`?
pub fn valid_tool_name(tool: &str) -> bool {
    tool.chars()
        .next()
        .is_some_and(|first| first.is_ascii_lowercase())
        && tool
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// What the caller may set of a new package; the rest is the template's placeholder.
#[derive(Debug, Clone, Default)]
pub struct ScaffoldOptions {
    /// The package's one sentence; default "What <name> is for, in one sentence".
    pub description: Option<String>,
    /// SPDX licence identifier; default `Apache-2.0`.
    pub license: Option<String>,
    /// Authors (`Name <mail>`); default one placeholder.
    pub authors: Vec<String>,
    /// Leave out the GitHub Actions workflow (a package inside a project repository does not
    /// need its own CI file).
    pub without_workflow: bool,
}

/// The files of a new package `name` with the example tool `tool`: relative path → content.
pub fn scaffold(name: &str, tool: &str) -> Result<Vec<(String, String)>, String> {
    scaffold_with(name, tool, &ScaffoldOptions::default())
}

/// Like [`scaffold`] with the metadata and choices of `options`.
pub fn scaffold_with(
    name: &str,
    tool: &str,
    options: &ScaffoldOptions,
) -> Result<Vec<(String, String)>, String> {
    if !valid_package_name(name) {
        return Err(format!(
            "`{name}`: a package name starts with a-z and has only a-z, 0-9, `-` and `_`"
        ));
    }
    if !valid_tool_name(tool) {
        return Err(format!(
            "`{tool}`: a tool name must be snake_case (a-z, 0-9, _)"
        ));
    }
    let json = |value: &str| serde_json::to_string(value).expect("a string is JSON");
    let description = json(
        options
            .description
            .as_deref()
            .map_or_else(
                || format!("What {name} is for, in one sentence"),
                str::to_owned,
            )
            .as_str(),
    );
    let license = json(options.license.as_deref().unwrap_or("Apache-2.0"));
    let authors = if options.authors.is_empty() {
        r#"["Your Name <you@example.com>"]"#.to_owned()
    } else {
        serde_json::to_string(&options.authors).expect("strings are JSON")
    };
    let fill = |template: &str| {
        template
            .replace("{{description}}", &description)
            .replace("{{license}}", &license)
            .replace("{{authors}}", &authors)
            .replace("{{name}}", name)
            .replace("{{tool}}", tool)
            .replace("{{crate}}", &name.replace('_', "-"))
    };
    let mut files = vec![
        (ahornblatt_tools::MANIFEST_FILE.to_owned(), fill(MANIFEST)),
        (format!("src/{tool}.rs"), fill(TOOL)),
        (format!("tests/{tool}.rs"), fill(TEST)),
        ("tests/support/build.rs".to_owned(), fill(BUILD)),
        ("tests/support/lib.rs".to_owned(), fill(LIB)),
        ("Cargo.toml".to_owned(), fill(CARGO)),
        ("README.md".to_owned(), fill(README)),
        (".gitignore".to_owned(), fill(GITIGNORE)),
    ];
    if !options.without_workflow {
        files.push((
            ".github/workflows/ahornblatt-tools.yml".to_owned(),
            fill(WORKFLOW),
        ));
    }
    Ok(files)
}

/// Writes `files` below `dir`, which must not exist or be empty; nothing is written otherwise.
pub fn write_files(dir: &Path, files: &[(String, String)]) -> Result<(), String> {
    if dir
        .read_dir()
        .is_ok_and(|mut entries| entries.next().is_some())
    {
        return Err(format!(
            "{}: exists and is not empty; nothing written",
            dir.display()
        ));
    }
    for (relative, content) in files {
        let path = dir.join(relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("{}: {error}", parent.display()))?;
        }
        std::fs::write(&path, content).map_err(|error| format!("{}: {error}", path.display()))?;
    }
    Ok(())
}
