#![cfg(feature = "testing")]
//! The user tokens of an agent (F11.12, F14.37): the ConfigMap `ahornblatt-users` holds hashes only.

mod common;

use ahornblatt_cluster_setup::add::{AddRequest, add};
use ahornblatt_cluster_setup::secrets::{Scope, SecretError};
use ahornblatt_cluster_setup::users;

const OWNER: &str = "github.com/acme/agents#harnesses/bot.harness.json";
const MAP: &str = "/api/v1/namespaces/alice/configmaps/ahornblatt-users";

fn studio() -> Scope {
    Scope::Studio {
        owner: Some(OWNER.to_owned()),
    }
}

async fn prepared(env: &common::Env) {
    let request = AddRequest {
        agent: "alice".to_owned(),
        owner: Some(OWNER.to_owned()),
        ..AddRequest::default()
    };
    add(&env.services, &request, &mut |_| {}).await.unwrap();
}

fn stored(env: &common::Env) -> String {
    env.env.fake.object(MAP).unwrap()["data"]["users.json"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[tokio::test]
async fn add_returns_the_token_once_and_stores_only_its_hash() {
    let env = common::env();
    prepared(&env).await;

    let added = users::add(&env.services, &studio(), "alice", "bob")
        .await
        .unwrap();

    assert_eq!(added.user, "bob");
    assert!(added.token.starts_with("gw_"));
    assert_eq!(added.token.len(), 3 + 32);
    let text = stored(&env);
    assert!(!text.contains(&added.token), "{text}");
    assert!(
        text.contains(&format!("sha256:{}", users::token_hash(&added.token))),
        "{text}"
    );
    assert!(!format!("{added:?}").contains(&added.token));
}

#[tokio::test]
async fn list_names_the_users_and_nothing_else() {
    let env = common::env();
    prepared(&env).await;
    assert!(
        users::list(&env.services, &studio(), "alice")
            .await
            .unwrap()
            .is_empty()
    );
    users::add(&env.services, &studio(), "alice", "zoe")
        .await
        .unwrap();
    users::add(&env.services, &studio(), "alice", "bob")
        .await
        .unwrap();

    let names = users::list(&env.services, &studio(), "alice")
        .await
        .unwrap();

    assert_eq!(names, ["bob", "zoe"]);
}

#[tokio::test]
async fn remove_deletes_the_entry_and_an_unknown_user_is_not_found() {
    let env = common::env();
    prepared(&env).await;
    users::add(&env.services, &studio(), "alice", "bob")
        .await
        .unwrap();
    users::add(&env.services, &studio(), "alice", "zoe")
        .await
        .unwrap();

    users::remove(&env.services, &studio(), "alice", "bob")
        .await
        .unwrap();

    assert_eq!(
        users::list(&env.services, &studio(), "alice")
            .await
            .unwrap(),
        ["zoe"]
    );
    let error = users::remove(&env.services, &studio(), "alice", "bob")
        .await
        .unwrap_err();
    assert!(matches!(error, SecretError::NotFound(_)), "{error}");
}

#[tokio::test]
async fn bad_names_and_a_second_token_for_a_user_are_refused() {
    let env = common::env();
    prepared(&env).await;
    for bad in ["", &"x".repeat(129)] {
        let error = users::add(&env.services, &studio(), "alice", bad)
            .await
            .unwrap_err();
        assert!(matches!(error, SecretError::Invalid(_)), "{error}");
    }
    users::add(&env.services, &studio(), "alice", "bob")
        .await
        .unwrap();
    let before = stored(&env);

    let error = users::add(&env.services, &studio(), "alice", "bob")
        .await
        .unwrap_err();

    assert!(matches!(error, SecretError::Invalid(_)), "{error}");
    assert!(error.to_string().contains("remove"), "{error}");
    assert_eq!(stored(&env), before);
}

#[tokio::test]
async fn another_owners_agent_and_an_unprepared_agent_are_refused() {
    let env = common::env();
    let error = users::list(&env.services, &studio(), "alice")
        .await
        .unwrap_err();
    assert!(matches!(error, SecretError::NotPrepared(_)), "{error}");

    prepared(&env).await;
    let other = Scope::Studio {
        owner: Some("github.com/acme/agents#other.harness.json".to_owned()),
    };
    let error = users::add(&env.services, &other, "alice", "bob")
        .await
        .unwrap_err();
    assert!(matches!(error, SecretError::OwnedElsewhere(_)), "{error}");
    assert!(env.env.fake.object(MAP).is_none());
}
