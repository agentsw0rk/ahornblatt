//! `agent token rotate` and `agent user …` (F14.37) against a fake Kubernetes API server and a
//! fake OpenBao.

mod common;

use common::{Env, env};

async fn alice() -> Env {
    let env = env();
    env.prepare().await;
    let run = env.run(&["agent", "add", "alice"], "").await;
    assert_eq!(run.code, 0, "{}", run.all());
    env
}

fn versions(env: &Env) -> Vec<String> {
    env.bao.lock().unwrap().kv["kv/agents/alice/server-token"].clone()
}

#[tokio::test]
async fn token_rotate_writes_a_new_version_and_never_prints_it() {
    let env = alice().await;
    let before = versions(&env);
    assert_eq!(before.len(), 1);

    let run = env.run(&["agent", "token", "rotate", "alice"], "").await;

    assert_eq!(run.code, 0, "{}", run.all());
    let after = versions(&env);
    assert_eq!(after.len(), 2);
    assert_ne!(after[1], before[0]);
    assert!(run.out.contains("rotated (version 2)"), "{}", run.out);
    assert!(
        run.out.contains("after the next restart or deploy"),
        "{}",
        run.out
    );
    assert!(!run.all().contains(&after[1]), "{}", run.all());
    assert!(!run.all().contains(&before[0]), "{}", run.all());
}

fn users_text(env: &Env) -> String {
    env.fake
        .object("/api/v1/namespaces/alice/configmaps/ahornblatt-users")
        .unwrap()["data"]["users.json"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[tokio::test]
async fn user_add_prints_the_token_once_and_stores_its_hash() {
    let env = alice().await;

    let run = env.run(&["agent", "user", "add", "alice", "bob"], "").await;

    assert_eq!(run.code, 0, "{}", run.all());
    let token = run
        .out
        .split_whitespace()
        .find(|word| word.starts_with("gw_"))
        .unwrap_or_else(|| panic!("no token in {}", run.out))
        .to_owned();
    assert_eq!(token.len(), 35);
    assert!(run.out.contains("only time"), "{}", run.out);
    assert!(!users_text(&env).contains(&token));
    assert!(users_text(&env).contains("sha256:"));

    let list = env.run(&["agent", "user", "list", "alice"], "").await;
    assert_eq!(list.code, 0, "{}", list.all());
    assert!(list.out.contains("bob"), "{}", list.out);
    assert!(!list.all().contains(&token), "{}", list.all());
    assert!(!list.all().contains("sha256"), "{}", list.all());
}

#[tokio::test]
async fn user_remove_deletes_the_user_and_an_unknown_one_fails() {
    let env = alice().await;
    env.run(&["agent", "user", "add", "alice", "bob"], "").await;

    let run = env
        .run(&["agent", "user", "remove", "alice", "bob"], "")
        .await;
    assert_eq!(run.code, 0, "{}", run.all());
    let list = env.run(&["agent", "user", "list", "alice"], "").await;
    assert!(!list.out.contains("bob"), "{}", list.out);

    let again = env
        .run(&["agent", "user", "remove", "alice", "bob"], "")
        .await;
    assert_ne!(again.code, 0);
}

#[tokio::test]
async fn token_rotate_of_an_unknown_agent_fails() {
    let env = alice().await;
    let run = env.run(&["agent", "token", "rotate", "nobody"], "").await;
    assert_ne!(run.code, 0);
    assert_eq!(versions(&env).len(), 1);
}
