//! Rules of the layered architecture (ADR-0016).

use xtask::arch::{Dependency, DependencyKind, Layer, Package, check, facade_logic_violations};

fn package(name: &str, layer: Layer, deps: &[(&str, DependencyKind)]) -> Package {
    Package {
        name: name.into(),
        layer,
        dependencies: deps
            .iter()
            .map(|(name, kind)| Dependency {
                name: (*name).into(),
                kind: *kind,
            })
            .collect(),
    }
}

#[test]
fn domain_must_not_depend_on_adapters() {
    let packages = [
        package(
            "ahornblatt-llm",
            Layer::Domain,
            &[("ahornblatt-openai", DependencyKind::Normal)],
        ),
        package("ahornblatt-openai", Layer::Adapters, &[]),
    ];

    let violations = check(&packages);

    assert_eq!(violations.len(), 1, "{violations:?}");
    assert!(
        violations[0].contains("ahornblatt-llm") && violations[0].contains("ahornblatt-openai")
    );
}

#[test]
fn domain_uses_only_allowed_external_crates_and_the_testkit_only_for_tests() {
    let packages = [
        package(
            "ahornblatt-agents",
            Layer::Domain,
            &[
                ("serde", DependencyKind::Normal),
                ("tokio", DependencyKind::Normal),
                ("ahornblatt-test", DependencyKind::Normal),
                ("ahornblatt-codegen", DependencyKind::Normal),
                ("futures-executor", DependencyKind::Dev),
            ],
        ),
        package("ahornblatt-test", Layer::Support, &[]),
        package("ahornblatt-codegen", Layer::Support, &[]),
    ];

    let violations = check(&packages);

    assert_eq!(violations.len(), 2, "{violations:?}");
    assert!(violations.iter().any(|v| v.contains("tokio")));
    assert!(violations.iter().any(|v| v.contains("ahornblatt-test")));
}

#[test]
fn support_crates_stay_generic_except_the_testkit_on_domain() {
    let packages = [
        package(
            "ahornblatt-codegen",
            Layer::Support,
            &[("ahornblatt-spec", DependencyKind::Normal)],
        ),
        package(
            "ahornblatt-test",
            Layer::Support,
            &[
                ("ahornblatt-llm", DependencyKind::Normal),
                ("ahornblatt-openai", DependencyKind::Normal),
            ],
        ),
        package("ahornblatt-spec", Layer::Domain, &[]),
        package("ahornblatt-llm", Layer::Domain, &[]),
        package("ahornblatt-openai", Layer::Adapters, &[]),
    ];

    let violations = check(&packages);

    assert_eq!(violations.len(), 2, "{violations:?}");
    assert!(
        violations
            .iter()
            .any(|v| v.contains("ahornblatt-codegen") && v.contains("ahornblatt-spec"))
    );
    assert!(
        violations
            .iter()
            .any(|v| v.contains("ahornblatt-test") && v.contains("ahornblatt-openai"))
    );
}

#[test]
fn adapters_must_not_depend_on_apps() {
    let packages = [
        package(
            "ahornblatt-openai",
            Layer::Adapters,
            &[
                ("ahornblatt-llm-http", DependencyKind::Normal),
                ("ahornblatt", DependencyKind::Normal),
            ],
        ),
        package("ahornblatt-llm-http", Layer::Adapters, &[]),
        package("ahornblatt", Layer::Apps, &[]),
    ];

    let violations = check(&packages);

    assert_eq!(violations.len(), 1, "{violations:?}");
    assert!(
        violations[0].contains("ahornblatt-openai")
            && violations[0].contains("depend on ahornblatt (dependency)")
    );
}

use DependencyKind::{Build, Dev, Normal};

fn apps(name: &str, deps: &[(&str, DependencyKind)]) -> Package {
    package(name, Layer::Apps, deps)
}

