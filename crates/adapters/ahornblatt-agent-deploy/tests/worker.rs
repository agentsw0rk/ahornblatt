//! The objects of a worker harness (ADR-0142 stage 3, F09.14). The golden file is the YAML of a
//! worker with a sandbox class; set `UPDATE_GOLDEN=1` to write it.

use ahornblatt_agent_deploy::worker::{WorkerMember, worker_deploy};
use ahornblatt_agent_deploy::yaml::to_yaml;
use ahornblatt_agent_deploy::{DeployInput, DeploySettings, render};
use ahornblatt_spec::WorkerEnvelope;
use serde_json::{Value, json};

fn envelope(value: Value) -> WorkerEnvelope {
    WorkerEnvelope::parse(&value.to_string()).unwrap()
}

fn input(envelope: &WorkerEnvelope) -> DeployInput {
    DeployInput {
        agent: "research".to_owned(),
        namespace: "research".to_owned(),
        settings: DeploySettings {
            image: "registry.example.com/ahornblatt@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_owned(),
            port: 8080,
            mtls_port: 8443,
            replicas: 2,
            cpu: Some("500m".to_owned()),
            memory: Some("512Mi".to_owned()),
            data_size: None,
            host: None,
            tls_issuer: None,
            ingress_class: None,
            otel: None,
            events: false,
            checkpoints: false,
        },
        env: Vec::new(),
        config: "[credentials.variables]\nAHORNBLATT_SERVER_TOKEN = \"openbao:kv/agents/research/server-token#value\"\n".to_owned(),
        tree: None,
        identity: None,
        callers: None,
        users: None,
        pull_secret: None,
        egress_policy: None,
        worker: Some(
            worker_deploy(
                "research",
                &[WorkerMember { name: "research", envelope, lock: None, signers: None, policy: &[] }],
            )
            .unwrap(),
        ),
    }
}

fn gvisor() -> WorkerEnvelope {
    envelope(json!({
        "models": ["anthropic:claude-sonnet-*"],
        "builtin_tools": ["think"],
        "credentials": ["GITHUB_TOKEN"],
        "concurrency": 4,
        "queue": 16,
        "sandbox": { "runtime_class": "gvisor" }
    }))
}

fn of_kind<'a>(objects: &'a [Value], kind: &str) -> &'a Value {
    objects
        .iter()
        .find(|object| object["kind"] == kind)
        .unwrap_or_else(|| panic!("no {kind}"))
}

#[test]
fn a_worker_renders_the_stable_yaml_of_the_golden_file() {
    let yaml = to_yaml(&render(&input(&gvisor())));
    let golden = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/worker.yaml");
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(golden, &yaml).unwrap();
    }
    assert_eq!(yaml, std::fs::read_to_string(golden).unwrap());
}

#[test]
fn the_pod_runs_worker_serve_on_the_envelope_with_a_task_directory_of_its_own() {
    let objects = render(&input(&gvisor()));
    let deployment = of_kind(&objects, "Deployment");
    let pod = &deployment["spec"]["template"]["spec"];
    let container = &pod["containers"][0];

    assert_eq!(deployment["spec"]["replicas"], 2);
    assert_eq!(
        container["command"],
        json!([
            "ahornblatt",
            "worker",
            "serve",
            "--envelope",
            "/etc/ahornblatt-worker/research/envelope.json",
            "--work-dir",
            "/work",
            "--addr",
            "0.0.0.0:8080",
            "--users",
            "/etc/ahornblatt/users/users.json"
        ])
    );
    assert_eq!(pod["runtimeClassName"], "gvisor");
    let volumes = pod["volumes"].as_array().unwrap();
    let work = volumes.iter().find(|v| v["name"] == "work").unwrap();
    assert_eq!(work["emptyDir"]["sizeLimit"], "1Gi");
    let worker = volumes.iter().find(|v| v["name"] == "worker").unwrap();
    assert_eq!(worker["configMap"]["name"], "ahornblatt-worker");
    assert!(volumes.iter().all(|v| v["name"] != "agent"));
    // Secrets are never environment of the Deployment: they come from the credential sources.
    let env = container["env"].as_array().unwrap();
    assert!(env.iter().all(|e| e["name"] != "GITHUB_TOKEN"));
    // The same probes, the rolling update and the termination grace as for every agent.
    assert_eq!(container["readinessProbe"]["httpGet"]["path"], "/health");
    assert_eq!(deployment["spec"]["strategy"]["type"], "RollingUpdate");
    assert_eq!(pod["terminationGracePeriodSeconds"], 120);
    assert!(
        objects
            .iter()
            .any(|o| o["kind"] == "Service" && o["metadata"]["name"] == "research")
    );
    assert!(objects.iter().any(
        |o| o["kind"] == "NetworkPolicy" && o["metadata"]["name"] == "ahornblatt-mtls-callers"
    ));
}

