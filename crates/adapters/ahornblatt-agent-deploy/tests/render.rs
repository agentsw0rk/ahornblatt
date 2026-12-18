//! `render` of a full harness: image by digest, replicas, resources, ingress with a TLS issuer.
//! The golden file is what `agent deploy --render` prints for it; set `UPDATE_GOLDEN=1` to write it.

use ahornblatt_agent_deploy::callers::Callers;
use ahornblatt_agent_deploy::yaml::to_yaml;
use ahornblatt_agent_deploy::{DeployInput, DeploySettings, render};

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
            checkpoints: false,
        },
        env: vec![("LOG_LEVEL".to_owned(), "info".to_owned())],
        config: "[credentials.variables]\nAHORNBLATT_SERVER_TOKEN = \"openbao:kv/agents/reviewer/server-token#value\"\n".to_owned(),
        tree: None,
        identity: None,
        callers: None,
        users: None,
        pull_secret: None,
        egress_policy: None,
        worker: None,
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
            .any(|o| o["metadata"]["name"] == "ahornblatt-callers")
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
            .any(|o| o["metadata"]["name"] == "ahornblatt-callers")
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

#[test]
fn a_stopping_pod_gets_time_to_finish_its_requests_and_a_new_one_gets_traffic_only_when_ready() {
    let objects = render(&input());
    let deployment = objects.iter().find(|o| o["kind"] == "Deployment").unwrap();
    let pod = &deployment["spec"]["template"]["spec"];
    // The service waits a few seconds after SIGTERM and then drains (ADR-0133); runs take minutes.
    assert_eq!(pod["terminationGracePeriodSeconds"], 120);
    let container = container_of(&objects);
    assert_eq!(container["readinessProbe"]["httpGet"]["path"], "/health");
}

fn strategy_of_input(mutate: impl FnOnce(&mut DeployInput)) -> serde_json::Value {
    let mut input = input();
    mutate(&mut input);
    let objects = render(&input);
    let deployment = objects.iter().find(|o| o["kind"] == "Deployment").unwrap();
    deployment["spec"]["strategy"].clone()
}

#[test]
fn without_a_volume_a_new_pod_is_ready_before_the_old_one_leaves() {
    // One replica, an emptyDir: nothing stops two pods from running side by side (ADR-0133).
    let expected = serde_json::json!({"type": "RollingUpdate",
        "rollingUpdate": {"maxSurge": 1, "maxUnavailable": 0}});
    assert_eq!(
        strategy_of_input(|input| input.settings.replicas = 1),
        expected
    );
    assert_eq!(
        strategy_of_input(|input| input.settings.replicas = 3),
        expected
    );
}

#[test]
fn with_a_data_volume_the_old_pod_goes_first() {
    // The claim is ReadWriteOnce: a second pod could hang in ContainerCreating on another node.
    let strategy = strategy_of_input(|input| {
        input.settings.replicas = 1;
        input.settings.data_size = Some("1Gi".to_owned());
    });
    assert_eq!(strategy, serde_json::json!({"type": "Recreate"}));
}

#[test]
fn only_a_deployment_that_stops_the_old_pod_first_has_a_note_about_it() {
    use ahornblatt_agent_deploy::objects::strategy_note;
    let mut with_volume = input();
    with_volume.settings.replicas = 1;
    with_volume.settings.data_size = Some("1Gi".to_owned());
    assert_eq!(
        strategy_note(&render(&with_volume)),
        Some(
            "recreate: the data volume is ReadWriteOnce, so the old pod stops before the new one starts (a short gap)"
        )
    );
    assert_eq!(strategy_note(&render(&input())), None);
}

fn deployment_of(objects: &[serde_json::Value]) -> serde_json::Value {
    objects
        .iter()
        .find(|o| o["kind"] == "Deployment")
        .cloned()
        .unwrap()
}

