//! The automatic call grants of `agent deploy --harness` and `agent add --harness` (ADR-0128
//! H13, stage 2) against a fake Kubernetes API server and a fake OpenBao.

mod common;

use ahornblatt_k8s::testing::DeploymentOutcome;
use ahornblatt_test::TestDir;
use common::{Env, env};
use serde_json::{Value, json};

const IMAGE: &str = "registry.example.com/agent:1.0";
const CALLER_ID: &str = "spiffe://agentswork.de/ns/caller/sa/caller";

struct Workspace {
    dir: TestDir,
}

impl Workspace {
    fn new(name: &str, calls: &[&str]) -> Self {
        let dir = TestDir::new(name);
        for harness in ["caller", "billing"] {
            std::fs::write(
                dir.join(format!("{harness}.harness.json")),
                json!({"version": 1, "name": harness, "spec": format!("{harness}.json")})
                    .to_string(),
            )
            .unwrap();
        }
        let workspace = Self { dir };
        workspace.calls(calls);
        workspace.spec("billing", json!({}));
        workspace
    }

    fn spec(&self, name: &str, tools: Value) {
        let spec = json!({
            "spec_version": 1, "name": name, "model": { "provider": "ollama", "id": "m" },
            "strategy": { "kind": "single_run" }, "agent_tools": tools
        });
        std::fs::write(self.dir.join(format!("{name}.json")), spec.to_string()).unwrap();
    }

    fn calls(&self, targets: &[&str]) {
        let tools: serde_json::Map<_, _> = targets
            .iter()
            .map(|t| {
                (
                    format!("to_{t}"),
                    json!({"url": format!("harness:{t}"), "description": "d"}),
                )
            })
            .collect();
        self.spec("caller", tools.into());
    }

    fn file(&self, harness: &str) -> String {
        self.dir
            .join(format!("{harness}.harness.json"))
            .display()
            .to_string()
    }
}

async fn prepared() -> Env {
    let env = env();
    env.prepare().await;
    env.fake.set_deployment_outcome(DeploymentOutcome::Ready(
        "listening on 0.0.0.0:8080\n".into(),
    ));
    env
}

async fn add(env: &Env, workspace: &Workspace, harness: &str) -> common::Run {
    let run = env
        .run(&["agent", "add", "--harness", &workspace.file(harness)], "")
        .await;
    assert_eq!(run.code, 0, "{}", run.all());
    run
}

async fn deploy(env: &Env, workspace: &Workspace, harness: &str) -> common::Run {
    let run = env
        .run(
            &[
                "agent",
                "deploy",
                "--harness",
                &workspace.file(harness),
                "--image",
                IMAGE,
            ],
            "",
        )
        .await;
    assert_eq!(run.code, 0, "{}", run.all());
    run
}

fn callers_of(env: &Env, namespace: &str) -> Option<Value> {
    let map = env.fake.object(&format!(
        "/api/v1/namespaces/{namespace}/configmaps/ahornblatt-callers"
    ))?;
    Some(serde_json::from_str(map["data"]["callers.json"].as_str().unwrap()).unwrap())
}

fn mark_of(env: &Env, namespace: &str) -> Option<Value> {
    let map = env.fake.object(&format!(
        "/api/v1/namespaces/{namespace}/configmaps/ahornblatt-callers"
    ))?;
    let text = map["metadata"]["annotations"]["ahornblatt.io/granted-by"].as_str()?;
    Some(serde_json::from_str(text).unwrap())
}

#[tokio::test]
async fn deploying_a_caller_prints_and_makes_the_grant_and_callers_shows_it() {
    let env = prepared().await;
    let workspace = Workspace::new("kgrants-grant", &["billing"]);
    add(&env, &workspace, "billing").await;
    add(&env, &workspace, "caller").await;

    let run = deploy(&env, &workspace, "caller").await;

    assert!(
        run.out.contains("call grants of agent caller (harness: references):\n  granted: billing allows spiffe://agentswork.de/ns/caller/sa/caller as user caller (ConfigMap billing/ahornblatt-callers: created; NetworkPolicy billing/ahornblatt-mtls-callers: created); note: namespace billing has no owner\n"),
        "{}",
        run.out
    );
    assert_eq!(
        callers_of(&env, "billing"),
        Some(json!({CALLER_ID: "caller"}))
    );
    let listing = env.run(&["agent", "callers", "billing"], "").await;
    assert!(
        listing
            .out
            .contains("granted automatically by harness caller.harness.json"),
        "{}",
        listing.out
    );
    let json = env
        .run(&["agent", "callers", "billing", "--json"], "")
        .await;
    let json: Value = serde_json::from_str(json.out.trim()).unwrap();
    assert_eq!(
        json["callers"][0]["granted_by"],
        "harness caller.harness.json"
    );
}

