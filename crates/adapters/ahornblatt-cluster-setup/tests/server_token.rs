#![cfg(feature = "testing")]
//! The server token of an agent (F14.37): status without the value, one explicit reveal, rotation.

mod common;

use ahornblatt_cluster_setup::add::{AddRequest, add};
use ahornblatt_cluster_setup::secrets::{Scope, SecretError};
use ahornblatt_cluster_setup::server_token;

const OWNER: &str = "github.com/acme/agents#harnesses/bot.harness.json";
const KEY: &str = "kv/agents/alice/server-token";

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
    // `agent add` maps the token only at deploy; the token secret is made by `ensure_token`.
    add(&env.services, &request, &mut |_| {}).await.unwrap();
}

fn versions(env: &common::Env) -> Vec<String> {
    env.env.bao.lock().unwrap().kv[KEY].clone()
}

#[tokio::test]
async fn reveal_returns_the_token_that_agent_add_made() {
    let env = common::env();
    prepared(&env).await;
    let stored = versions(&env).pop().unwrap();

    let value = server_token::reveal(&env.services, &studio(), "alice")
        .await
        .unwrap();

    assert_eq!(value, stored);
    assert_eq!(value.len(), 64);
}

#[tokio::test]
async fn status_names_version_and_time_but_never_the_value() {
    let env = common::env();
    prepared(&env).await;
    let stored = versions(&env).pop().unwrap();

    let status = server_token::status(&env.services, &studio(), "alice")
        .await
        .unwrap();

    assert!(status.exists);
    assert_eq!(status.version, Some(1));
    assert_eq!(status.path, "agents/alice/server-token");
    assert!(!format!("{status:?}").contains(&stored));
}

#[tokio::test]
async fn rotate_writes_a_new_random_version() {
    let env = common::env();
    prepared(&env).await;
    let before = versions(&env).pop().unwrap();

    let rotated = server_token::rotate(&env.services, &studio(), "alice")
        .await
        .unwrap();

    assert_eq!(rotated.version, 2);
    let all = versions(&env);
    assert_eq!(all.len(), 2);
    assert_ne!(all[1], before);
    assert_eq!(all[1].len(), 64);
    assert!(!format!("{rotated:?}").contains(&all[1]));
    assert_eq!(
        server_token::reveal(&env.services, &studio(), "alice")
            .await
            .unwrap(),
        all[1]
    );
}

#[tokio::test]
async fn another_owners_agent_is_refused_and_nothing_is_written() {
    let env = common::env();
    prepared(&env).await;
    let other = Scope::Studio {
        owner: Some("github.com/acme/agents#other.harness.json".to_owned()),
    };

    let error = server_token::rotate(&env.services, &other, "alice")
        .await
        .unwrap_err();

    assert!(matches!(error, SecretError::OwnedElsewhere(_)), "{error}");
    assert_eq!(versions(&env).len(), 1);
    assert!(matches!(
        server_token::reveal(&env.services, &other, "alice").await,
        Err(SecretError::OwnedElsewhere(_))
    ));
}

#[tokio::test]
async fn an_agent_that_is_not_prepared_is_refused() {
    let env = common::env();
    let error = server_token::status(&env.services, &studio(), "alice")
        .await
        .unwrap_err();
    assert!(matches!(error, SecretError::NotPrepared(_)), "{error}");
}

#[tokio::test]
async fn a_token_mapped_to_another_source_is_not_managed() {
    let env = common::env();
    prepared(&env).await;
    let config = env
        .env
        .fake
        .object("/api/v1/namespaces/alice/configmaps/ahornblatt-config")
        .unwrap()["data"]["ahornblatt.toml"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(config.contains("AHORNBLATT_SERVER_TOKEN"), "{config}");
    let config = config.replace(
        "openbao:kv/agents/alice/server-token#value",
        "openbao:kv/mine#v",
    );
    env.env
        .fake
        .cluster()
        .ensure(
            &ahornblatt_k8s::kinds::CONFIG_MAP,
            Some("alice"),
            &ahornblatt_agent_deploy::objects::config_map_object("alice", &config),
        )
        .await
        .unwrap();

    let error = server_token::rotate(&env.services, &Scope::Operator, "alice")
        .await
        .unwrap_err();

    assert!(error.to_string().contains("openbao:kv/mine#v"), "{error}");
    assert_eq!(versions(&env).len(), 1);
}
