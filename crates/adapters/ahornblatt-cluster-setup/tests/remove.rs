#![cfg(feature = "testing")]

//! `remove`: what `agent remove` deletes (namespace, OpenBao role and policy, optionally the
//! secrets) and the entries other agents keep of the removed one.

mod common;

use ahornblatt_cluster_setup::add::{AddRequest, add};
use ahornblatt_cluster_setup::callers::{Callers, ensure_policy, read_callers, write_callers};
use ahornblatt_cluster_setup::remove::{execute, plan};

const ALICE_ID: &str = "spiffe://agentswork.de/ns/alice/sa/alice";

async fn two_agents() -> common::Env {
    let env = common::env();
    for agent in ["alice", "bob"] {
        let request = AddRequest {
            agent: agent.to_owned(),
            ..AddRequest::default()
        };
        add(&env.services, &request, &mut |_| {}).await.unwrap();
    }
    // Bob lets alice call him.
    let callers = Callers::from([(ALICE_ID.to_owned(), "alice".to_owned())]);
    write_callers(&env.services.cluster, "bob", &callers, &Default::default())
        .await
        .unwrap();
    ensure_policy(&env.services.cluster, "bob", "bob", &callers, (8080, 8443))
        .await
        .unwrap();
    env
}

fn kv_keys(env: &common::Env, prefix: &str) -> Vec<String> {
    env.env
        .bao
        .lock()
        .unwrap()
        .kv
        .keys()
        .filter(|key| key.starts_with(prefix))
        .cloned()
        .collect()
}

#[tokio::test]
async fn the_plan_names_what_exists_and_who_keeps_an_entry() {
    let env = two_agents().await;

    let plan = plan(&env.services, "alice").await.unwrap();

    assert_eq!(plan.namespace.as_deref(), Some("alice"));
    assert!(plan.role_exists && plan.policy_exists);
    assert_eq!(
        plan.secrets.len(),
        1,
        "the server token: {:?}",
        plan.secrets
    );
    assert_eq!(plan.allowing, [("bob".to_owned(), "bob".to_owned())]);
    assert!(!plan.deployed);
}

#[tokio::test]
async fn an_unknown_agent_is_not_found() {
    let env = common::env();
    let error = plan(&env.services, "ghost").await.unwrap_err();
    assert!(error.contains("agent ghost not found"), "{error}");
}

#[tokio::test]
async fn execute_deletes_namespace_role_policy_and_the_entry_at_the_others_but_keeps_the_secrets() {
    let env = two_agents().await;
    let plan = plan(&env.services, "alice").await.unwrap();
    let mut seen = Vec::new();

    let steps = execute(&env.services, &plan, false, |step| {
        seen.push(step.line.clone())
    })
    .await
    .unwrap();

    let kinds: Vec<_> = steps.iter().map(|step| step.kind.as_str()).collect();
    assert_eq!(
        kinds,
        [
            "Namespace",
            "ConfigMap",
            "NetworkPolicy",
            "OpenBao role",
            "OpenBao policy"
        ]
    );
    assert_eq!(seen.len(), steps.len());
    assert_eq!(steps[0].line, "namespace alice: deleted");
    assert!(env.env.fake.object("/api/v1/namespaces/alice").is_none());
    assert!(
        !env.env
            .bao
            .lock()
            .unwrap()
            .roles
            .keys()
            .any(|key| key.contains("alice"))
    );
    assert!(
        !env.env
            .bao
            .lock()
            .unwrap()
            .policies
            .keys()
            .any(|key| key.contains("alice"))
    );
    assert!(
        read_callers(&env.services.cluster, "bob")
            .await
            .unwrap()
            .unwrap()
            .is_empty()
    );
    assert!(
        !kv_keys(&env, "kv/agents/alice/").is_empty(),
        "the secrets stay"
    );
}

#[tokio::test]
async fn purge_secrets_also_deletes_the_secrets_of_the_agent() {
    let env = two_agents().await;
    let plan = plan(&env.services, "alice").await.unwrap();

    let steps = execute(&env.services, &plan, true, |_| {}).await.unwrap();

    assert_eq!(steps.last().unwrap().kind, "OpenBao secrets");
    assert_eq!(steps.last().unwrap().line, "secrets of alice: 1 deleted");
    assert!(kv_keys(&env, "kv/agents/alice/").is_empty());
    assert!(
        !kv_keys(&env, "kv/agents/bob/").is_empty(),
        "other agents' secrets stay"
    );
}
