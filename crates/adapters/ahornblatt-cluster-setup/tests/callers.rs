#![cfg(feature = "testing")]

mod common;

use ahornblatt_cluster_setup::add::{AddRequest, add};
use ahornblatt_cluster_setup::callers::{
    GRANTED_BY, Marks, admitted_namespaces, allow_caller, deny_caller, deny_caller_id,
    policy_in_cluster, read_callers, read_marks, write_callers,
};
use ahornblatt_cluster_setup::testing::DOMAIN;

fn id_of(agent: &str) -> String {
    format!("spiffe://{DOMAIN}/ns/{agent}/sa/{agent}")
}

async fn prepare(env: &common::Env, agent: &str) {
    add(
        &env.services,
        &AddRequest {
            agent: agent.to_owned(),
            ..AddRequest::default()
        },
        &mut |_| {},
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn allowing_a_caller_records_it_with_its_user_and_admits_its_namespace() {
    let env = common::env();
    prepare(&env, "billing").await;
    prepare(&env, "caller").await;

    let change = allow_caller(&env.services, "billing", "caller", Some("alice".into()))
        .await
        .unwrap();

    assert!(change.changed);
    assert_eq!(change.namespace, "billing");
    assert_eq!(change.ids, vec![id_of("caller")]);
    assert_eq!(
        change.lines[0],
        format!(
            "agent billing (namespace billing) allows {} as user alice: created",
            id_of("caller")
        )
    );
    let cluster = &env.services.cluster;
    let callers = read_callers(cluster, "billing").await.unwrap().unwrap();
    assert_eq!(callers[&id_of("caller")], "alice");
    let policy = policy_in_cluster(cluster, "billing")
        .await
        .unwrap()
        .unwrap();
    assert!(admitted_namespaces(&policy).contains("caller"));
}

#[tokio::test]
async fn allowing_by_hand_takes_the_mark_of_an_automatic_grant_away() {
    let env = common::env();
    prepare(&env, "billing").await;
    prepare(&env, "caller").await;
    let cluster = &env.services.cluster;
    let callers = [(id_of("caller"), "caller".to_owned())].into();
    let marks = Marks::from([(id_of("caller"), "harness caller.harness.json".to_owned())]);
    write_callers(cluster, "billing", &callers, &marks)
        .await
        .unwrap();

    allow_caller(&env.services, "billing", "caller", None)
        .await
        .unwrap();

    assert!(read_marks(cluster, "billing").await.unwrap().is_empty());
    let object = cluster
        .get(
            &ahornblatt_k8s::kinds::CONFIG_MAP,
            Some("billing"),
            "ahornblatt-callers",
        )
        .await
        .unwrap()
        .unwrap();
    assert!(object["metadata"]["annotations"].get(GRANTED_BY).is_none());
}

#[tokio::test]
async fn denying_a_caller_removes_it_and_its_namespace_from_the_policy() {
    let env = common::env();
    prepare(&env, "billing").await;
    prepare(&env, "caller").await;
    allow_caller(&env.services, "billing", "caller", None)
        .await
        .unwrap();

    let change = deny_caller(&env.services, "billing", "caller")
        .await
        .unwrap();

    assert!(change.changed);
    assert_eq!(
        change.lines[0],
        format!(
            "agent billing (namespace billing) no longer allows {}: removed",
            id_of("caller")
        )
    );
    let cluster = &env.services.cluster;
    let callers = read_callers(cluster, "billing").await.unwrap().unwrap();
    assert!(callers.is_empty());
    let policy = policy_in_cluster(cluster, "billing")
        .await
        .unwrap()
        .unwrap();
    assert!(!admitted_namespaces(&policy).contains("caller"));
}

#[tokio::test]
async fn denying_an_id_removes_that_entry_only() {
    let env = common::env();
    prepare(&env, "billing").await;
    prepare(&env, "caller").await;
    prepare(&env, "other").await;
    allow_caller(&env.services, "billing", "caller", None)
        .await
        .unwrap();
    allow_caller(&env.services, "billing", "other", None)
        .await
        .unwrap();

    let change = deny_caller_id(&env.services, "billing", &id_of("caller"))
        .await
        .unwrap();

    assert!(change.changed);
    let callers = read_callers(&env.services.cluster, "billing")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(callers.keys().collect::<Vec<_>>(), [&id_of("other")]);
}

#[tokio::test]
async fn denying_a_caller_that_is_not_allowed_changes_nothing() {
    let env = common::env();
    prepare(&env, "billing").await;
    prepare(&env, "caller").await;

    let change = deny_caller(&env.services, "billing", "caller")
        .await
        .unwrap();

    assert!(!change.changed);
    assert_eq!(
        change.lines[0],
        "agent billing (namespace billing) has no callers: unchanged"
    );
}

#[tokio::test]
async fn allowing_an_agent_that_does_not_exist_is_refused() {
    let env = common::env();
    prepare(&env, "billing").await;

    let error = allow_caller(&env.services, "billing", "ghost", None)
        .await
        .unwrap_err();

    assert!(error.starts_with("agent ghost not found"), "{error}");
}