#[test]
fn the_users_file_is_mounted_like_the_callers_and_named_by_the_environment() {
    let objects = render(&input());
    let pod = &deployment_of(&objects)["spec"]["template"]["spec"];
    let container = &pod["containers"][0];
    assert!(
        container["env"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["name"] == "AHORNBLATT_USERS_FILE"
                && e["value"] == "/etc/ahornblatt/users/users.json")
    );
    assert!(
        container["volumeMounts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["name"] == "users"
                && m["mountPath"] == "/etc/ahornblatt/users"
                && m.get("subPath").is_none())
    );
    assert!(
        pod["volumes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["name"] == "users" && v["configMap"]["name"] == "ahornblatt-users")
    );
}

#[test]
fn an_empty_users_map_is_made_only_when_missing_and_is_not_part_of_the_pod_hash() {
    let missing = render(&input());
    let map = missing
        .iter()
        .find(|o| o["metadata"]["name"] == "ahornblatt-users")
        .unwrap();
    assert_eq!(map["data"]["users.json"].as_str().unwrap().trim(), "{}");

    let mut existing = input();
    let mut users = ahornblatt_agent_deploy::users::Users::new();
    users.insert("anna".to_owned(), "sha256:00".to_owned());
    existing.users = Some(users);
    let objects = render(&existing);
    assert!(
        objects
            .iter()
            .all(|o| o["metadata"]["name"] != "ahornblatt-users")
    );
    assert_eq!(deployment_of(&objects), deployment_of(&missing));
}

#[test]
fn a_service_started_from_a_tree_gets_the_users_file_as_a_flag() {
    let mut with_tree = input();
    with_tree.tree = Some(ahornblatt_agent_deploy::agent_files::TreeMap {
        object: serde_json::json!({"apiVersion": "v1", "kind": "ConfigMap",
            "metadata": {"name": "ahornblatt-agent", "namespace": "reviewer"}}),
        root_path: "/agent/root.json".to_owned(),
        mounts: vec![],
        size: 0,
        files: 1,
        writable: vec![],
    });
    let command =
        deployment_of(&render(&with_tree))["spec"]["template"]["spec"]["containers"][0]["command"]
            .clone();
    let words: Vec<&str> = command
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|w| w.as_str())
        .collect();
    let at = words.iter().position(|w| *w == "--users").expect("--users");
    assert_eq!(words[at + 1], "/etc/ahornblatt/users/users.json");
}

fn env_value(container: &serde_json::Value, name: &str) -> Option<String> {
    container["env"]
        .as_array()?
        .iter()
        .find(|var| var["name"] == name)
        .and_then(|var| var["value"].as_str().map(str::to_owned))
}

#[test]
fn an_agent_with_approval_tools_gets_a_checkpoint_directory_in_the_data_volume() {
    let mut with = input();
    with.settings.checkpoints = true;
    let container = container_of(&render(&with));
    assert_eq!(
        env_value(&container, "AHORNBLATT_RUNS_DIR").as_deref(),
        Some("/data/runs")
    );
    assert!(
        container["volumeMounts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|mount| mount["name"] == "data" && mount["mountPath"] == "/data"),
        "/data/runs lies in the data volume"
    );
}

#[test]
fn an_agent_without_approval_tools_renders_byte_for_byte_as_before() {
    let plain = to_yaml(&render(&input()));
    assert!(!plain.contains("RUNS_DIR") && !plain.contains("runs-dir"));
    let mut with = input();
    with.settings.checkpoints = true;
    assert_ne!(plain, to_yaml(&render(&with)));
}

#[test]
fn a_service_started_from_a_tree_gets_the_runs_directory_as_a_flag() {
    let mut with_tree = input();
    with_tree.settings.checkpoints = true;
    with_tree.tree = Some(ahornblatt_agent_deploy::agent_files::TreeMap {
        object: serde_json::json!({"apiVersion": "v1", "kind": "ConfigMap",
            "metadata": {"name": "ahornblatt-agent", "namespace": "reviewer"}}),
        root_path: "/agent/root.json".to_owned(),
        mounts: vec![],
        size: 0,
        files: 1,
        writable: vec![],
    });
    let container = container_of(&render(&with_tree));
    let words: Vec<&str> = container["command"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|w| w.as_str())
        .collect();
    let at = words
        .iter()
        .position(|w| *w == "--runs-dir")
        .expect("--runs-dir");
    assert_eq!(words[at + 1], "/data/runs");
    assert_eq!(env_value(&container, "AHORNBLATT_RUNS_DIR"), None);
}

#[test]
fn a_spec_file_with_approval_tools_needs_checkpoints() {
    use ahornblatt_agent_deploy::harness::needs_checkpoints;
    let dir = std::env::temp_dir().join(format!("needs-checkpoints-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let write = |name: &str, text: &str| {
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        path
    };
    let plain = write(
        "plain.json",
        r#"{"spec_version":1,"name":"a","model":{"provider":"ollama","id":"m"},"strategy":{"kind":"single_run"}}"#,
    );
    let gated = write(
        "gated.json",
        r#"{"spec_version":1,"name":"a","model":{"provider":"ollama","id":"m"},"strategy":{"kind":"single_run"},"approval":{"tools":["*"]}}"#,
    );
    assert!(!needs_checkpoints(&plain));
    assert!(needs_checkpoints(&gated));
    assert!(!needs_checkpoints(&dir.join("missing.json")));
    std::fs::remove_dir_all(&dir).ok();
}