#[test]
fn the_app_order_is_host_then_server_then_cli_then_nothing_above() {
    let packages = [
        apps(
            "ahornblatt-host",
            &[
                ("ahornblatt-server", Normal),
                ("ahornblatt-cli", Dev),
                ("ahornblatt", Normal),
            ],
        ),
        apps(
            "ahornblatt-server",
            &[
                ("ahornblatt-host", Normal),
                ("ahornblatt-cli", Normal),
                ("ahornblatt", Dev),
            ],
        ),
        apps(
            "ahornblatt-cli",
            &[
                ("ahornblatt-host", Normal),
                ("ahornblatt-server", Normal),
                ("ahornblatt", Build),
            ],
        ),
        apps(
            "ahornblatt",
            &[("ahornblatt-host", Normal), ("ahornblatt-server", Normal)],
        ),
    ];

    let violations = check(&packages);

    assert_eq!(violations.len(), 6, "{violations:#?}");
    for edge in [
        "ahornblatt-host (Apps) must not depend on ahornblatt-server (dependency)",
        "ahornblatt-host (Apps) must not depend on ahornblatt-cli (dev-dependency)",
        "ahornblatt-host (Apps) must not depend on ahornblatt (dependency)",
        "ahornblatt-server (Apps) must not depend on ahornblatt-cli (dependency)",
        "ahornblatt-server (Apps) must not depend on ahornblatt (dev-dependency)",
        "ahornblatt-cli (Apps) must not depend on ahornblatt (build-dependency)",
    ] {
        assert!(
            violations
                .iter()
                .any(|v| v.starts_with(edge) && v.contains("app order")),
            "missing: {edge}\n{violations:#?}"
        );
    }
}

#[test]
fn the_allowed_app_edges_pass() {
    let packages = [
        apps("ahornblatt-host", &[]),
        apps(
            "ahornblatt-server",
            &[("ahornblatt-host", Normal), ("ahornblatt-host", Dev)],
        ),
        apps(
            "ahornblatt-cli",
            &[("ahornblatt-host", Normal), ("ahornblatt-server", Normal)],
        ),
        apps(
            "ahornblatt",
            &[("ahornblatt-host", Normal), ("ahornblatt-server", Normal)],
        ),
    ];

    assert!(check(&packages).is_empty());
}

#[test]
fn lower_layers_never_depend_on_app_crates_not_even_for_tests() {
    let mut packages = vec![
        package("ahornblatt-llm", Layer::Domain, &[("ahornblatt-host", Dev)]),
        package(
            "ahornblatt-openai",
            Layer::Adapters,
            &[("ahornblatt-server", Normal)],
        ),
        package(
            "ahornblatt-test",
            Layer::Support,
            &[("ahornblatt", Dev), ("ahornblatt-cli", Build)],
        ),
    ];
    for name in [
        "ahornblatt-host",
        "ahornblatt-server",
        "ahornblatt-cli",
        "ahornblatt",
    ] {
        packages.push(apps(name, &[]));
    }

    let violations = check(&packages);

    assert_eq!(violations.len(), 4, "{violations:#?}");
    assert!(
        violations
            .iter()
            .all(|v| v.contains("never depend on the app crates"))
    );
    assert!(violations.iter().any(|v| {
        v.starts_with("ahornblatt-llm (Domain) must not depend on ahornblatt-host (dev-dependency)")
    }));
}

#[test]
fn the_facade_may_contain_re_exports_macros_and_features_only() {
    let clean = "//! The fn and struct of docs do not count.\n\
        pub use ahornblatt_agents as agents;\n\
        #[cfg(feature = \"macros\")]\n\
        pub use ahornblatt_macros::{facade_tool as tool, facade_toolset as toolset};\n";
    let logic =
        "pub use ahornblatt_agents as agents;\npub fn helper() -> u8 { 1 } // fn in a comment\n";

    assert!(facade_logic_violations(&[("src/lib.rs".into(), clean.into())]).is_empty());
    let violations = facade_logic_violations(&[("src/lib.rs".into(), logic.into())]);

    assert_eq!(violations.len(), 1, "{violations:?}");
    assert!(violations[0].contains("src/lib.rs:2") && violations[0].contains("`fn`"));
    assert!(violations[0].contains("no logic"));
}

