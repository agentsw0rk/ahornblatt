//! The tool policy a worker pod carries (ADR-0142 gaps, part 3): a self-contained copy of the
//! workspace's `[tool_packages]` rules and the keys they name.

use ahornblatt_agent_tree::{PodPolicy, nearest_policy_file};
use ahornblatt_test::TestDir;
use ahornblatt_tools::ToolPolicy;

const PEM: &str = "-----BEGIN PUBLIC KEY-----\nMFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEexample\n-----END PUBLIC KEY-----\n";

fn file_of(files: &[(String, String)], name: &str) -> String {
    files
        .iter()
        .find(|(file, _)| file == name)
        .unwrap_or_else(|| {
            panic!(
                "no {name} in {:?}",
                files.iter().map(|f| &f.0).collect::<Vec<_>>()
            )
        })
        .1
        .clone()
}

#[test]
fn a_workspace_without_tool_rules_carries_nothing() {
    let dir = TestDir::new("pod-policy-none");
    std::fs::write(
        dir.join("ahornblatt.toml"),
        "[harness]\nregistry = \"r.example.com\"\n",
    )
    .unwrap();

    assert_eq!(PodPolicy::read(&dir.join("ahornblatt.toml")).unwrap(), None);
}

#[test]
fn the_rules_and_the_keys_they_name_travel_as_self_contained_files() {
    let dir = TestDir::new("pod-policy-rules");
    std::fs::create_dir_all(dir.join("keys")).unwrap();
    std::fs::write(dir.join("keys/own.pub"), PEM).unwrap();
    std::fs::write(
        dir.join("keys/signers"),
        "# owners\nowner-tags ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIA\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("ahornblatt.toml"),
        "[credentials.variables]\nX = \"openbao:kv/x#value\"\n\n[harness]\nregistry = \"r.example.com\"\n\n[tool_packages]\nrequire_signatures = true\nallowed_git_hosts = [\"github.com/acme\"]\nallowed_registries = [\"ghcr.io\"]\noci_keys = [\"keys/own.pub\"]\ngit_allowed_signers = \"keys/signers\"\nallowed_network_hosts = [\"api.example.com\"]\nallow_insecure_http = false\nmax_network_response_bytes = 1000\n",
    )
    .unwrap();

    let policy = PodPolicy::read(&dir.join("ahornblatt.toml"))
        .unwrap()
        .unwrap();
    let files = policy.files();

    let text = file_of(&files, "ahornblatt.toml");
    assert!(
        !text.contains("credentials") && !text.contains("harness"),
        "{text}"
    );
    let parsed = ToolPolicy::parse(&text).unwrap();
    assert!(parsed.require_signatures);
    assert_eq!(
        parsed.allowed_git_hosts,
        Some(vec!["github.com/acme".to_owned()])
    );
    assert_eq!(parsed.allowed_registries, Some(vec!["ghcr.io".to_owned()]));
    assert_eq!(parsed.oci_keys, vec!["policy-oci-0.pub".to_owned()]);
    assert_eq!(
        parsed.git_allowed_signers.as_deref(),
        Some("policy-signers")
    );
    assert_eq!(
        parsed.allowed_network_hosts,
        Some(vec!["api.example.com".to_owned()])
    );
    assert_eq!(parsed.allow_insecure_http, Some(false));
    assert_eq!(parsed.max_network_response_bytes, Some(1000));
    assert_eq!(file_of(&files, "policy-oci-0.pub"), PEM);
    assert_eq!(
        file_of(&files, "policy-signers").trim(),
        "owner-tags ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIA"
    );
    assert_eq!(files.len(), 3);
}

#[test]
fn the_studio_wide_keys_are_added_never_replaced() {
    let dir = TestDir::new("pod-policy-inherit");
    std::fs::write(
        dir.join("signers"),
        "own ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIA\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("ahornblatt.toml"),
        "[tool_packages]\nrequire_signatures = true\ngit_allowed_signers = \"signers\"\n",
    )
    .unwrap();

    let policy = PodPolicy::read(&dir.join("ahornblatt.toml"))
        .unwrap()
        .unwrap()
        .with_inherited(
            &[PEM.to_owned()],
            &["* ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIB".to_owned()],
        );
    let files = policy.files();

    let signers = file_of(&files, "policy-signers");
    assert!(
        signers.contains("own ssh-ed25519") && signers.contains("* ssh-ed25519"),
        "{signers}"
    );
    assert_eq!(file_of(&files, "policy-oci-0.pub"), PEM);
    assert!(ToolPolicy::parse(&file_of(&files, "ahornblatt.toml")).is_ok());
}

#[test]
fn a_key_file_that_cannot_be_read_names_the_file() {
    let dir = TestDir::new("pod-policy-missing-key");
    std::fs::write(
        dir.join("ahornblatt.toml"),
        "[tool_packages]\nrequire_signatures = true\noci_keys = [\"gone.pub\"]\n",
    )
    .unwrap();

    let error = PodPolicy::read(&dir.join("ahornblatt.toml")).unwrap_err();

    assert!(error.contains("gone.pub"), "{error}");
}

#[test]
fn an_invalid_policy_is_an_error_naming_its_file() {
    let dir = TestDir::new("pod-policy-invalid");
    std::fs::write(
        dir.join("ahornblatt.toml"),
        "[tool_packages]\nnonsense = 1\n",
    )
    .unwrap();

    let error = PodPolicy::read(&dir.join("ahornblatt.toml")).unwrap_err();

    assert!(
        error.contains("ahornblatt.toml") && error.contains("nonsense"),
        "{error}"
    );
}

#[test]
fn the_policy_is_the_nearest_ahornblatt_toml_above_the_harness_file() {
    let dir = TestDir::new("pod-policy-nearest");
    std::fs::create_dir_all(dir.join("agents/team")).unwrap();
    std::fs::write(dir.join("ahornblatt.toml"), "").unwrap();
    std::fs::write(dir.join("agents/ahornblatt.toml"), "").unwrap();

    let found = nearest_policy_file(&dir.join("agents/team/w.harness.json")).unwrap();

    assert!(
        found.ends_with("agents/ahornblatt.toml"),
        "{}",
        found.display()
    );
}
