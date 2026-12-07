//! Rules that turn corrected mistakes into checks ("correct once, then a rule"). They run as part
//! of `check-arch`, so `check --affected` and `check --full` enforce them. Every rule is a pure
//! function over data read from the workspace and is covered by a test that it catches the bad
//! pattern (`tests/host_features.rs`, `tests/source_rules.rs`).

use serde_json::Value;

/// Paths whose files the checks build or test (cargo sources, the studio frontend, the example
/// specs read by tests, the scripts the script tests run). Untracked files elsewhere (editor
/// folders, screenshots, notes) cannot break a clean clone's build or tests.
const SOURCE_PATHS: &[&str] = &[
    "crates/",
    "xtask/",
    "studio/web/",
    "examples/",
    "scripts/",
    "docs/user-guide/examples/",
];

/// Violations of "every file the checks build is committed": `untracked` are the paths of
/// `git ls-files --others --exclude-standard`. A check builds the working tree, so an untracked
/// `mod identity;` file passes here and breaks a clean clone.
pub fn untracked_source_violations(untracked: &[String]) -> Vec<String> {
    untracked
        .iter()
        .filter(|path| SOURCE_PATHS.iter().any(|prefix| path.starts_with(prefix)))
        .map(|path| {
            format!(
                "{path} is untracked: the check builds it but a clean clone would not have it; `git add {path}` (commit it with the change that uses it) or delete it / add it to .gitignore if it is scratch"
            )
        })
        .collect()
}

/// The composition root whose default features the apps must pass on.
const HOST: &str = "ahornblatt-host";
/// The facade crate: it has no explicit feature list for the host but a `default` feature that
/// must switch on the same set.
const FACADE: &str = "ahornblatt";

/// Host default features that a crate deliberately leaves off: `(crate, feature, reason)`. A new
/// entry needs a reason; an entry for a feature the crate does enable is reported as stale.
pub const HOST_FEATURE_EXCLUSIONS: &[(&str, &str, &str)] = &[];

/// Violations of "an app that lists host features lists all of its default features":
/// `metadata` is the output of `cargo metadata --no-deps`.
///
/// Background: `tool-network` was added to the host's default features but missing in the explicit
/// lists of the studio and the CLI, so their builds failed at runtime with "this build has no
/// network for tools" while every test of the workspace (features unified) passed.
pub fn host_feature_violations(metadata: &Value) -> Vec<String> {
    host_feature_violations_with(metadata, HOST_FEATURE_EXCLUSIONS)
}

/// [`host_feature_violations`] with the given exclusion table (tests use their own).
pub fn host_feature_violations_with(
    metadata: &Value,
    exclusions: &[(&str, &str, &str)],
) -> Vec<String> {
    let packages = metadata["packages"].as_array().cloned().unwrap_or_default();
    let Some(host) = packages.iter().find(|p| p["name"] == HOST) else {
        return Vec::new();
    };
    let defaults = names(&host["features"]["default"]);
    let mut violations = Vec::new();
    for package in &packages {
        let name = package["name"].as_str().unwrap_or_default();
        let enabled = if name == FACADE {
            facade_host_features(package)
        } else {
            match explicit_host_features(package) {
                Some(features) => features,
                None => continue,
            }
        };
        let excluded = |feature: &str| {
            exclusions
                .iter()
                .any(|(krate, excluded, _)| *krate == name && *excluded == feature)
        };
        for feature in &defaults {
            if !enabled.contains(feature) && !excluded(feature) {
                violations.push(format!(
                    "{name} does not enable the default feature `{feature}` of {HOST}: add `{feature}` \
                     to {} in its Cargo.toml (a default feature that one app leaves off fails at runtime \
                     with \"this build has no …\", not at build time); only when the crate really must go \
                     without it, list it with the reason in `HOST_FEATURE_EXCLUSIONS` (xtask/src/rules.rs)",
                    if name == FACADE {
                        format!("the `default` feature (forward it as `{feature} = [\"{HOST}/{feature}\"]`)")
                    } else {
                        format!("the feature list of its {HOST} dependency")
                    }
                ));
            }
        }
        for (krate, feature, _) in exclusions {
            if *krate == name && enabled.contains(&(*feature).to_owned()) {
                violations.push(format!(
                    "HOST_FEATURE_EXCLUSIONS lists `{feature}` for {name}, which enables it: remove the \
                     stale entry from xtask/src/rules.rs"
                ));
            }
        }
    }
    violations
}

