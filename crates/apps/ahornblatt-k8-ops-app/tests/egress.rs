//! `agent deploy --egress`: the NetworkPolicy `ahornblatt-egress`, its lifecycle, `agent status` and
//! `doctor` (ADR-0110 stage 6), against a fake Kubernetes API server.

mod common;

use std::path::{Path, PathBuf};

use ahornblatt_k8s::testing::DeploymentOutcome;
use ahornblatt_test::TestDir;
use common::{Env, Run, env};
use serde_json::{Value, json};

const POLICY: &str =
    "/apis/networking.k8s.io/v1/namespaces/reviewer/networkpolicies/ahornblatt-egress";
const CALLERS_POLICY: &str =
    "/apis/networking.k8s.io/v1/namespaces/reviewer/networkpolicies/ahornblatt-mtls-callers";
const DEPLOYMENT: &str = "/apis/apps/v1/namespaces/reviewer/deployments/reviewer";
const IMAGE: &str = "registry.example.com/ahornblatt:1.0";

/// An agent with an Ollama (address from `--env`), an A2A agent in the cluster, git outside and
/// a sub-agent that uses another model host.
fn write_spec(dir: &TestDir) -> PathBuf {
    std::fs::write(
        dir.join("helper.json"),
        json!({"spec_version": 1, "name": "helper",
            "model": {"provider": "ollama", "id": "m"},
            "strategy": {"kind": "single_run"}})
        .to_string(),
    )
    .unwrap();
    std::fs::write(
        dir.join("reviewer.json"),
        json!({"spec_version": 1, "name": "reviewer",
            "model": {"provider": "ollama", "id": "m"},
            "agent_tools": {
                "peer": {"url": "http://peer.team.svc:8080/a2a", "description": "Peer"},
                "helper": {"spec": "helper.json", "description": "Helps"}},
            "builtin_tools": {"tools": ["git_checkout"],
                "git": {"repo_url": "https://acme.atlassian.net/team/repo.git"}},
            "strategy": {"kind": "react"}})
        .to_string(),
    )
    .unwrap();
    dir.join("reviewer.json")
}

async fn added() -> Env {
    let env = env();
    env.prepare().await;
    env.run(&["agent", "add", "reviewer"], "").await;
    env.fake.set_deployment_outcome(DeploymentOutcome::Ready(
        "listening on 0.0.0.0:8080\n".into(),
    ));
    // The peer's Service: port 8080 leads to port 9090 of its pods.
    env.fake.insert(
        "/api/v1/namespaces/team/services/peer",
        json!({"apiVersion": "v1", "kind": "Service",
            "metadata": {"name": "peer", "namespace": "team"},
            "spec": {"ports": [{"port": 8080, "targetPort": 9090}]}}),
    );
    env
}

async fn deploy(env: &Env, spec: &Path, extra: &[&str]) -> Run {
    let mut args = vec![
        "agent",
        "deploy",
        "reviewer",
        "--image",
        IMAGE,
        "--spec",
        spec.to_str().unwrap(),
        "--env",
        "OLLAMA_HOST=http://10.1.2.3:11434",
    ];
    args.extend(extra);
    env.run(&args, "").await
}

fn rules(policy: &Value) -> Vec<Value> {
    policy["spec"]["egress"].as_array().unwrap().clone()
}

fn ports_of(rule: &Value) -> Vec<u64> {
    rule["ports"]
        .as_array()
        .unwrap()
        .iter()
        .map(|port| port["port"].as_u64().unwrap())
        .collect()
}

fn namespace_rule(policy: &Value, namespace: &str) -> Option<Value> {
    rules(policy).into_iter().find(|rule| {
        rule["to"][0]["namespaceSelector"]["matchLabels"]["kubernetes.io/metadata.name"]
            == namespace
            && rule["to"][0].get("podSelector").is_none()
    })
}

