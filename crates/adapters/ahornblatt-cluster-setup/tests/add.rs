#![cfg(feature = "testing")]

mod common;

use ahornblatt_cluster_setup::add::{AddRequest, Outcome, Step, add};

async fn run(env: &common::Env, request: &AddRequest) -> (Result<(), String>, Vec<Step>) {
    let mut steps = Vec::new();
    let result = add(&env.services, request, &mut |step| steps.push(step)).await;
    (result, steps)
}

fn request(agent: &str) -> AddRequest {
    AddRequest {
        agent: agent.to_owned(),
        ..AddRequest::default()
    }
}

#[tokio::test]
async fn add_reports_every_object_it_creates_in_order() {
    let env = common::env();
    let (result, steps) = run(&env, &request("alice")).await;
    result.unwrap();
    let kinds: Vec<_> = steps.iter().map(|step| step.kind).collect();
    assert_eq!(
        kinds,
        [
            "trust_domain",
            "namespace",
            "service_account",
            "cluster_spiffe_id",
            "server_token",
            "config_map",
            "openbao_policy",
            "openbao_role",
        ]
    );
    assert_eq!(steps[1].line, "namespace alice: created");
    assert_eq!(steps[1].outcome, Outcome::Created);
    assert!(steps[4].line.contains("server token kv/agents/alice/"));
}

#[tokio::test]
async fn adding_again_changes_nothing_and_keeps_the_server_token() {
    let env = common::env();
    run(&env, &request("alice")).await.0.unwrap();
    let writes = env.env.bao.lock().unwrap().kv.len();
    let (result, steps) = run(&env, &request("alice")).await;
    result.unwrap();
    let outcome = |kind: &str| steps.iter().find(|step| step.kind == kind).unwrap().outcome;
    assert_eq!(outcome("namespace"), Outcome::Unchanged);
    assert_eq!(outcome("config_map"), Outcome::Unchanged);
    assert_eq!(outcome("openbao_policy"), Outcome::Unchanged);
    assert_eq!(outcome("openbao_role"), Outcome::Unchanged);
    assert_eq!(outcome("server_token"), Outcome::Kept);
    assert_eq!(env.env.bao.lock().unwrap().kv.len(), writes);
}

#[tokio::test]
async fn an_agent_owned_elsewhere_is_refused_before_anything_is_written_unless_adopted() {
    let env = common::env();
    let mut first = request("alice");
    first.owner = Some("github.com/a/one#harness.json".to_owned());
    run(&env, &first).await.0.unwrap();

    let mut second = request("alice");
    second.owner = Some("github.com/b/two#harness.json".to_owned());
    let (result, steps) = run(&env, &second).await;
    let error = result.unwrap_err();
    assert!(error.contains("github.com/a/one"), "{error}");
    assert!(error.contains("--adopt"), "{error}");
    assert!(steps.iter().all(|step| step.kind == "trust_domain"));

    second.adopt = true;
    let (result, steps) = run(&env, &second).await;
    result.unwrap();
    let owner = steps.iter().find(|step| step.kind == "owner").unwrap();
    assert!(owner.line.contains("taken over from"), "{}", owner.line);
}

#[tokio::test]
async fn without_the_jwt_auth_method_add_names_the_command_and_writes_nothing() {
    let env = common::env();
    env.env.bao.lock().unwrap().auth.remove("jwt");
    let (result, steps) = run(&env, &request("alice")).await;
    assert!(result.unwrap_err().contains("openbao setup"));
    assert!(steps.iter().all(|step| step.kind == "trust_domain"));
}

#[tokio::test]
async fn an_invalid_name_is_refused() {
    let env = common::env();
    let (result, steps) = run(&env, &request("Not Valid")).await;
    assert!(result.unwrap_err().contains("not a valid agent name"));
    assert!(steps.is_empty());
}
