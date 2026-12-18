//! `agent deploy --harness` and `agent undeploy` for a worker harness (ADR-0142 stage 3, F09.14),
//! against the fake Kubernetes API server.

mod common;

use ahornblatt_k8s::testing::DeploymentOutcome;
use ahornblatt_test::TestDir;
use common::{Env, env};
use serde_json::{Value, json};

const DEPLOYMENT: &str = "/apis/apps/v1/namespaces/reviewer/deployments/reviewer";
const WORKER_MAP: &str = "/api/v1/namespaces/reviewer/configmaps/ahornblatt-worker";
const IMAGE: &str = "registry.example.com/ahornblatt:1.0";

async fn added() -> Env {
    let env = env();
    env.prepare().await;
    env.run(&["agent", "add", "reviewer"], "").await;
    env.fake.set_deployment_outcome(DeploymentOutcome::Ready(
        "listening on 0.0.0.0:8080\n".into(),
    ));
    env
}

fn write(dir: &TestDir, path: &str, body: Value) -> String {
    let file = dir.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let mut document = json!({"version": 1, "name": "reviewer", "mode": "worker", "image": IMAGE});
    document
        .as_object_mut()
        .unwrap()
        .extend(body.as_object().unwrap().clone());
    std::fs::write(&file, document.to_string()).unwrap();
    file.display().to_string()
}

async fn deploy(env: &Env, harness: &str, extra: &[&str]) -> common::Run {
    let mut args = vec!["agent", "deploy", "--harness", harness];
    args.extend(extra);
    env.run(&args, "").await
}

fn pod(env: &Env) -> Value {
    env.fake.object(DEPLOYMENT).expect("deployment")["spec"]["template"]["spec"].clone()
}

#[tokio::test]
async fn a_worker_harness_deploys_the_cli_image_with_its_envelope_and_no_spec() {
    let env = added().await;
    let dir = TestDir::new("worker-deploy");
    let harness = write(
        &dir,
        "reviewer.harness.json",
        json!({"replicas": 3, "worker": {"models": ["ollama:*"]}}),
    );

    let run = deploy(&env, &harness, &[]).await;

    assert_eq!(run.code, 0, "{}", run.all());
    assert!(
        run.out.contains("ahornblatt worker serve (reviewer)"),
        "{}",
        run.out
    );
    assert!(
        run.out
            .contains("ConfigMap reviewer/ahornblatt-worker: created"),
        "{}",
        run.out
    );
    assert!(run.out.contains("ready, /health answers ok"), "{}", run.out);
    let deployment = env.fake.object(DEPLOYMENT).unwrap();
    assert_eq!(deployment["spec"]["replicas"], 3);
    let container = &pod(&env)["containers"][0];
    assert_eq!(container["image"], IMAGE);
    assert_eq!(container["command"][1], "worker");
    assert_eq!(container["command"][2], "serve");
    assert!(pod(&env).get("runtimeClassName").is_none());
    let map = env.fake.object(WORKER_MAP).unwrap();
    assert!(map["data"]["reviewer.envelope.json"].is_string());
}

#[tokio::test]
async fn a_second_deploy_changes_nothing() {
    let env = added().await;
    let dir = TestDir::new("worker-twice");
    let harness = write(&dir, "reviewer.harness.json", json!({"worker": {}}));
    deploy(&env, &harness, &[]).await;

    let again = deploy(&env, &harness, &[]).await;

    assert_eq!(again.code, 0, "{}", again.all());
    assert!(
        again
            .out
            .contains("ConfigMap reviewer/ahornblatt-worker: unchanged"),
        "{}",
        again.out
    );
    assert!(
        again
            .out
            .contains("Deployment reviewer/reviewer: unchanged"),
        "{}",
        again.out
    );
}

#[tokio::test]
async fn a_sandbox_class_the_cluster_lacks_is_refused_before_anything_is_written() {
    let env = added().await;
    let dir = TestDir::new("worker-class");
    let harness = write(
        &dir,
        "reviewer.harness.json",
        json!({"worker": {"sandbox": {"runtime_class": "gvisor"}}}),
    );

    let refused = deploy(&env, &harness, &[]).await;
    env.fake.insert(
        "/apis/node.k8s.io/v1/runtimeclasses/gvisor",
        json!({"kind": "RuntimeClass", "metadata": {"name": "gvisor"}}),
    );
    let accepted = deploy(&env, &harness, &[]).await;

    assert_eq!(refused.code, 1, "{}", refused.all());
    assert!(refused.err.contains("RuntimeClass"), "{}", refused.err);
    assert!(refused.err.contains("gvisor"), "{}", refused.err);
    assert_eq!(accepted.code, 0, "{}", accepted.all());
    assert_eq!(pod(&env)["runtimeClassName"], "gvisor");
}