#[tokio::test]
async fn the_policy_allows_dns_the_cluster_destinations_the_ips_and_the_external_ports() {
    let env = added().await;
    let dir = TestDir::new("egress-policy");
    let spec = write_spec(&dir);
    let run = deploy(
        &env,
        &spec,
        &[
            "--egress",
            "--otel",
            "--otel-endpoint",
            "http://lgtm.lgtm.svc:4318",
        ],
    )
    .await;
    assert_eq!(run.code, 0, "{}", run.all());
    assert!(
        run.out
            .contains("NetworkPolicy reviewer/ahornblatt-egress (5 destinations, 1 only port-restricted): created"),
        "{}",
        run.out
    );
    let policy = env.fake.object(POLICY).expect("the policy");
    assert_eq!(policy["spec"]["policyTypes"], json!(["Egress"]));
    assert_eq!(
        policy["spec"]["podSelector"]["matchLabels"],
        json!({"ahornblatt.io/agent": "reviewer"})
    );
    let all = rules(&policy);
    // DNS: UDP and TCP 53 to kube-dns.
    assert_eq!(
        all[0]["to"][0],
        json!({"namespaceSelector": {"matchLabels": {"kubernetes.io/metadata.name": "kube-system"}},
            "podSelector": {"matchLabels": {"k8s-app": "kube-dns"}}})
    );
    assert_eq!(
        all[0]["ports"],
        json!([{"protocol": "UDP", "port": 53}, {"protocol": "TCP", "port": 53}])
    );
    // The peer: by namespace, on the pod port of its Service.
    assert_eq!(ports_of(&namespace_rule(&policy, "team").unwrap()), [9090]);
    // OpenBao and the collector.
    assert_eq!(
        ports_of(&namespace_rule(&policy, "openbao").unwrap()),
        [8200]
    );
    assert_eq!(ports_of(&namespace_rule(&policy, "lgtm").unwrap()), [4318]);
    // Ollama by IP.
    let ollama = all
        .iter()
        .find(|rule| rule["to"][0]["ipBlock"]["cidr"] == "10.1.2.3/32")
        .unwrap();
    assert_eq!(ports_of(ollama), [11434]);
    // git outside: everything outside the cluster's ranges, on 443.
    let external = all
        .iter()
        .find(|rule| rule["to"][0]["ipBlock"]["cidr"] == "0.0.0.0/0")
        .unwrap();
    assert_eq!(
        external["to"][0]["ipBlock"]["except"],
        json!(["10.42.0.0/16", "10.43.0.0/16"])
    );
    assert_eq!(ports_of(external), [443]);
    assert_eq!(all.len(), 6);
    // The warning names the host that is only port-restricted.
    assert!(run.err.contains("acme.atlassian.net:443"), "{}", run.err);
    assert!(run.err.contains("--egress-strict"), "{}", run.err);
    assert!(
        run.out.contains("port 8080 is port 9090 of its pods"),
        "{}",
        run.out
    );
    // The callers' policy stays what it was.
    assert_eq!(
        env.fake.object(CALLERS_POLICY).unwrap()["spec"]["policyTypes"],
        json!(["Ingress"])
    );
}

#[tokio::test]
async fn strict_mode_leaves_the_external_names_out_and_says_they_are_blocked() {
    let env = added().await;
    let dir = TestDir::new("egress-strict");
    let spec = write_spec(&dir);
    let run = deploy(&env, &spec, &["--egress", "--egress-strict"]).await;
    assert_eq!(run.code, 0, "{}", run.all());
    let policy = env.fake.object(POLICY).unwrap();
    assert!(
        rules(&policy)
            .iter()
            .all(|rule| rule["to"][0]["ipBlock"]["cidr"] != "0.0.0.0/0")
    );
    assert!(
        run.out.contains("blocked: acme.atlassian.net:443"),
        "{}",
        run.out
    );
    assert!(
        run.out.contains("(3 destinations, 0 only port-restricted)"),
        "{}",
        run.out
    );
    assert!(
        !run.err.contains("only be restricted by port"),
        "{}",
        run.err
    );
}

#[tokio::test]
async fn a_service_that_is_not_there_is_allowed_by_its_port_with_a_warning() {
    let env = added().await;
    env.fake.remove("/api/v1/namespaces/team/services/peer");
    let dir = TestDir::new("egress-no-service");
    let spec = write_spec(&dir);
    let run = deploy(&env, &spec, &["--egress", "--egress-strict"]).await;
    assert_eq!(run.code, 0, "{}", run.all());
    assert!(
        run.err.contains("Service team/peer not found"),
        "{}",
        run.err
    );
    let policy = env.fake.object(POLICY).unwrap();
    assert_eq!(ports_of(&namespace_rule(&policy, "team").unwrap()), [8080]);
}

#[tokio::test]
async fn the_cluster_ranges_and_the_dns_pods_are_configurable() {
    let env = added().await;
    let dir = TestDir::new("egress-unknown");
    let spec = write_spec(&dir);
    // Without --env the Ollama is `localhost`: inside the pod, so no rule.
    let run = env
        .run(
            &[
                "agent",
                "deploy",
                "reviewer",
                "--image",
                IMAGE,
                "--spec",
                spec.to_str().unwrap(),
                "--egress",
                "--cluster-cidr",
                "10.0.0.0/8",
                "--egress-dns-namespace",
                "dns",
                "--egress-dns-selector",
                "app=coredns",
            ],
            "",
        )
        .await;
    assert_eq!(run.code, 0, "{}", run.all());
    let policy = env.fake.object(POLICY).unwrap();
    let all = rules(&policy);
    assert_eq!(
        all[0]["to"][0]["namespaceSelector"]["matchLabels"]["kubernetes.io/metadata.name"],
        "dns"
    );
    assert_eq!(
        all[0]["to"][0]["podSelector"]["matchLabels"],
        json!({"app": "coredns"})
    );
    let external = all
        .iter()
        .find(|rule| rule["to"][0]["ipBlock"]["cidr"] == "0.0.0.0/0")
        .unwrap();
    assert_eq!(
        external["to"][0]["ipBlock"]["except"],
        json!(["10.0.0.0/8"])
    );
}

