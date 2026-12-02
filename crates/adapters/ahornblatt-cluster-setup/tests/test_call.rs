#![cfg(feature = "testing")]
//! Where the studio's test call goes (F14.37, ADR-0136 stage 3): the ready pod of the agent, its
//! HTTP port and the server token.

mod common;

use ahornblatt_cluster_setup::add::{AddRequest, add};
use ahornblatt_cluster_setup::secrets::{Scope, SecretError};
use ahornblatt_cluster_setup::test_call::{EndpointError, endpoint};
use serde_json::json;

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
    add(&env.services, &request, &mut |_| {}).await.unwrap();
}

fn pod(env: &common::Env, name: &str, created: &str, ready: bool) {
    env.env.fake.insert(
        &format!("/api/v1/namespaces/alice/pods/{name}"),
        json!({"kind": "Pod", "metadata": {"name": name, "namespace": "alice",
            "creationTimestamp": created,
            "labels": {"app.kubernetes.io/name": "ahornblatt", "ahornblatt.io/agent": "alice"}},
            "status": {"phase": "Running",
                "containerStatuses": [{"ready": ready, "restartCount": 0, "state": {"running": {}}}]}}),
    );
}

#[tokio::test]
async fn the_newest_ready_pod_the_http_port_and_the_token() {
    let env = common::env();
    prepared(&env).await;
    pod(&env, "alice-old", "2026-11-26T08:00:00Z", true);
    pod(&env, "alice-new", "2026-11-26T09:00:00Z", true);
    pod(&env, "alice-starting", "2026-11-26T10:00:00Z", false);
    let stored = env.env.bao.lock().unwrap().kv[KEY].last().unwrap().clone();

    let found = endpoint(&env.services, &studio(), "alice").await.unwrap();

    assert_eq!(found.namespace, "alice");
    assert_eq!(found.pod, "alice-new");
    assert_eq!(found.port, 8080);
    assert_eq!(found.token(), stored);
    assert!(!format!("{found:?}").contains(&stored));
}

#[tokio::test]
async fn without_a_ready_pod_the_call_says_so() {
    let env = common::env();
    prepared(&env).await;
    pod(&env, "alice-starting", "2026-11-26T10:00:00Z", false);

    let error = endpoint(&env.services, &studio(), "alice")
        .await
        .unwrap_err();

    assert!(matches!(error, EndpointError::NoReadyPod(_)), "{error}");
}

#[tokio::test]
async fn another_owners_agent_is_refused() {
    let env = common::env();
    prepared(&env).await;
    pod(&env, "alice-new", "2026-11-26T09:00:00Z", true);
    let other = Scope::Studio {
        owner: Some("github.com/acme/agents#other.harness.json".to_owned()),
    };

    let error = endpoint(&env.services, &other, "alice").await.unwrap_err();

    assert!(
        matches!(error, EndpointError::Secret(SecretError::OwnedElsewhere(_))),
        "{error}"
    );
}
