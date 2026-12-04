//! Rule: an app that lists features of the host lists all of the host's default features
//! (`tool-network` was missing in the studio and the CLI and failed at runtime).

use serde_json::{Value, json};
use xtask::rules::{host_feature_violations, host_feature_violations_with};

fn host() -> Value {
    json!({
        "name": "ahornblatt-host",
        "dependencies": [],
        "features": { "default": ["ollama", "tool-network"], "ollama": [], "tool-network": ["sandbox"] }
    })
}

fn app(name: &str, features: &[&str]) -> Value {
    json!({
        "name": name,
        "features": {},
        "dependencies": [{ "name": "ahornblatt-host", "kind": null, "features": features }]
    })
}

fn metadata(packages: Vec<Value>) -> Value {
    json!({ "packages": packages })
}

#[test]
fn an_app_missing_a_default_feature_of_the_host_is_reported_with_the_fix() {
    let violations =
        host_feature_violations(&metadata(vec![host(), app("ahornblatt-cli", &["ollama"])]));

    assert_eq!(violations.len(), 1, "{violations:?}");
    let message = &violations[0];
    assert!(
        message.contains("ahornblatt-cli") && message.contains("tool-network"),
        "{message}"
    );
    assert!(
        message.contains("add `tool-network` to the feature list"),
        "{message}"
    );
}

#[test]
fn an_app_with_all_default_features_passes() {
    let violations = host_feature_violations(&metadata(vec![
        host(),
        app("ahornblatt-cli", &["ollama", "tool-network", "mcp"]),
    ]));

    assert!(violations.is_empty(), "{violations:?}");
}

#[test]
fn a_crate_without_an_explicit_list_and_a_dev_dependency_are_not_judged() {
    let plain = json!({ "name": "ahornblatt-server", "features": {}, "dependencies": [
        { "name": "ahornblatt-host", "kind": null, "features": [] },
        { "name": "ahornblatt-host", "kind": "dev", "features": ["mcp"] } ] });

    assert!(host_feature_violations(&metadata(vec![host(), plain])).is_empty());
}

#[test]
fn an_excluded_feature_is_allowed_and_a_stale_exclusion_is_reported() {
    let table: &[(&str, &str, &str)] = &[("ahornblatt-studio", "otel", "a reason")];
    let mut host = host();
    host["features"]["default"] = json!(["ollama", "otel"]);
    let without = metadata(vec![host.clone(), app("ahornblatt-studio", &["ollama"])]);
    assert!(host_feature_violations_with(&without, table).is_empty());

    let with = metadata(vec![host, app("ahornblatt-studio", &["ollama", "otel"])]);
    let violations = host_feature_violations_with(&with, table);
    assert_eq!(violations.len(), 1, "{violations:?}");
    assert!(violations[0].contains("stale"), "{violations:?}");
}

#[test]
fn the_facade_default_must_switch_on_every_host_default_feature() {
    let facade = |forwarded: Value| {
        json!({
            "name": "ahornblatt",
            "dependencies": [{ "name": "ahornblatt-host", "kind": null, "features": [] }],
            "features": { "default": ["ollama", "tool-network"], "ollama": ["ahornblatt-host/ollama"], "tool-network": forwarded }
        })
    };

    let broken = host_feature_violations(&metadata(vec![host(), facade(json!(["sandbox"]))]));
    assert_eq!(broken.len(), 1, "{broken:?}");
    assert!(
        broken[0].contains("ahornblatt does not enable") && broken[0].contains("tool-network"),
        "{broken:?}"
    );

    let fine = host_feature_violations(&metadata(vec![
        host(),
        facade(json!(["ahornblatt-host/tool-network"])),
    ]));
    assert!(fine.is_empty(), "{fine:?}");
}

#[test]
fn the_real_workspace_enables_every_default_feature_of_the_host() {
    let metadata = xtask::arch::cargo_metadata().unwrap();
    let violations = host_feature_violations(&metadata);
    assert!(violations.is_empty(), "{}", violations.join("\n"));
}