fn names(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect()
}

/// The features of the normal dependency on the host of a crate that gives an explicit list
/// (`features = […]`); `None` for a crate without one (the plain `workspace = true`: its own
/// features decide), and for dev dependencies, which only widen a test build.
fn explicit_host_features(package: &Value) -> Option<Vec<String>> {
    package["dependencies"]
        .as_array()?
        .iter()
        .find(|d| d["name"] == HOST && d["kind"].is_null())
        .map(|d| names(&d["features"]))
        .filter(|features| !features.is_empty())
}

/// The host features that the `default` feature of the facade switches on, following the
/// facade's own features (`ollama = ["…", "ahornblatt-host/ollama"]`).
fn facade_host_features(package: &Value) -> Vec<String> {
    let table = &package["features"];
    let mut seen = Vec::new();
    let mut stack = names(&table["default"]);
    let mut host = Vec::new();
    while let Some(feature) = stack.pop() {
        if seen.contains(&feature) {
            continue;
        }
        if let Some(rest) = feature.strip_prefix(&format!("{HOST}/")) {
            host.push(rest.to_owned());
        }
        stack.extend(names(&table[feature.as_str()]));
        seen.push(feature);
    }
    host
}

/// Where the studio reads the registry settings: only this file may build them from the
/// environment, because it adds the credentials stored in the workspace's deployment setup.
const STUDIO_REGISTRY_HELPER: &str = "crates/apps/ahornblatt-studio/src/registry_auth.rs";
/// Source folder of the studio backend.
const STUDIO_SRC: &str = "crates/apps/ahornblatt-studio/src/";
/// The test kit may touch modes: it is where the helpers live.
const TEST_KIT: &str = "crates/support/ahornblatt-test/";
/// The rule's own test holds the bad patterns as text.
const RULE_FIXTURES: &str = "xtask/tests/source_rules.rs";

/// Lines of code of `content` with their number (from 1): without whole-line comments.
fn code_lines(content: &str) -> impl Iterator<Item = (usize, &str)> {
    content
        .lines()
        .enumerate()
        .map(|(index, line)| (index + 1, line))
        .filter(|(_, line)| !line.trim_start().starts_with("//"))
}

/// Violations of "the studio reads the registry settings through `studio_registry`":
/// `sources` are the `(path from the workspace root, content)` pairs of Rust files. In the studio's
/// `src/` (except `registry_auth.rs`), `RegistryConfig::from_env`, `RegistryAuth::from_env` and the
/// string `"AHORNBLATT_REGISTRY_AUTH"` are forbidden.
///
/// Background: the publish path built its registry settings from the environment and forgot the
/// credentials stored in the deployment setup, so a publish was refused although the catalog worked.
pub fn registry_auth_violations(sources: &[(String, String)]) -> Vec<String> {
    const FORBIDDEN: [&str; 3] = [
        "RegistryConfig::from_env",
        "RegistryAuth::from_env",
        "\"AHORNBLATT_REGISTRY_AUTH\"",
    ];
    let mut violations = Vec::new();
    for (path, content) in sources {
        if !path.starts_with(STUDIO_SRC) || path == STUDIO_REGISTRY_HELPER {
            continue;
        }
        for (number, line) in code_lines(content) {
            for pattern in FORBIDDEN.iter().filter(|pattern| line.contains(**pattern)) {
                violations.push(format!(
                    "{path}:{number} uses `{pattern}`: get the registry settings with `studio_registry` \
                     (`state.studio_registry(&workspace_id)?`, src/registry_auth.rs), which adds the \
                     credentials stored in the workspace's deployment setup; settings built from the \
                     environment alone miss them (a publish was refused for exactly this). If the \
                     environment needs another variable, extend the helper, not the caller"
                ));
            }
        }
    }
    violations
}

