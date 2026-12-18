#![cfg(feature = "testing")]

mod common;

use ahornblatt_cluster_setup::add::{AddRequest, add};
use ahornblatt_cluster_setup::doctor::{Check, Level, Section, collect};

fn find<'a>(checks: &'a [Check], name: &str) -> &'a Check {
    checks
        .iter()
        .find(|check| check.name == name)
        .unwrap_or_else(|| panic!("no check {name}"))
}

#[tokio::test]
async fn a_cluster_without_the_setup_passes_the_prerequisites_and_names_the_commands() {
    let env = common::env();
    let checks = collect(&env.services).await;
    let spire = find(&checks, "SPIRE server");
    assert_eq!(
        (spire.section, spire.level),
        (Section::Prerequisites, Level::Ok)
    );
    let oidc = find(&checks, "OIDC discovery provider");
    assert_eq!((oidc.section, oidc.level), (Section::Setup, Level::Fail));
    assert_eq!(
        oidc.fix.as_deref(),
        Some("run `ahornblatt-k8-ops oidc install`")
    );
}

#[tokio::test]
async fn the_pod_logs_line_reports_an_alloy_daemonset_and_its_absence() {
    let env = common::env();
    let checks = collect(&env.services).await;
    let line = find(&checks, "pod logs");
    assert_eq!(line.level, Level::Ok);
    assert!(
        line.message.contains("no Alloy DaemonSet"),
        "{}",
        line.message
    );

    let alloy = |ready: u64| {
        serde_json::json!({
            "metadata": { "name": "alloy", "namespace": "lgtm",
                "labels": { "app.kubernetes.io/name": "alloy" } },
            "status": { "desiredNumberScheduled": 2, "numberReady": ready }
        })
    };
    env.env
        .fake
        .insert("/apis/apps/v1/namespaces/lgtm/daemonsets/alloy", alloy(2));
    let line = find(&collect(&env.services).await, "pod logs").clone();
    assert_eq!(line.level, Level::Ok);
    assert!(
        line.message.contains("lgtm/alloy is running (2/2"),
        "{}",
        line.message
    );

    env.env
        .fake
        .insert("/apis/apps/v1/namespaces/lgtm/daemonsets/alloy", alloy(1));
    let line = find(&collect(&env.services).await, "pod logs").clone();
    assert_eq!(line.level, Level::Warn);
}

#[tokio::test]
async fn without_a_token_the_openbao_checks_warn_and_the_rest_runs() {
    let env = common::env();
    let services = common::without_token(&env);
    let checks = collect(&services).await;
    let token = find(&checks, "OpenBao token");
    assert_eq!(token.level, Level::Warn);
    assert!(token.message.contains("no token"), "{}", token.message);
    assert_eq!(find(&checks, "SPIRE agents").level, Level::Ok);
    assert!(checks.iter().any(|check| check.section == Section::Setup));
}

#[tokio::test]
async fn the_checks_of_an_added_agent_belong_to_the_agent_section() {
    let env = common::env();
    add(
        &env.services,
        &AddRequest {
            agent: "alice".to_owned(),
            ..AddRequest::default()
        },
        &mut |_| {},
    )
    .await
    .unwrap();
    let checks = collect(&env.services).await;
    let namespace = find(&checks, "agent alice: namespace");
    assert_eq!(
        (namespace.section, namespace.level),
        (Section::Agent, Level::Ok)
    );
    assert!(
        checks
            .iter()
            .filter(|check| check.name.starts_with("agent alice"))
            .all(|check| check.section == Section::Agent)
    );
}