#[tokio::test]
async fn egress_needs_a_spec() {
    let env = added().await;
    let run = env
        .run(
            &["agent", "deploy", "reviewer", "--image", IMAGE, "--egress"],
            "",
        )
        .await;
    assert_eq!(run.code, 1);
    assert!(run.err.contains("--egress needs --spec"), "{}", run.err);
    assert!(env.fake.object(DEPLOYMENT).is_none());
}

#[tokio::test]
async fn a_redeploy_updates_the_policy_and_one_without_egress_deletes_it_without_a_restart() {
    let env = added().await;
    let dir = TestDir::new("egress-lifecycle");
    let spec = write_spec(&dir);
    deploy(&env, &spec, &["--egress"]).await;
    let hash =
        env.fake.object(DEPLOYMENT).unwrap()["metadata"]["annotations"]["ahornblatt.io/applied-hash"]
            .clone();

    let again = deploy(&env, &spec, &["--egress"]).await;
    assert!(
        again.out.contains("ahornblatt-egress") && again.out.contains(": unchanged"),
        "{}",
        again.out
    );

    let strict = deploy(&env, &spec, &["--egress", "--egress-strict"]).await;
    assert!(
        strict.out.contains("ahornblatt-egress") && strict.out.contains(": updated"),
        "{}",
        strict.out
    );

    let off = deploy(&env, &spec, &[]).await;
    assert!(
        off.out
            .contains("NetworkPolicy reviewer/ahornblatt-egress: deleted (no --egress)"),
        "{}",
        off.out
    );
    assert!(env.fake.object(POLICY).is_none());
    // The policy is not in the pod template: no restart, the Deployment is the same.
    assert_eq!(
        env.fake.object(DEPLOYMENT).unwrap()["metadata"]["annotations"]["ahornblatt.io/applied-hash"],
        hash
    );
    assert!(
        off.out.contains("Deployment reviewer/reviewer: unchanged"),
        "{}",
        off.out
    );
}

#[tokio::test]
async fn undeploy_removes_the_egress_policy_but_keeps_the_callers_policy() {
    let env = added().await;
    let dir = TestDir::new("egress-undeploy");
    let spec = write_spec(&dir);
    deploy(&env, &spec, &["--egress"]).await;
    let run = env.run(&["agent", "undeploy", "reviewer"], "").await;
    assert_eq!(run.code, 0, "{}", run.all());
    assert!(
        run.out.contains("NetworkPolicy ahornblatt-egress"),
        "{}",
        run.out
    );
    assert!(env.fake.object(POLICY).is_none());
    assert!(env.fake.object(CALLERS_POLICY).is_some());
}

#[tokio::test]
async fn status_and_doctor_show_the_policy_and_the_port_restricted_hosts() {
    let env = added().await;
    let dir = TestDir::new("egress-status");
    let spec = write_spec(&dir);
    deploy(&env, &spec, &[]).await;
    let off = env.run(&["agent", "status", "reviewer"], "").await;
    assert!(off.out.contains("egress: off"), "{}", off.out);

    deploy(&env, &spec, &["--egress"]).await;
    let status = env.run(&["agent", "status", "reviewer"], "").await;
    assert!(
        status
            .out
            .contains("egress: 4 destinations, 1 only port-restricted"),
        "{}",
        status.out
    );
    let json = env
        .run(&["agent", "status", "reviewer", "--json"], "")
        .await;
    let value: Value = serde_json::from_str(&json.out).unwrap();
    assert_eq!(value["egress"]["destinations"], 4);
    assert_eq!(
        value["egress"]["port_restricted"],
        json!(["acme.atlassian.net:443"])
    );

    let doctor = env.run(&["doctor", "--json"], "").await;
    let checks: Vec<Value> = serde_json::from_str(&doctor.out).unwrap();
    let line = checks
        .iter()
        .find(|check| check["check"] == "agent reviewer: egress policy")
        .unwrap();
    assert_eq!(line["status"], "warn");
    assert!(
        line["reason"]
            .as_str()
            .unwrap()
            .contains("acme.atlassian.net:443"),
        "{line}"
    );

    deploy(&env, &spec, &["--egress", "--egress-strict"]).await;
    let doctor = env.run(&["doctor", "--json"], "").await;
    let checks: Vec<Value> = serde_json::from_str(&doctor.out).unwrap();
    let line = checks
        .iter()
        .find(|check| check["check"] == "agent reviewer: egress policy")
        .unwrap();
    assert_eq!(line["status"], "ok");
}