#[tokio::test]
async fn a_credential_nothing_maps_is_a_warning_and_the_deploy_goes_on() {
    let env = added().await;
    let dir = TestDir::new("worker-credential");
    let harness = write(
        &dir,
        "reviewer.harness.json",
        json!({"worker": {"credentials": ["GITHUB_TOKEN"]}}),
    );

    let run = deploy(&env, &harness, &[]).await;

    assert_eq!(run.code, 0, "{}", run.all());
    assert!(run.err.contains("GITHUB_TOKEN"), "{}", run.err);
    assert!(run.err.contains("secret set reviewer"), "{}", run.err);
}

#[tokio::test]
async fn a_pool_deploys_one_pod_with_the_envelopes_of_the_harnesses_it_names() {
    let env = added().await;
    let dir = TestDir::new("worker-pool");
    let pool = write(
        &dir,
        "reviewer.harness.json",
        json!({"pool": {"envelopes": ["research", "summarizer"]}}),
    );
    for name in ["research", "summarizer"] {
        let file = dir.join(format!("workers/{name}.harness.json"));
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(
            file,
            json!({"version": 1, "name": name, "mode": "worker",
                "worker": {"models": ["ollama:*"]}})
            .to_string(),
        )
        .unwrap();
    }

    let run = deploy(&env, &pool, &[]).await;

    assert_eq!(run.code, 0, "{}", run.all());
    let command = pod(&env)["containers"][0]["command"].to_string();
    assert!(
        command.contains("/etc/ahornblatt-worker/research/envelope.json"),
        "{command}"
    );
    assert!(
        command.contains("/etc/ahornblatt-worker/summarizer/envelope.json"),
        "{command}"
    );
    let map = env.fake.object(WORKER_MAP).unwrap();
    assert!(map["data"]["summarizer.envelope.json"].is_string());
}

#[tokio::test]
async fn a_pool_that_names_nothing_that_exists_is_refused() {
    let env = added().await;
    let dir = TestDir::new("worker-pool-bad");
    let pool = write(
        &dir,
        "reviewer.harness.json",
        json!({"pool": {"envelopes": ["ghost"]}}),
    );

    let run = deploy(&env, &pool, &[]).await;

    assert_eq!(run.code, 1, "{}", run.all());
    assert!(run.err.contains("/pool/envelopes/0"), "{}", run.err);
    assert!(env.fake.object(DEPLOYMENT).is_none());
}

#[tokio::test]
async fn a_spec_for_a_worker_is_refused() {
    let env = added().await;
    let dir = TestDir::new("worker-spec");
    let harness = write(&dir, "reviewer.harness.json", json!({"worker": {}}));
    std::fs::write(dir.join("a.json"), "{}").unwrap();

    let run = deploy(
        &env,
        &harness,
        &["--spec", &dir.join("a.json").display().to_string()],
    )
    .await;

    assert_eq!(run.code, 1, "{}", run.all());
    assert!(
        run.err.contains("worker harness has no spec"),
        "{}",
        run.err
    );
}

#[tokio::test]
async fn render_prints_the_worker_objects_and_writes_nothing() {
    let env = added().await;
    let dir = TestDir::new("worker-render");
    let harness = write(&dir, "reviewer.harness.json", json!({"worker": {}}));

    let run = deploy(&env, &harness, &["--render"]).await;

    assert_eq!(run.code, 0, "{}", run.all());
    assert!(run.out.contains("name: ahornblatt-worker"), "{}", run.out);
    assert!(run.out.contains("- worker"), "{}", run.out);
    assert!(env.fake.object(DEPLOYMENT).is_none());
    assert!(env.fake.object(WORKER_MAP).is_none());
}

#[tokio::test]
async fn undeploy_removes_the_envelopes_with_the_deployment() {
    let env = added().await;
    let dir = TestDir::new("worker-undeploy");
    let harness = write(&dir, "reviewer.harness.json", json!({"worker": {}}));
    deploy(&env, &harness, &[]).await;

    let run = env.run(&["agent", "undeploy", "reviewer"], "").await;

    assert_eq!(run.code, 0, "{}", run.all());
    assert!(
        run.out.contains("ConfigMap ahornblatt-worker"),
        "{}",
        run.out
    );
    assert!(env.fake.object(DEPLOYMENT).is_none());
    assert!(env.fake.object(WORKER_MAP).is_none());
}

#[tokio::test]
async fn an_egress_policy_follows_the_envelope() {
    let env = added().await;
    let dir = TestDir::new("worker-egress");
    let harness = write(
        &dir,
        "reviewer.harness.json",
        json!({"egress": true, "worker": {"models": ["anthropic:*"],
            "network": {"allowed_hosts": ["api.github.com"]}}}),
    );

    let run = deploy(&env, &harness, &[]).await;

    assert_eq!(run.code, 0, "{}", run.all());
    let policy = env
        .fake
        .object("/apis/networking.k8s.io/v1/namespaces/reviewer/networkpolicies/ahornblatt-egress")
        .unwrap();
    let names = policy["metadata"]["annotations"]["ahornblatt.io/egress-port-restricted"]
        .as_str()
        .unwrap();
    assert!(
        names.contains("api.anthropic.com") && names.contains("api.github.com"),
        "{names}"
    );
}
