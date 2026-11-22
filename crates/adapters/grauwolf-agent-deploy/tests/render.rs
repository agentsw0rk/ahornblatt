//! `render` of a full harness: image by digest, replicas, resources, ingress with a TLS issuer.
//! The golden file is what `agent deploy --render` prints for it; set `UPDATE_GOLDEN=1` to write it.

use grauwolf_agent_deploy::callers::Callers;
use grauwolf_agent_deploy::yaml::to_yaml;
use grauwolf_agent_deploy::{DeployInput, DeploySettings, render};

fn input() -> DeployInput {
    DeployInput {
        agent: "reviewer".to_owned(),
        namespace: "reviewer".to_owned(),
        settings: DeploySettings {
            image: "registry.example.com/team/reviewer@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_owned(),
            port: 8080,
            mtls_port: 8443,
            replicas: 3,
            cpu: Some("500m".to_owned()),
            memory: Some("512Mi".to_owned()),
            data_size: None,
            host: Some("agent.example.com".to_owned()),
            tls_issuer: Some("letsencrypt".to_owned()),
            ingress_class: Some("traefik".to_owned()),
            otel: None,
            events: false,
        },
        env: vec![("LOG_LEVEL".to_owned(), "info".to_owned())],
        config: "[credentials.variables]\nGRAUWOLF_SERVER_TOKEN = \"openbao:kv/agents/reviewer/server-token#value\"\n".to_owned(),
        tree: None,
        identity: None,
        callers: None,
        pull_secret: None,
        egress_policy: None,
    }
}

#[test]
fn a_full_harness_renders_the_stable_yaml_of_the_golden_file() {
    let yaml = to_yaml(&render(&input()));
    let golden = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/golden/full-harness.yaml"
    );
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(golden, &yaml).unwrap();
    }
    assert_eq!(yaml, std::fs::read_to_string(golden).unwrap());
    // The same input renders the same bytes.
    assert_eq!(yaml, to_yaml(&render(&input())));
}

#[test]
fn existing_callers_are_left_out_and_the_policy_follows_them() {
    let mut with_callers = input();
    with_callers.callers = Some(Callers::from([(
        "spiffe://example.org/ns/peer/sa/peer".to_owned(),
        "peer".to_owned(),
    )]));
    let objects = render(&with_callers);
    assert!(
        !objects
            .iter()
            .any(|o| o["metadata"]["name"] == "grauwolf-callers")
    );
    let policy = objects
        .iter()
        .find(|o| o["kind"] == "NetworkPolicy")
        .unwrap();
    assert_eq!(policy["spec"]["ingress"][1]["ports"][0]["port"], 8443);

    let fresh = render(&input());
    assert!(
        fresh
            .iter()
            .any(|o| o["metadata"]["name"] == "grauwolf-callers")
    );
}

#[test]
fn no_secret_is_ever_rendered_and_the_token_is_only_referenced() {
    let objects = render(&input());
    assert!(objects.iter().all(|object| object["kind"] != "Secret"));
    let yaml = to_yaml(&objects);
    assert!(yaml.contains("openbao:kv/agents/reviewer/server-token#value"));
}

fn container_of(objects: &[serde_json::Value]) -> serde_json::Value {
    let deployment = objects.iter().find(|o| o["kind"] == "Deployment").unwrap();
    deployment["spec"]["template"]["spec"]["containers"][0].clone()
}

fn resources_of(cpu: Option<&str>, memory: Option<&str>) -> serde_json::Value {
    let mut input = input();
    input.settings.cpu = cpu.map(str::to_owned);
    input.settings.memory = memory.map(str::to_owned);
    container_of(&render(&input))["resources"].clone()
}

#[test]
fn without_cpu_and_memory_the_defaults_of_an_idle_agent_are_rendered() {
    assert_eq!(
        resources_of(None, None),
        serde_json::json!({
            "requests": {"cpu": "50m", "memory": "64Mi"},
            "limits": {"memory": "256Mi"}
        })
    );
}

#[test]
fn given_values_become_requests_and_limits_exactly() {
    assert_eq!(
        resources_of(Some("500m"), Some("512Mi")),
        serde_json::json!({
            "requests": {"cpu": "500m", "memory": "512Mi"},
            "limits": {"cpu": "500m", "memory": "512Mi"}
        })
    );
}

#[test]
fn a_given_cpu_leaves_the_memory_defaults() {
    assert_eq!(
        resources_of(Some("1"), None),
        serde_json::json!({
            "requests": {"cpu": "1", "memory": "64Mi"},
            "limits": {"cpu": "1", "memory": "256Mi"}
        })
    );
}

#[test]
fn a_given_memory_leaves_the_cpu_request_and_has_no_cpu_limit() {
    assert_eq!(
        resources_of(None, Some("1Gi")),
        serde_json::json!({
            "requests": {"cpu": "50m", "memory": "1Gi"},
            "limits": {"memory": "1Gi"}
        })
    );
}