fn domain(name: &str, deps: &[(&str, DependencyKind)]) -> Package {
    package(name, Layer::Domain, deps)
}

#[test]
fn the_spec_crates_depend_only_downwards() {
    let packages = [
        domain("ahornblatt-graph", &[("ahornblatt-spec-model", Normal)]),
        domain(
            "ahornblatt-spec-model",
            &[
                ("ahornblatt-strategies", Normal),
                ("ahornblatt-spec", Dev),
                ("ahornblatt-graph", Normal),
            ],
        ),
        domain(
            "ahornblatt-strategies",
            &[
                ("ahornblatt-spec", Build),
                ("ahornblatt-spec-model", Normal),
                ("ahornblatt-graph", Normal),
            ],
        ),
        domain("ahornblatt-spec", &[]),
    ];

    let violations = check(&packages);

    assert_eq!(violations.len(), 4, "{violations:#?}");
    for edge in [
        "ahornblatt-graph must not depend on ahornblatt-spec-model (Normal)",
        "ahornblatt-spec-model must not depend on ahornblatt-strategies (Normal)",
        "ahornblatt-spec-model must not depend on ahornblatt-spec (Dev)",
        "ahornblatt-strategies must not depend on ahornblatt-spec (Build)",
    ] {
        assert!(
            violations
                .iter()
                .any(|v| v.starts_with(edge) && v.contains("rule spec crates")),
            "missing: {edge}\n{violations:#?}"
        );
    }
}

#[test]
fn the_allowed_spec_crate_edges_pass() {
    let packages = [
        domain("ahornblatt-graph", &[]),
        domain("ahornblatt-spec-model", &[("ahornblatt-graph", Normal)]),
        domain(
            "ahornblatt-strategies",
            &[
                ("ahornblatt-spec-model", Normal),
                ("ahornblatt-graph", Normal),
                ("ahornblatt-spec-model", Dev),
            ],
        ),
        domain(
            "ahornblatt-spec",
            &[
                ("ahornblatt-strategies", Normal),
                ("ahornblatt-spec-model", Normal),
                ("ahornblatt-graph", Normal),
            ],
        ),
    ];

    assert!(check(&packages).is_empty());
}

#[test]
fn the_tools_program_depends_on_no_other_app_crate() {
    let packages = [
        apps("ahornblatt-host", &[]),
        apps("ahornblatt-server", &[("ahornblatt-host", Normal)]),
        apps(
            "ahornblatt-tools-app",
            &[
                ("ahornblatt-host", Normal),
                ("ahornblatt-server", Dev),
                ("ahornblatt-cli", Build),
                ("ahornblatt", Normal),
            ],
        ),
        apps("ahornblatt-cli", &[]),
        apps("ahornblatt", &[]),
    ];

    let violations = check(&packages);

    assert_eq!(violations.len(), 4, "{violations:#?}");
    for edge in [
        "ahornblatt-tools-app (Apps) must not depend on ahornblatt-host (dependency)",
        "ahornblatt-tools-app (Apps) must not depend on ahornblatt-server (dev-dependency)",
        "ahornblatt-tools-app (Apps) must not depend on ahornblatt-cli (build-dependency)",
        "ahornblatt-tools-app (Apps) must not depend on ahornblatt (dependency)",
    ] {
        assert!(
            violations
                .iter()
                .any(|v| v.starts_with(edge) && v.contains("ahornblatt-tools")),
            "missing: {edge}\n{violations:#?}"
        );
    }
}

#[test]
fn the_cli_may_depend_on_the_tools_program_but_no_lower_layer_may() {
    let packages = [
        apps("ahornblatt-tools-app", &[]),
        apps("ahornblatt-cli", &[("ahornblatt-tools-app", Normal)]),
        apps("ahornblatt-host", &[("ahornblatt-tools-app", Normal)]),
        package(
            "ahornblatt-toolpkg",
            Layer::Adapters,
            &[("ahornblatt-tools-app", Dev)],
        ),
    ];

    let violations = check(&packages);

    assert_eq!(violations.len(), 2, "{violations:#?}");
    assert!(violations.iter().any(|v| v.starts_with("ahornblatt-host")));
    assert!(
        violations
            .iter()
            .any(|v| v.starts_with("ahornblatt-toolpkg"))
    );
}