#[test]
fn what_is_not_configured_is_not_rendered() {
    let plain = envelope(json!({ "models": ["ollama:*"] }));

    let objects = render(&input(&plain));

    let pod = &of_kind(&objects, "Deployment")["spec"]["template"]["spec"];
    assert!(pod.get("runtimeClassName").is_none());
    assert!(pod.get("initContainers").is_none());
    assert!(objects.iter().all(|o| o["kind"] != "PersistentVolumeClaim"));
    let mounts = pod["containers"][0]["volumeMounts"].as_array().unwrap();
    let worker_files = mounts.iter().filter(|m| m["name"] == "worker").count();
    assert_eq!(
        worker_files, 1,
        "only the envelope: no lock without packages"
    );
}

#[test]
fn a_changed_envelope_rolls_the_pod_out() {
    let hash = |envelope: &WorkerEnvelope| {
        let objects = render(&input(envelope));
        of_kind(&objects, "Deployment")["spec"]["template"]["metadata"]["annotations"]
            ["ahornblatt.io/config-hash"]
            .clone()
    };
    let narrow = envelope(json!({ "models": ["ollama:*"] }));
    let wide = envelope(json!({ "models": ["ollama:*", "openai:*"] }));

    assert_eq!(hash(&narrow), hash(&narrow));
    assert_ne!(hash(&narrow), hash(&wide));
}

#[test]
fn a_pool_pod_serves_every_named_envelope_with_a_folder_each() {
    let research = envelope(json!({ "models": ["ollama:*"] }));
    let summarizer = envelope(json!({ "models": ["openai:*"] }));
    let mut pool = input(&research);
    pool.worker = Some(
        worker_deploy(
            "research",
            &[
                WorkerMember {
                    name: "research",
                    envelope: &research,
                    lock: None,
                    signers: None,
                    policy: &[],
                },
                WorkerMember {
                    name: "summarizer",
                    envelope: &summarizer,
                    lock: None,
                    signers: None,
                    policy: &[],
                },
            ],
        )
        .unwrap(),
    );

    let objects = render(&pool);

    let command =
        of_kind(&objects, "Deployment")["spec"]["template"]["spec"]["containers"][0]["command"]
            .as_array()
            .unwrap()
            .clone();
    let envelopes: Vec<&str> = command
        .windows(2)
        .filter(|pair| pair[0] == "--envelope")
        .map(|pair| pair[1].as_str().unwrap())
        .collect();
    assert_eq!(
        envelopes,
        [
            "/etc/ahornblatt-worker/research/envelope.json",
            "/etc/ahornblatt-worker/summarizer/envelope.json"
        ]
    );
    let map = objects
        .iter()
        .find(|o| o["metadata"]["name"] == "ahornblatt-worker")
        .unwrap();
    assert!(map["data"]["summarizer.envelope.json"].is_string());
}

