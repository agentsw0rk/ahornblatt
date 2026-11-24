//! The registry of a harness's default image (ADR-0128 H7): `[harness] registry` of the nearest
//! `grauwolf.toml` above the harness file.

use grauwolf_test::TestDir;

#[test]
fn the_registry_comes_from_the_nearest_grauwolf_toml_above_the_harness_file() {
    let dir = TestDir::new("harness-registry");
    std::fs::create_dir_all(dir.join("harnesses")).unwrap();
    std::fs::write(
        dir.join("grauwolf.toml"),
        "[credentials]\n\n[harness]\nregistry = \"ghcr.io/agentsw0rk\"\n",
    )
    .unwrap();
    let harness = dir.join("harnesses/bot.harness.json");

    assert_eq!(
        grauwolf_agent_tree::harness_registry(&harness),
        Ok(Some("ghcr.io/agentsw0rk".to_owned()))
    );
}

fn config_in(dir: &TestDir, toml: &str) -> std::path::PathBuf {
    std::fs::create_dir_all(dir.join("harnesses")).unwrap();
    std::fs::write(dir.join("grauwolf.toml"), toml).unwrap();
    dir.join("harnesses/bot.harness.json")
}

#[test]
fn the_name_prefix_and_the_folder_of_the_config_are_read() {
    let dir = TestDir::new("harness-prefix");
    let harness = config_in(&dir, "[harness]\nname_prefix = \"acme-\"\n");

    let config = grauwolf_agent_tree::harness_config(&harness).unwrap();

    assert_eq!(config.name_prefix.as_deref(), Some("acme-"));
    assert_eq!(config.root.as_deref(), Some(dir.path()));
}

#[test]
fn a_name_prefix_that_is_no_label_start_is_an_error_naming_file_and_key() {
    let dir = TestDir::new("harness-bad-prefix");
    let harness = config_in(&dir, "[harness]\nname_prefix = \"Acme_\"\n");

    let error = grauwolf_agent_tree::harness_config(&harness).unwrap_err();

    assert!(
        error.contains(
            "grauwolf.toml: [harness] name_prefix 'Acme_' must be the start of a DNS label"
        ),
        "{error}"
    );
}

#[test]
fn the_ollama_host_is_read_with_its_scheme_and_checked() {
    let dir = TestDir::new("harness-ollama-host");
    let harness = config_in(
        &dir,
        "[harness]\nollama_host = \"http://ollama.ollama.svc:11434\"\n",
    );
    let config = grauwolf_agent_tree::harness_config(&harness).unwrap();
    assert_eq!(
        config.ollama_host.as_deref(),
        Some("http://ollama.ollama.svc:11434")
    );

    let bad = TestDir::new("harness-ollama-host-bad");
    let harness = config_in(
        &bad,
        "[harness]\nollama_host = \"http://localhost:11434\"\n",
    );
    let error = grauwolf_agent_tree::harness_config(&harness).unwrap_err();
    assert!(
        error.contains("grauwolf.toml: [harness] ollama_host 'http://localhost:11434'")
            && error.contains("localhost inside a pod is the pod itself"),
        "{error}"
    );
}
