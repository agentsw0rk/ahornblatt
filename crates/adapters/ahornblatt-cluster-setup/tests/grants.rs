#![cfg(feature = "testing")]

mod common;

use std::path::PathBuf;

use ahornblatt_cluster_setup::add::{AddRequest, add};
use ahornblatt_cluster_setup::callers::{
    CALLERS_MAP, GRANTED_BY, NETWORK_POLICY, admitted_namespaces, policy_in_cluster, read_callers,
    read_marks, write_callers,
};
use ahornblatt_cluster_setup::grants::{Grant, GrantOutcome, admit_callers, grant_callees};
use ahornblatt_cluster_setup::testing::DOMAIN;
use ahornblatt_test::TestDir;

/// A workspace with the harnesses `caller` (calls `billing` and, if given, more) and `billing`.
struct Workspace {
    dir: TestDir,
}

impl Workspace {
    fn new(name: &str, calls: &[&str]) -> Self {
        let dir = TestDir::new(name);
        for harness in ["caller", "billing", "tax"] {
            std::fs::write(
                dir.join(format!("{harness}.harness.json")),
                format!(r#"{{ "version": 1, "name": "{harness}", "spec": "{harness}.json" }}"#),
            )
            .unwrap();
        }
        let workspace = Self { dir };
        workspace.calls(calls);
        for plain in ["billing", "tax"] {
            workspace.spec(plain, serde_json::json!({}));
        }
        workspace
    }

    fn spec(&self, name: &str, tools: serde_json::Value) {
        let spec = serde_json::json!({
            "spec_version": 1, "name": name, "model": { "provider": "ollama", "id": "m" },
            "strategy": { "kind": "single_run" }, "agent_tools": tools
        });
        std::fs::write(self.dir.join(format!("{name}.json")), spec.to_string()).unwrap();
    }

    /// The caller's spec calls these harnesses.
    fn calls(&self, targets: &[&str]) {
        let tools: serde_json::Map<_, _> = targets
            .iter()
            .map(|target| {
                (
                    format!("to_{target}"),
                    serde_json::json!({ "url": format!("harness:{target}"), "description": "d" }),
                )
            })
            .collect();
        self.spec("caller", tools.into());
    }

    fn file(&self, harness: &str) -> PathBuf {
        self.dir.join(format!("{harness}.harness.json"))
    }
}

async fn prepare(env: &common::Env, agent: &str, owner: Option<&str>) {
    add(
        &env.services,
        &AddRequest {
            agent: agent.to_owned(),
            owner: owner.map(str::to_owned),
            ..AddRequest::default()
        },
        &mut |_| {},
    )
    .await
    .unwrap();
}

async fn deploy_caller(env: &common::Env, workspace: &Workspace) -> Vec<Grant> {
    grant_callees(
        &env.services.cluster,
        &env.services.settings,
        &workspace.file("caller"),
        &mut |_| {},
    )
    .await
    .unwrap()
}

fn caller_id(namespace: &str) -> String {
    format!("spiffe://{DOMAIN}/ns/{namespace}/sa/{namespace}")
}

#[tokio::test]
async fn deploying_a_caller_admits_it_at_the_harness_it_references() {
    let env = common::env();
    let workspace = Workspace::new("grants-grant", &["billing"]);
    prepare(&env, "caller", None).await;
    prepare(&env, "billing", None).await;

    let grants = deploy_caller(&env, &workspace).await;

    assert_eq!(grants.len(), 1);
    assert_eq!(grants[0].target, "billing");
    assert_eq!(grants[0].outcome, GrantOutcome::Granted);
    assert!(
        grants[0]
            .line
            .starts_with("granted: billing allows spiffe://"),
        "{}",
        grants[0].line
    );
    let cluster = &env.services.cluster;
    let callers = read_callers(cluster, "billing").await.unwrap().unwrap();
    assert_eq!(callers[&caller_id("caller")], "caller");
    let policy = policy_in_cluster(cluster, "billing")
        .await
        .unwrap()
        .unwrap();
    assert!(admitted_namespaces(&policy).contains("caller"));
    let marks = read_marks(cluster, "billing").await.unwrap();
    assert_eq!(marks[&caller_id("caller")], "harness caller.harness.json");
}

#[tokio::test]
async fn deploying_again_leaves_the_grant_unchanged() {
    let env = common::env();
    let workspace = Workspace::new("grants-unchanged", &["billing"]);
    prepare(&env, "caller", None).await;
    prepare(&env, "billing", None).await;
    deploy_caller(&env, &workspace).await;

    let grants = deploy_caller(&env, &workspace).await;

    assert_eq!(grants[0].outcome, GrantOutcome::Unchanged);
    assert!(
        grants[0]
            .line
            .starts_with("unchanged: billing already allows")
    );
}

#[tokio::test]
async fn a_target_of_another_owner_is_refused_and_left_as_it_is() {
    let env = common::env();
    let workspace = Workspace::new("grants-owner", &["billing"]);
    prepare(&env, "caller", Some("github.com/a/one#caller.harness.json")).await;
    prepare(
        &env,
        "billing",
        Some("github.com/b/two#billing.harness.json"),
    )
    .await;

    let grants = deploy_caller(&env, &workspace).await;

    assert_eq!(grants[0].outcome, GrantOutcome::RefusedOwner);
    assert_eq!(
        grants[0].line,
        "not granted: billing belongs to github.com/b/two#billing.harness.json"
    );
    let cluster = &env.services.cluster;
    assert!(read_callers(cluster, "billing").await.unwrap().is_none());
    assert!(
        policy_in_cluster(cluster, "billing")
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn harnesses_of_one_project_may_grant_each_other_and_an_unmarked_target_is_granted() {
    let env = common::env();
    let workspace = Workspace::new("grants-same-project", &["billing", "tax"]);
    prepare(&env, "caller", Some("github.com/a/one#caller.harness.json")).await;
    prepare(
        &env,
        "billing",
        Some("github.com/a/one#billing.harness.json"),
    )
    .await;
    prepare(&env, "tax", None).await;

    let grants = deploy_caller(&env, &workspace).await;

    assert_eq!(grants[0].outcome, GrantOutcome::Granted);
    assert_eq!(grants[1].outcome, GrantOutcome::Granted);
    assert!(
        grants[1].line.ends_with("note: namespace tax has no owner"),
        "{}",
        grants[1].line
    );
}

#[tokio::test]
async fn a_target_that_is_not_prepared_is_pending_and_admits_the_caller_once_prepared() {
    let env = common::env();
    let workspace = Workspace::new("grants-pending", &["billing"]);
    prepare(&env, "caller", None).await;

    let grants = deploy_caller(&env, &workspace).await;

    assert_eq!(grants.len(), 1);
    assert_eq!(grants[0].outcome, GrantOutcome::Pending);
    assert_eq!(grants[0].line, "pending: billing is not prepared yet");
    assert!(
        read_callers(&env.services.cluster, "billing")
            .await
            .unwrap()
            .is_none()
    );

    prepare(&env, "billing", None).await;
    let admitted = admit_callers(
        &env.services.cluster,
        &env.services.settings,
        &workspace.file("billing"),
        &mut |_| {},
    )
    .await
    .unwrap();

    assert_eq!(admitted.len(), 1);
    assert_eq!(admitted[0].outcome, GrantOutcome::Granted);
    let callers = read_callers(&env.services.cluster, "billing")
        .await
        .unwrap()
        .unwrap();
    assert!(callers.contains_key(&caller_id("caller")));
}

#[tokio::test]
async fn a_caller_that_is_not_prepared_is_not_admitted_in_the_reverse_direction() {
    let env = common::env();
    let workspace = Workspace::new("grants-reverse-unprepared", &["billing"]);
    prepare(&env, "billing", None).await;

    let admitted = admit_callers(
        &env.services.cluster,
        &env.services.settings,
        &workspace.file("billing"),
        &mut |_| {},
    )
    .await
    .unwrap();

    assert!(admitted.is_empty());
}

#[tokio::test]
async fn the_reverse_direction_obeys_the_owner_rule() {
    let env = common::env();
    let workspace = Workspace::new("grants-reverse-owner", &["billing"]);
    prepare(&env, "caller", Some("github.com/a/one#caller.harness.json")).await;
    prepare(
        &env,
        "billing",
        Some("github.com/b/two#billing.harness.json"),
    )
    .await;

    let admitted = admit_callers(
        &env.services.cluster,
        &env.services.settings,
        &workspace.file("billing"),
        &mut |_| {},
    )
    .await
    .unwrap();

    assert_eq!(admitted[0].outcome, GrantOutcome::RefusedOwner);
    assert!(
        read_callers(&env.services.cluster, "billing")
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn removing_the_reference_withdraws_the_automatic_grant() {
    let env = common::env();
    let workspace = Workspace::new("grants-withdraw", &["billing"]);
    prepare(&env, "caller", None).await;
    prepare(&env, "billing", None).await;
    deploy_caller(&env, &workspace).await;
    workspace.calls(&[]);

    let grants = deploy_caller(&env, &workspace).await;

    assert_eq!(grants.len(), 1);
    assert_eq!(grants[0].outcome, GrantOutcome::Withdrawn);
    assert_eq!(grants[0].target, "billing");
    let cluster = &env.services.cluster;
    let callers = read_callers(cluster, "billing").await.unwrap().unwrap();
    assert!(callers.is_empty());
    assert!(read_marks(cluster, "billing").await.unwrap().is_empty());
    let policy = policy_in_cluster(cluster, "billing")
        .await
        .unwrap()
        .unwrap();
    assert!(admitted_namespaces(&policy).is_empty());
}

#[tokio::test]
async fn a_withdrawal_leaves_targets_of_another_owner_alone() {
    let env = common::env();
    let workspace = Workspace::new("grants-withdraw-owner", &["billing"]);
    prepare(&env, "caller", Some("github.com/a/one#caller.harness.json")).await;
    prepare(
        &env,
        "billing",
        Some("github.com/a/one#billing.harness.json"),
    )
    .await;
    deploy_caller(&env, &workspace).await;
    // The target changed hands in the meantime.
    env.env
        .fake
        .cluster()
        .patch(
            &ahornblatt_k8s::kinds::NAMESPACE,
            None,
            "billing",
            &ahornblatt_agent_deploy::owner::owner_patch("github.com/b/two#billing.harness.json"),
        )
        .await
        .unwrap();
    workspace.calls(&[]);

    let grants = deploy_caller(&env, &workspace).await;

    assert!(grants.is_empty());
    let callers = read_callers(&env.services.cluster, "billing")
        .await
        .unwrap()
        .unwrap();
    assert!(callers.contains_key(&caller_id("caller")));
}

#[tokio::test]
async fn an_entry_made_by_hand_is_never_withdrawn() {
    let env = common::env();
    let workspace = Workspace::new("grants-manual", &["billing"]);
    prepare(&env, "caller", None).await;
    prepare(&env, "billing", None).await;
    // `agent allow`: an entry without a mark.
    let mut callers = ahornblatt_cluster_setup::callers::Callers::new();
    callers.insert(caller_id("caller"), "caller".to_owned());
    let cluster = &env.services.cluster;
    write_callers(cluster, "billing", &callers, &Default::default())
        .await
        .unwrap();

    let grants = deploy_caller(&env, &workspace).await;
    assert_eq!(grants[0].outcome, GrantOutcome::Unchanged);
    assert!(
        grants[0].line.ends_with("(allowed by hand)"),
        "{}",
        grants[0].line
    );
    workspace.calls(&[]);
    let grants = deploy_caller(&env, &workspace).await;

    assert!(grants.is_empty());
    let callers = read_callers(cluster, "billing").await.unwrap().unwrap();
    assert!(callers.contains_key(&caller_id("caller")));
    let object = cluster
        .get(
            &ahornblatt_k8s::kinds::CONFIG_MAP,
            Some("billing"),
            CALLERS_MAP,
        )
        .await
        .unwrap()
        .unwrap();
    assert!(object["metadata"]["annotations"].get(GRANTED_BY).is_none());
    let _ = NETWORK_POLICY;
}

fn write_worker_caller(workspace: &Workspace) {
    std::fs::write(
        workspace.file("caller"),
        r#"{ "version": 1, "name": "caller", "mode": "worker",
             "worker": { "agent_tools": ["harness:billing"] } }"#,
    )
    .unwrap();
}

#[tokio::test]
async fn a_worker_harness_is_admitted_at_the_harnesses_its_envelope_calls() {
    let env = common::env();
    let workspace = Workspace::new("grants-worker-caller", &[]);
    write_worker_caller(&workspace);
    prepare(&env, "caller", None).await;
    prepare(&env, "billing", None).await;

    let grants = deploy_caller(&env, &workspace).await;

    assert_eq!(grants.len(), 1, "{grants:?}");
    assert_eq!(grants[0].target, "billing");
    assert_eq!(grants[0].outcome, GrantOutcome::Granted);
    let callers = read_callers(&env.services.cluster, "billing")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(callers[&caller_id("caller")], "caller");
}

#[tokio::test]
async fn preparing_a_target_admits_the_worker_harness_that_calls_it() {
    let env = common::env();
    let workspace = Workspace::new("grants-worker-reverse", &[]);
    write_worker_caller(&workspace);
    prepare(&env, "caller", None).await;
    prepare(&env, "billing", None).await;

    let grants = admit_callers(
        &env.services.cluster,
        &env.services.settings,
        &workspace.file("billing"),
        &mut |_| {},
    )
    .await
    .unwrap();

    assert_eq!(grants.len(), 1, "{grants:?}");
    assert_eq!(grants[0].outcome, GrantOutcome::Granted);
}