#[test]
fn the_dependency_closure_counts_normal_dependencies_only() {
    use serde_json::json;
    let metadata = json!({ "resolve": { "nodes": [
        { "id": "app", "deps": [
            { "pkg": "a", "dep_kinds": [{ "kind": null }] },
            { "pkg": "dev-only", "dep_kinds": [{ "kind": "dev" }] },
            { "pkg": "b", "dep_kinds": [{ "kind": "dev" }, { "kind": null }] } ] },
        { "id": "a", "deps": [ { "pkg": "c", "dep_kinds": [{ "kind": null }] } ] },
        { "id": "b", "deps": [ { "pkg": "c", "dep_kinds": [{ "kind": null }] } ] },
        { "id": "c", "deps": [ { "pkg": "build-only", "dep_kinds": [{ "kind": "build" }] } ] },
        { "id": "dev-only", "deps": [] }, { "id": "build-only", "deps": [] }
    ] } });

    // a, b, c: the crate itself, dev and build dependencies do not count.
    assert_eq!(
        xtask::arch::normal_dependency_count(&metadata, "app"),
        Some(3)
    );
    assert_eq!(
        xtask::arch::normal_dependency_count(&metadata, "nope"),
        None
    );
}

#[test]
fn the_operator_program_depends_on_no_other_app_crate_and_nothing_depends_on_it() {
    let packages = [
        apps(
            "ahornblatt-k8-ops-app",
            &[("ahornblatt-host", Normal), ("ahornblatt-tools-app", Dev)],
        ),
        apps("ahornblatt-cli", &[("ahornblatt-k8-ops-app", Normal)]),
        apps("ahornblatt-host", &[]),
        apps("ahornblatt-tools-app", &[]),
        package(
            "ahornblatt-k8s",
            Layer::Adapters,
            &[("ahornblatt-k8-ops-app", Dev)],
        ),
    ];

    let violations = check(&packages);

    assert_eq!(violations.len(), 4, "{violations:#?}");
    for edge in [
        "ahornblatt-k8-ops-app (Apps) must not depend on ahornblatt-host (dependency)",
        "ahornblatt-k8-ops-app (Apps) must not depend on ahornblatt-tools-app (dev-dependency)",
        "ahornblatt-cli (Apps) must not depend on ahornblatt-k8-ops-app (dependency)",
        "ahornblatt-k8s (Adapters) must not depend on ahornblatt-k8-ops-app (dev-dependency)",
    ] {
        assert!(
            violations.iter().any(|v| v.starts_with(edge)),
            "missing: {edge}\n{violations:#?}"
        );
    }
}

#[test]
fn the_studio_may_use_host_and_server_but_nothing_depends_on_it() {
    let packages = [
        apps(
            "ahornblatt-studio",
            &[
                ("ahornblatt-host", Normal),
                ("ahornblatt-server", Normal),
                ("ahornblatt-cli", Dev),
            ],
        ),
        apps("ahornblatt-cli", &[("ahornblatt-studio", Normal)]),
        apps("ahornblatt-host", &[]),
        apps("ahornblatt-server", &[]),
        package(
            "ahornblatt-spec",
            Layer::Domain,
            &[("ahornblatt-studio", Dev)],
        ),
    ];

    let violations = check(&packages);

    assert_eq!(violations.len(), 3, "{violations:#?}");
    for edge in [
        "ahornblatt-studio (Apps) must not depend on ahornblatt-cli (dev-dependency)",
        "ahornblatt-cli (Apps) must not depend on ahornblatt-studio (dependency)",
        "ahornblatt-spec (Domain) must not depend on ahornblatt-studio (dev-dependency)",
    ] {
        assert!(
            violations.iter().any(|v| v.starts_with(edge)),
            "missing: {edge}\n{violations:#?}"
        );
    }
}