#[tokio::test]
async fn deploying_again_says_unchanged() {
    let env = prepared().await;
    let workspace = Workspace::new("kgrants-unchanged", &["billing"]);
    add(&env, &workspace, "billing").await;
    add(&env, &workspace, "caller").await;
    deploy(&env, &workspace, "caller").await;

    let run = deploy(&env, &workspace, "caller").await;

    assert!(
        run.out.contains(&format!(
            "  unchanged: billing already allows {CALLER_ID}\n"
        )),
        "{}",
        run.out
    );
}

#[tokio::test]
async fn a_target_of_another_owner_is_named_and_left_alone() {
    let env = prepared().await;
    let workspace = Workspace::new("kgrants-owner", &["billing"]);
    let owner = "github.com/other/agents#billing.harness.json";
    let run = env
        .run(&["agent", "add", "billing", "--owner", owner], "")
        .await;
    assert_eq!(run.code, 0, "{}", run.all());
    add(&env, &workspace, "caller").await;

    let run = deploy(&env, &workspace, "caller").await;

    assert!(
        run.out
            .contains(&format!("  not granted: billing belongs to {owner}\n")),
        "{}",
        run.out
    );
    assert_eq!(callers_of(&env, "billing"), None);
}

#[tokio::test]
async fn a_target_that_is_not_prepared_is_pending_and_admits_the_caller_when_it_is_added() {
    let env = prepared().await;
    let workspace = Workspace::new("kgrants-pending", &["billing"]);
    add(&env, &workspace, "caller").await;

    let run = deploy(&env, &workspace, "caller").await;
    assert!(
        run.out.contains("  pending: billing is not prepared yet\n"),
        "{}",
        run.out
    );
    assert_eq!(callers_of(&env, "billing"), None);

    let run = add(&env, &workspace, "billing").await;
    assert!(
        run.out
            .contains(&format!("call grants of agent billing (harness: references):\n  granted: billing allows {CALLER_ID}")),
        "{}",
        run.out
    );
    assert_eq!(
        callers_of(&env, "billing"),
        Some(json!({CALLER_ID: "caller"}))
    );
}

#[tokio::test]
async fn deploying_a_target_admits_the_callers_that_reference_it() {
    let env = prepared().await;
    let workspace = Workspace::new("kgrants-target-deploy", &["billing"]);
    add(&env, &workspace, "caller").await;
    add(&env, &workspace, "billing").await;
    let denied = env
        .run(&["agent", "deny", "billing", "--from", "caller"], "")
        .await;
    assert_eq!(denied.code, 0, "{}", denied.all());

    let run = deploy(&env, &workspace, "billing").await;

    assert!(
        run.out
            .contains(&format!("  granted: billing allows {CALLER_ID}")),
        "{}",
        run.out
    );
}

#[tokio::test]
async fn removing_the_reference_withdraws_the_grant_on_the_next_deploy() {
    let env = prepared().await;
    let workspace = Workspace::new("kgrants-withdraw", &["billing"]);
    add(&env, &workspace, "billing").await;
    add(&env, &workspace, "caller").await;
    deploy(&env, &workspace, "caller").await;
    workspace.calls(&[]);

    let run = deploy(&env, &workspace, "caller").await;

    assert!(
        run.out.contains(&format!(
            "  withdrawn: billing no longer allows {CALLER_ID}"
        )),
        "{}",
        run.out
    );
    assert_eq!(callers_of(&env, "billing"), Some(json!({})));
    assert_eq!(mark_of(&env, "billing"), None);
}

#[tokio::test]
async fn an_entry_made_with_allow_is_never_withdrawn() {
    let env = prepared().await;
    let workspace = Workspace::new("kgrants-manual", &["billing"]);
    add(&env, &workspace, "billing").await;
    add(&env, &workspace, "caller").await;
    deploy(&env, &workspace, "caller").await;
    assert!(mark_of(&env, "billing").is_some());

    // Confirming the entry by hand takes its mark away.
    let run = env
        .run(&["agent", "allow", "billing", "--from", "caller"], "")
        .await;
    assert_eq!(run.code, 0, "{}", run.all());
    assert_eq!(mark_of(&env, "billing"), None);
    workspace.calls(&[]);
    let run = deploy(&env, &workspace, "caller").await;

    assert!(!run.out.contains("withdrawn"), "{}", run.out);
    assert_eq!(
        callers_of(&env, "billing"),
        Some(json!({CALLER_ID: "caller"}))
    );
}

#[tokio::test]
async fn deny_removes_an_automatic_grant_with_its_mark() {
    let env = prepared().await;
    let workspace = Workspace::new("kgrants-deny", &["billing"]);
    add(&env, &workspace, "billing").await;
    add(&env, &workspace, "caller").await;
    deploy(&env, &workspace, "caller").await;

    let run = env
        .run(&["agent", "deny", "billing", "--from", "caller"], "")
        .await;

    assert_eq!(run.code, 0, "{}", run.all());
    assert_eq!(callers_of(&env, "billing"), Some(json!({})));
    assert_eq!(mark_of(&env, "billing"), None);
}