fn write_harness(dir: &TestDir, fields: Value) -> String {
    let mut harness = json!({"version": 1, "name": "reviewer", "spec": "reviewer.json"});
    harness
        .as_object_mut()
        .unwrap()
        .extend(fields.as_object().unwrap().clone());
    let file = dir.join("reviewer.harness.json");
    std::fs::write(&file, harness.to_string()).unwrap();
    file.display().to_string()
}

#[tokio::test]
async fn a_harness_with_egress_deploys_the_policy_without_the_flag() {
    let env = added().await;
    let dir = TestDir::new("egress-harness-field");
    let spec = write_spec(&dir);
    let harness = write_harness(&dir, json!({"image": IMAGE, "egress": true}));

    let run = env
        .run(
            &[
                "agent",
                "deploy",
                "--harness",
                &harness,
                "--spec",
                spec.to_str().unwrap(),
                "--env",
                "OLLAMA_HOST=http://10.1.2.3:11434",
            ],
            "",
        )
        .await;

    assert_eq!(run.code, 0, "{}", run.all());
    assert!(env.fake.object(POLICY).is_some(), "{}", run.all());
}

#[tokio::test]
async fn the_egress_flag_next_to_a_harness_that_sets_egress_is_refused() {
    let env = added().await;
    let dir = TestDir::new("egress-harness-two-sources");
    let spec = write_spec(&dir);
    let harness = write_harness(&dir, json!({"image": IMAGE, "egress": true}));

    let run = env
        .run(
            &[
                "agent",
                "deploy",
                "--harness",
                &harness,
                "--spec",
                spec.to_str().unwrap(),
                "--egress",
            ],
            "",
        )
        .await;

    assert_ne!(run.code, 0);
    assert!(
        run.err.contains(
            "--egress: the harness file sets `egress` already; change it there or leave the flag out"
        ),
        "{}",
        run.all()
    );
    assert!(env.fake.object(POLICY).is_none());
}

#[tokio::test]
async fn a_harness_sets_strict_and_the_workspace_sets_the_ranges_and_dns_flags_override() {
    let env = added().await;
    let dir = TestDir::new("egress-harness-defaults");
    let spec = write_spec(&dir);
    std::fs::write(
        dir.join("ahornblatt.toml"),
        "[harness]\negress_cluster_cidr = [\"10.0.0.0/8\"]\negress_dns_namespace = \"dns\"\negress_dns_selector = \"app=coredns\"\n",
    )
    .unwrap();
    let harness = write_harness(
        &dir,
        json!({"image": IMAGE, "egress": true, "egress_strict": true}),
    );
    let deploy = |extra: &'static [&'static str]| {
        let mut args = vec![
            "agent",
            "deploy",
            "--harness",
            &harness,
            "--spec",
            spec.to_str().unwrap(),
            "--env",
            "OLLAMA_HOST=http://10.1.2.3:11434",
        ];
        args.extend(extra);
        let env = &env;
        let args: Vec<String> = args.into_iter().map(str::to_owned).collect();
        async move {
            let refs: Vec<&str> = args.iter().map(String::as_str).collect();
            env.run(&refs, "").await
        }
    };

    let run = deploy(&[]).await;
    assert_eq!(run.code, 0, "{}", run.all());
    let policy = env.fake.object(POLICY).unwrap();
    assert_eq!(
        policy["metadata"]["annotations"]["ahornblatt.io/egress-strict"],
        "true"
    );
    let all = rules(&policy);
    assert_eq!(
        all[0]["to"][0]["namespaceSelector"]["matchLabels"]["kubernetes.io/metadata.name"],
        "dns"
    );
    assert_eq!(
        all[0]["to"][0]["podSelector"]["matchLabels"],
        json!({"app": "coredns"})
    );

    let run = deploy(&[
        "--egress-dns-namespace",
        "other",
        "--egress-dns-selector",
        "a=b",
    ])
    .await;
    assert_eq!(run.code, 0, "{}", run.all());
    let all = rules(&env.fake.object(POLICY).unwrap());
    assert_eq!(
        all[0]["to"][0]["namespaceSelector"]["matchLabels"]["kubernetes.io/metadata.name"],
        "other"
    );
    assert_eq!(
        all[0]["to"][0]["podSelector"]["matchLabels"],
        json!({"a": "b"})
    );
}