mod harness_level {
    use super::*;
    use ahornblatt_agent_deploy::config::OpenBaoSettings;
    use ahornblatt_agent_deploy::egress::{EgressOptions, Resolver};
    use ahornblatt_agent_deploy::harness::{
        ClusterFacts, WorkerEgressSource, check_runtime_class, gather_worker_egress,
        render_harness, render_worker_harness,
    };
    use ahornblatt_k8s::testing::FakeCluster;
    use ahornblatt_spec::Harness;

    fn worker_harness(egress: bool) -> Harness {
        Harness::parse(
            &json!({ "version": 1, "name": "research", "mode": "worker", "egress": egress,
                "worker": { "models": ["anthropic:*"], "credentials": ["GITHUB_TOKEN"],
                    "network": { "allowed_hosts": ["api.github.com"] },
                    "sandbox": { "runtime_class": "gvisor" } } })
            .to_string(),
        )
        .unwrap()
    }

    const IMAGE: &str = "registry.example.com/ahornblatt:1.0";

    #[test]
    fn a_worker_harness_renders_with_a_note_for_a_credential_nothing_maps() {
        let harness = worker_harness(false);
        let envelope = harness.worker.clone().unwrap();
        let identity = harness.cluster_identity(None).unwrap();
        let members = [WorkerMember {
            name: "research",
            envelope: &envelope,
            lock: None,
            signers: None,
            policy: &[],
        }];

        let rendered = render_worker_harness(
            &harness,
            &members,
            &identity,
            IMAGE,
            &ClusterFacts::default(),
            &OpenBaoSettings::default(),
        )
        .unwrap();

        assert!(
            rendered
                .objects
                .iter()
                .any(|o| o["metadata"]["name"] == "ahornblatt-worker")
        );
        let note = rendered
            .notes
            .iter()
            .find(|n| n.contains("GITHUB_TOKEN"))
            .unwrap();
        assert!(note.contains("secret set research"), "{note}");
    }

    #[test]
    fn the_ordinary_render_refuses_a_worker_harness() {
        let harness = worker_harness(false);
        let identity = harness.cluster_identity(None).unwrap();

        let error = render_harness(
            &harness,
            &identity,
            IMAGE,
            &ClusterFacts::default(),
            &OpenBaoSettings::default(),
        )
        .unwrap_err();

        assert!(error.contains("worker harness"), "{error}");
    }

    #[tokio::test]
    async fn a_sandbox_class_the_cluster_does_not_have_is_refused_with_a_clear_message() {
        let envelope = gvisor();
        let deploy = worker_deploy(
            "ns",
            &[WorkerMember {
                name: "r",
                envelope: &envelope,
                lock: None,
                signers: None,
                policy: &[],
            }],
        )
        .unwrap();
        let fake = FakeCluster::new();

        let missing = check_runtime_class(&fake.cluster(), &deploy)
            .await
            .unwrap_err();
        fake.insert(
            "/apis/node.k8s.io/v1/runtimeclasses/gvisor",
            json!({"kind": "RuntimeClass", "metadata": {"name": "gvisor"}}),
        );
        let present = check_runtime_class(&fake.cluster(), &deploy).await;

        assert!(missing.contains("RuntimeClass"), "{missing}");
        assert!(missing.contains("gvisor"), "{missing}");
        assert!(present.is_ok());
    }

    #[tokio::test]
    async fn no_sandbox_class_means_nothing_to_check() {
        let envelope = envelope(json!({}));
        let deploy = worker_deploy(
            "ns",
            &[WorkerMember {
                name: "r",
                envelope: &envelope,
                lock: None,
                signers: None,
                policy: &[],
            }],
        )
        .unwrap();

        let result = check_runtime_class(&FakeCluster::new().cluster(), &deploy).await;

        assert!(result.is_ok());
    }

