//! The users file is watched (F11.12, ADR-0136): a user added or removed takes effect without a
//! restart, and a broken file keeps the old users.

use std::time::Duration;

use ahornblatt_server::{Users, token_hash, with_auth};
use ahornblatt_test::TestDir;
use axum::Router;
use axum::routing::get;
use serde_json::json;

const ANNA: &str = "gw_00112233445566778899aabbccddeeff";
const BOB: &str = "gw_ffeeddccbbaa99887766554433221100";

async fn serve(users: Users) -> String {
    let router = with_auth(
        Router::new().route("/ping", get(|| async { "pong" })),
        Some("backend".to_owned()),
        users,
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    format!("http://{address}/ping")
}

async fn status(url: &str, token: &str) -> u16 {
    reqwest::Client::new()
        .get(url)
        .bearer_auth(token)
        .send()
        .await
        .unwrap()
        .status()
        .as_u16()
}

async fn until(url: &str, token: &str, expected: u16) {
    for _ in 0..100 {
        if status(url, token).await == expected {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{token} never got {expected}");
}

fn write_users(dir: &TestDir, users: serde_json::Value) {
    // A new size each time, so that the change is seen whatever the timestamp resolution.
    std::fs::write(dir.join("users.json"), users.to_string()).unwrap();
}

#[tokio::test]
async fn a_user_added_to_the_file_is_accepted_and_a_removed_one_refused_without_a_restart() {
    let dir = TestDir::new("users-watch");
    write_users(
        &dir,
        json!({ "anna": format!("sha256:{}", token_hash(ANNA)) }),
    );
    let users = Users::watch(&dir.join("users.json"), Duration::from_millis(50)).unwrap();
    let url = serve(users).await;
    assert_eq!(status(&url, ANNA).await, 200);
    assert_eq!(status(&url, BOB).await, 401);

    write_users(
        &dir,
        json!({ "anna": format!("sha256:{}", token_hash(ANNA)), "bob": format!("sha256:{}", token_hash(BOB)) }),
    );
    until(&url, BOB, 200).await;

    write_users(
        &dir,
        json!({ "bob": format!("sha256:{}", token_hash(BOB)) }),
    );
    until(&url, ANNA, 401).await;
    assert_eq!(status(&url, BOB).await, 200);
    assert_eq!(status(&url, "backend").await, 200);
}

#[tokio::test]
async fn a_broken_file_keeps_the_old_users() {
    let dir = TestDir::new("users-watch-broken");
    write_users(
        &dir,
        json!({ "anna": format!("sha256:{}", token_hash(ANNA)) }),
    );
    let users = Users::watch(&dir.join("users.json"), Duration::from_millis(50)).unwrap();
    let url = serve(users).await;

    std::fs::write(dir.join("users.json"), "{ not json at all").unwrap();
    tokio::time::sleep(Duration::from_millis(400)).await;

    assert_eq!(status(&url, ANNA).await, 200);
}

#[tokio::test]
async fn a_missing_or_invalid_file_at_the_start_is_an_error() {
    let dir = TestDir::new("users-watch-start");
    assert!(Users::watch(&dir.join("none.json"), Duration::from_millis(50)).is_err());
    std::fs::write(dir.join("bad.json"), "[]").unwrap();
    assert!(Users::watch(&dir.join("bad.json"), Duration::from_millis(50)).is_err());
}