/// Violations of "a test does not make a script executable by hand": in test code (`tests/` and
/// everything after the first `#[cfg(test)]` of a `src/` file) outside the test kit, a
/// `set_permissions(…)` or `….set_mode(…)` (the method of `PermissionsExt`; the test kit's function
/// `ahornblatt_test::set_mode` is the way to set a mode) statement with a mode that has the owner's rwx bits
/// (`0o7xx`) is forbidden.
///
/// Background: a script written by hand and started at once fails sporadically with ETXTBSY
/// ("Text file busy") when another test thread forks between the write and the start.
pub fn test_script_mode_violations(sources: &[(String, String)]) -> Vec<String> {
    let mut violations = Vec::new();
    for (path, content) in sources {
        if path.starts_with(TEST_KIT) || path == RULE_FIXTURES {
            continue;
        }
        let lines: Vec<(usize, &str)> = code_lines(content).collect();
        let first_test_line = if path.contains("/tests/") {
            Some(0)
        } else if path.contains("/src/") {
            lines
                .iter()
                .position(|(_, line)| line.contains("#[cfg(test)]"))
        } else {
            None
        };
        let Some(first) = first_test_line else {
            continue;
        };
        for (index, (number, line)) in lines.iter().enumerate().skip(first) {
            if !(line.contains("set_permissions(") || line.contains(".set_mode(")) {
                continue;
            }
            // The statement: this line to the one that ends it, at most four lines.
            let mut statement = String::new();
            for (_, next) in lines.iter().skip(index).take(4) {
                statement.push_str(next);
                if next.trim_end().ends_with(';') {
                    break;
                }
            }
            if has_owner_rwx_mode(&statement) {
                violations.push(format!(
                    "{path}:{number} sets an executable mode by hand in test code: write the script with \
                     `ahornblatt_test::write_script(path, content)` or `TestDir::write_script(name, \
                     content)`, which waits until it can start; a script written and marked executable by \
                     hand fails sporadically with ETXTBSY (\"Text file busy\", os error 26) when another \
                     test thread forks in between. For the mode of a directory or data file use \
                     `ahornblatt_test::set_mode`"
                ));
            }
        }
    }
    violations
}

/// Does `text` contain a mode literal `0o7xx`?
fn has_owner_rwx_mode(text: &str) -> bool {
    text.match_indices("0o7").any(|(at, _)| {
        let digits = &text[at + 3..];
        digits.len() >= 2 && digits.bytes().take(2).all(|b| (b'0'..=b'7').contains(&b))
    })
}

/// Reads the Rust files of the workspace (`crates/` and `xtask/`, no build output) and returns the
/// violations of the source rules above.
pub fn source_rule_violations(workspace_root: &std::path::Path) -> Result<Vec<String>, String> {
    let mut sources = Vec::new();
    let mut stack = vec![workspace_root.join("crates"), workspace_root.join("xtask")];
    while let Some(dir) = stack.pop() {
        for entry in
            std::fs::read_dir(&dir).map_err(|error| format!("{}: {error}", dir.display()))?
        {
            let path = entry.map_err(|error| error.to_string())?.path();
            if path.is_dir() {
                if path.file_name().is_some_and(|name| name != "target") {
                    stack.push(path);
                }
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                let relative = path
                    .strip_prefix(workspace_root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/");
                let content = std::fs::read_to_string(&path)
                    .map_err(|error| format!("{}: {error}", path.display()))?;
                sources.push((relative, content));
            }
        }
    }
    sources.sort();
    let mut violations = registry_auth_violations(&sources);
    violations.extend(test_script_mode_violations(&sources));
    Ok(violations)
}
