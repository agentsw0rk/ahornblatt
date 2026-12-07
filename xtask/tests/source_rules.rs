//! Rules over the Rust sources: the studio reads registry settings only through its helper
//! (`studio_registry`), and tests write scripts only with the test kit (ETXTBSY).

use xtask::rules::{
    registry_auth_violations, source_rule_violations, test_script_mode_violations,
    untracked_source_violations,
};

fn source(path: &str, content: &str) -> Vec<(String, String)> {
    vec![(path.to_owned(), content.to_owned())]
}

const STUDIO: &str = "crates/apps/ahornblatt-studio/src";

#[test]
fn registry_config_from_the_environment_in_the_studio_is_reported_with_the_helper() {
    let sources = source(
        &format!("{STUDIO}/tool_catalog_api.rs"),
        "fn f() {\n    let config = RegistryConfig::from_env(&*state.env);\n}\n",
    );

    let violations = registry_auth_violations(&sources);

    assert_eq!(violations.len(), 1, "{violations:?}");
    assert!(
        violations[0].contains("tool_catalog_api.rs:2"),
        "{violations:?}"
    );
    assert!(violations[0].contains("studio_registry"), "{violations:?}");
}

#[test]
fn registry_auth_from_env_and_the_variable_name_are_reported_too() {
    let sources = source(
        &format!("{STUDIO}/runs.rs"),
        "let a = RegistryAuth::from_env(env);\nif name == \"AHORNBLATT_REGISTRY_AUTH\" {}\n",
    );

    assert_eq!(registry_auth_violations(&sources).len(), 2);
}

#[test]
fn the_helper_itself_comments_and_other_crates_are_not_reported() {
    let code = "let c = RegistryConfig::from_env(env);\n";
    assert!(
        registry_auth_violations(&source(&format!("{STUDIO}/registry_auth.rs"), code)).is_empty()
    );
    assert!(
        registry_auth_violations(&source("crates/apps/ahornblatt-cli/src/main.rs", code))
            .is_empty()
    );
    let comment = "/// reads `RegistryConfig::from_env` and \"AHORNBLATT_REGISTRY_AUTH\"\n";
    assert!(registry_auth_violations(&source(&format!("{STUDIO}/api.rs"), comment)).is_empty());
    let message = "\"set credentials in AHORNBLATT_REGISTRY_AUTH (JSON map)\"\n";
    assert!(registry_auth_violations(&source(&format!("{STUDIO}/api.rs"), message)).is_empty());
}

#[test]
fn an_executable_mode_set_by_hand_in_an_integration_test_is_reported_with_the_helper() {
    let sources = source(
        "crates/adapters/ahornblatt-x/tests/t.rs",
        "fn f() {\n    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();\n}\n",
    );

    let violations = test_script_mode_violations(&sources);

    assert_eq!(violations.len(), 1, "{violations:?}");
    assert!(violations[0].contains("t.rs:2"), "{violations:?}");
    assert!(
        violations[0].contains("write_script") && violations[0].contains("ETXTBSY"),
        "{violations:?}"
    );
}

#[test]
fn a_statement_wrapped_over_lines_and_set_mode_are_reported() {
    let wrapped = source(
        "crates/x/tests/t.rs",
        "std::fs::set_permissions(\n    &p,\n    Permissions::from_mode(0o700),\n)\n.unwrap();\n",
    );
    assert_eq!(test_script_mode_violations(&wrapped).len(), 1);
    let set_mode = source("crates/x/tests/t.rs", "perms.set_mode(0o755);\n");
    assert_eq!(test_script_mode_violations(&set_mode).len(), 1);
}

#[test]
fn only_test_code_is_judged_and_the_test_kit_is_exempt() {
    let code = "std::fs::set_permissions(dir, Permissions::from_mode(0o700)).unwrap();\n";
    // Production code (before `#[cfg(test)]`) may set modes.
    assert!(test_script_mode_violations(&source("crates/x/src/keys.rs", code)).is_empty());
    // The same line after `#[cfg(test)]` is test code.
    let with_tests = format!("{code}#[cfg(test)]\nmod tests {{\n{code}}}\n");
    let violations = test_script_mode_violations(&source("crates/x/src/keys.rs", &with_tests));
    assert_eq!(violations.len(), 1, "{violations:?}");
    assert!(violations[0].contains("keys.rs:4"), "{violations:?}");
    // The test kit holds the helpers.
    assert!(
        test_script_mode_violations(&source(
            "crates/support/ahornblatt-test/src/script.rs",
            code
        ))
        .is_empty()
    );
    // The test kit's function is the way to set the mode of a directory.
    let kit = "ahornblatt_test::set_mode(&dir, 0o755);\nset_mode(&dir, 0o755);\n";
    assert!(test_script_mode_violations(&source("crates/x/tests/t.rs", kit)).is_empty());
    // Modes without the owner's rwx bits and mode checks are fine.
    let fine = "set_permissions(f, Permissions::from_mode(0o644)).unwrap();\nassert_eq!(mode & 0o777, 0o700);\n";
    assert!(test_script_mode_violations(&source("crates/x/tests/t.rs", fine)).is_empty());
}

#[test]
fn the_real_sources_follow_the_source_rules() {
    let root = xtask::arch::workspace_root().unwrap();
    let violations = source_rule_violations(&root).unwrap();
    assert!(violations.is_empty(), "{}", violations.join("\n"));
}

fn paths(list: &[&str]) -> Vec<String> {
    list.iter().map(|path| (*path).to_owned()).collect()
}

#[test]
fn untracked_files_under_the_source_paths_are_reported_with_the_fix() {
    let untracked = paths(&[
        "crates/domain/ahornblatt-x/src/identity.rs",
        "xtask/tests/new.rs",
        "studio/web/lib/new.ts",
        "examples/a.yaml",
        "scripts/new.sh",
        "docs/user-guide/examples/b.yaml",
    ]);

    let violations = untracked_source_violations(&untracked);

    assert_eq!(violations.len(), 6, "{violations:?}");
    assert!(violations[0].contains("identity.rs"), "{violations:?}");
    assert!(violations[0].contains("git add"), "{violations:?}");
    assert!(violations[0].contains(".gitignore"), "{violations:?}");
}

#[test]
fn untracked_files_outside_the_source_paths_are_not_reported() {
    let untracked = paths(&[
        ".codex/config.toml",
        "docs/assets/site/screen1.png",
        "MyCodingWorkflow.md",
        "crates-notes.txt",
    ]);

    assert!(untracked_source_violations(&untracked).is_empty());
}