    async fn plan_of(harness: &Harness) -> Option<ahornblatt_agent_deploy::egress::Plan> {
        let envelope = harness.worker.clone().unwrap();
        let identity = harness.cluster_identity(None).unwrap();
        let members = [WorkerMember {
            name: "research",
            envelope: &envelope,
            lock: None,
            signers: None,
            policy: &[],
        }];
        gather_worker_egress(
            &FakeCluster::new().cluster(),
            &Resolver::Fixed(Default::default()),
            harness,
            WorkerEgressSource {
                members: &members,
                links: None,
                options: EgressOptions::default(),
            },
            &identity,
            &ClusterFacts::default(),
            &OpenBaoSettings::default(),
        )
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn the_egress_policy_of_a_worker_follows_its_envelope() {
        let plan = plan_of(&worker_harness(true)).await.unwrap();

        assert_eq!(plan.policy["kind"], "NetworkPolicy");
        assert_eq!(plan.policy["metadata"]["name"], "ahornblatt-egress");
        let names = plan.policy["metadata"]["annotations"]["ahornblatt.io/egress-port-restricted"]
            .as_str()
            .unwrap();
        assert!(names.contains("api.anthropic.com"), "{names}");
        assert!(names.contains("api.github.com"), "{names}");
        assert!(!names.contains("openai"), "{names}");
    }

    #[tokio::test]
    async fn a_worker_without_egress_has_no_policy() {
        assert!(plan_of(&worker_harness(false)).await.is_none());
    }
}

#[test]
fn package_catalogs_need_the_named_keys_and_carry_them_into_the_pod() {
    let catalogs = envelope(json!({
        "package_catalogs": [
            { "git": "https://github.com/acme/packages", "signers": ["owner-tags"] }
        ]
    }));
    let member = |signers| WorkerMember {
        name: "research",
        envelope: &catalogs,
        lock: None,
        signers,
        policy: &[],
    };

    let without = worker_deploy("research", &[member(None)]).unwrap_err();
    assert!(without.contains("allowed_signers"), "{without}");

    let other = "someone ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIA\n";
    let wrong = worker_deploy("research", &[member(Some(other))]).unwrap_err();
    assert!(
        wrong.contains("/package_catalogs/0/signers") && wrong.contains("'owner-tags'"),
        "{wrong}"
    );
    assert!(
        wrong.contains("someone"),
        "it names the keys it has: {wrong}"
    );

    let keys = "# trusted\nowner-tags ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIA\n";
    let deploy = worker_deploy("research", &[member(Some(keys))]).unwrap();
    assert_eq!(
        deploy.object["data"]["research.allowed_signers"],
        json!(keys)
    );
    assert!(deploy.mounts.iter().any(|mount| {
        mount["mountPath"] == "/etc/ahornblatt-worker/research/allowed_signers"
            && mount["subPath"] == "research.allowed_signers"
    }));
}

#[test]
fn the_tool_policy_files_are_carried_next_to_the_envelope() {
    let research = envelope(json!({ "models": ["anthropic:*"] }));
    let policy = vec![
        ("ahornblatt.toml".to_owned(), "[tool_packages]\n".to_owned()),
        (
            "policy-signers".to_owned(),
            "a ssh-ed25519 AAAA\n".to_owned(),
        ),
    ];

    let deploy = worker_deploy(
        "ns",
        &[WorkerMember {
            name: "research",
            envelope: &research,
            lock: None,
            signers: None,
            policy: &policy,
        }],
    )
    .unwrap();

    assert_eq!(
        deploy.object["data"]["research.ahornblatt.toml"],
        "[tool_packages]\n"
    );
    let mounted: Vec<&str> = deploy
        .mounts
        .iter()
        .filter_map(|mount| mount["mountPath"].as_str())
        .collect();
    assert!(mounted.contains(&"/etc/ahornblatt-worker/research/ahornblatt.toml"));
    assert!(mounted.contains(&"/etc/ahornblatt-worker/research/policy-signers"));
}
