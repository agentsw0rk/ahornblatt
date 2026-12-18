//! The registry of a harness's default image (ADR-0128 H7): `[harness] registry` of the nearest
//! `ahornblatt.toml` above the harness file.

use ahornblatt_test::TestDir;

#[test]
fn the_registry_comes_from_the_nearest_ahornblatt_toml_above_the_harness_file() {
    let dir = TestDir::new("harness-registry");
    std::fs::create_dir_all(dir.join("harnesses")).unwrap();
    std::fs::write(
        dir.join("ahornblatt.toml"),
        "[credentials]\n\n[harness]\nregistry = \"ghcr.io/agentsw0rk\"\n",
    )
    .unwrap();
    let harness = dir.join("harnesses/bot.harness.json");

    assert_eq!(
        ahornblatt_agent_tree::harness_registry(&harness),
        Ok(Some("ghcr.io/agentsw0rk".to_owned()))
    );
}

#[test]
fn the_kaniko_cache_is_off_by_default_and_its_size_is_checked() {
    let off = TestDir::new("harness-kaniko-off");
    let config = ahornblatt_agent_tree::harness_config(&config_in(&off, "[harness]\n")).unwrap();
    assert!(!config.kaniko_cache);
    assert_eq!(config.kaniko_cache_size, None);

    let on = TestDir::new("harness-kaniko-on");
    let harness = config_in(
        &on,
        "[harness]\nkaniko_cache = true\nkaniko_cache_size = \"50Gi\"\n",
    );
    let config = ahornblatt_agent_tree::harness_config(&harness).unwrap();
    assert!(config.kaniko_cache);
    assert_eq!(config.kaniko_cache_size.as_deref(), Some("50Gi"));

    for (text, expected) in [
        (
            "kaniko_cache = \"yes\"",
            "[harness] kaniko_cache must be true or false",
        ),
        (
            "kaniko_cache_size = \"lots\"",
            "[harness] kaniko_cache_size 'lots' must be a size such as 20Gi",
        ),
    ] {
        let dir = TestDir::new("harness-kaniko-bad");
        let error = ahornblatt_agent_tree::harness_config(&config_in(
            &dir,
            &format!("[harness]\n{text}\n"),
        ))
        .unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
}

fn config_in(dir: &TestDir, toml: &str) -> std::path::PathBuf {
    std::fs::create_dir_all(dir.join("harnesses")).unwrap();
    std::fs::write(dir.join("ahornblatt.toml"), toml).unwrap();
    dir.join("harnesses/bot.harness.json")
}

#[test]
fn the_name_prefix_and_the_folder_of_the_config_are_read() {
    let dir = TestDir::new("harness-prefix");
    let harness = config_in(&dir, "[harness]\nname_prefix = \"acme-\"\n");

    let config = ahornblatt_agent_tree::harness_config(&harness).unwrap();

    assert_eq!(config.name_prefix.as_deref(), Some("acme-"));
    assert_eq!(config.root.as_deref(), Some(dir.path()));
}

#[test]
fn a_name_prefix_that_is_no_label_start_is_an_error_naming_file_and_key() {
    let dir = TestDir::new("harness-bad-prefix");
    let harness = config_in(&dir, "[harness]\nname_prefix = \"Acme_\"\n");

    let error = ahornblatt_agent_tree::harness_config(&harness).unwrap_err();

    assert!(
        error.contains(
            "ahornblatt.toml: [harness] name_prefix 'Acme_' must be the start of a DNS label"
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
    let config = ahornblatt_agent_tree::harness_config(&harness).unwrap();
    assert_eq!(
        config.ollama_host.as_deref(),
        Some("http://ollama.ollama.svc:11434")
    );

    let bad = TestDir::new("harness-ollama-host-bad");
    let harness = config_in(
        &bad,
        "[harness]\nollama_host = \"http://localhost:11434\"\n",
    );
    let error = ahornblatt_agent_tree::harness_config(&harness).unwrap_err();
    assert!(
        error.contains("ahornblatt.toml: [harness] ollama_host 'http://localhost:11434'")
            && error.contains("localhost inside a pod is the pod itself"),
        "{error}"
    );
}

#[test]
fn the_workspace_trace_default_is_read_and_checked() {
    let dir = TestDir::new("harness-otel");
    let harness = config_in(
        &dir,
        "[harness]\notel = true\notel_endpoint = \"http://collector.obs.svc:4318\"\n",
    );
    let config = ahornblatt_agent_tree::harness_config(&harness).unwrap();
    assert!(config.otel);
    assert_eq!(
        config.otel_endpoint.as_deref(),
        Some("http://collector.obs.svc:4318")
    );

    let none = TestDir::new("harness-otel-none");
    let config = ahornblatt_agent_tree::harness_config(&config_in(&none, "[harness]\n")).unwrap();
    assert!(!config.otel && config.otel_endpoint.is_none());

    for (text, message) in [
        ("otel = \"yes\"", "[harness] otel must be true or false"),
        (
            "otel_endpoint = \"collector:4318\"",
            "[harness] otel_endpoint 'collector:4318'",
        ),
    ] {
        let bad = TestDir::new("harness-otel-bad");
        let harness = config_in(&bad, &format!("[harness]\n{text}\n"));
        let error = ahornblatt_agent_tree::harness_config(&harness).unwrap_err();
        assert!(error.contains(message), "{error}");
    }
}

#[test]
fn the_egress_settings_are_read_and_checked() {
    let dir = TestDir::new("harness-egress");
    let harness = config_in(
        &dir,
        "[harness]\negress_cluster_cidr = [\"10.0.0.0/8\", \"fd00::/8\"]\negress_dns_namespace = \"dns\"\negress_dns_selector = \"app=coredns\"\n",
    );
    let config = ahornblatt_agent_tree::harness_config(&harness).unwrap();
    assert_eq!(config.egress_cluster_cidr, ["10.0.0.0/8", "fd00::/8"]);
    assert_eq!(config.egress_dns_namespace.as_deref(), Some("dns"));
    assert_eq!(config.egress_dns_selector.as_deref(), Some("app=coredns"));

    let none = TestDir::new("harness-egress-none");
    let config = ahornblatt_agent_tree::harness_config(&config_in(&none, "[harness]\n")).unwrap();
    assert!(config.egress_cluster_cidr.is_empty());
    assert_eq!(config.egress_dns_namespace, None);

    for (text, expected) in [
        (
            "egress_cluster_cidr = [\"10.0.0.0\"]",
            "[harness] egress_cluster_cidr '10.0.0.0' must be a CIDR range",
        ),
        (
            "egress_cluster_cidr = \"10.0.0.0/8\"",
            "[harness] egress_cluster_cidr must be a list of texts",
        ),
        (
            "egress_dns_selector = \"kube-dns\"",
            "[harness] egress_dns_selector 'kube-dns' must be a label as key=value",
        ),
        (
            "egress_dns_namespace = \"Kube System\"",
            "[harness] egress_dns_namespace 'Kube System' must be a namespace name",
        ),
    ] {
        let bad = TestDir::new("harness-egress-bad");
        let error = ahornblatt_agent_tree::harness_config(&config_in(
            &bad,
            &format!("[harness]\n{text}\n"),
        ))
        .unwrap_err();
        assert!(error.contains(expected), "{error}");
    }
}
