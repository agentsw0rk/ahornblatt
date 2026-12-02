//! The name of an agent in the cluster and its owner (ADR-0128 addendum H12): `agent add` and
//! `agent deploy` against a fake Kubernetes API server and a fake OpenBao.

mod common;

use ahornblatt_k8s::testing::DeploymentOutcome;
use ahornblatt_test::TestDir;
use common::{Env, env};
use serde_json::{Value, json};

const OWNER: &str = "ahornblatt.io/owner";
const A: &str = "github.com/acme/agents#reviewer.harness.json";
const B: &str = "github.com/other/agents#harnesses/reviewer.harness.json";
const IMAGE: &str = "registry.example.com/reviewer:1.0";

fn namespace(env: &Env, name: &str) -> Value {
    env.fake
        .object(&format!("/api/v1/namespaces/{name}"))
        .expect("namespace")
}

fn owner(env: &Env, name: &str) -> Option<String> {
    namespace(env, name)["metadata"]["annotations"][OWNER]
        .as_str()
        .map(str::to_owned)
}

fn write_harness(dir: &TestDir, fields: Value) -> String {
    let mut harness = json!({"version": 1, "name": "reviewer", "spec": "reviewer.json"});
    harness
        .as_object_mut()
        .unwrap()
        .extend(fields.as_object().unwrap().clone());
    let file = dir.join("reviewer.harness.json");
    std::fs::write(&file, harness.to_string()).unwrap();
    file.display().to_string()
}

/// A project: a git checkout with `origin` and the harness file committed.
fn project(name: &str, remote: &str) -> (TestDir, String) {
    let dir = TestDir::new(name);
    let file = write_harness(&dir, json!({}));
    let repository = git2::Repository::init(&*dir).unwrap();
    repository.remote("origin", remote).unwrap();
    let mut index = repository.index().unwrap();
    index
        .add_path(std::path::Path::new("reviewer.harness.json"))
        .unwrap();
    index.write().unwrap();
    let tree = repository.find_tree(index.write_tree().unwrap()).unwrap();
    let signature = git2::Signature::now("t", "t@example.com").unwrap();
    repository
        .commit(
            Some("refs/heads/main"),
            &signature,
            &signature,
            "first",
            &tree,
            &[],
        )
        .unwrap();
    repository.set_head("refs/heads/main").unwrap();
    (dir, file)
}

async fn prepared() -> Env {
    let env = env();
    env.prepare().await;
    env.fake.set_deployment_outcome(DeploymentOutcome::Ready(
        "listening on 0.0.0.0:8080\n".into(),
    ));
    env
}

#[tokio::test]
async fn add_with_an_owner_marks_the_namespace_and_the_same_owner_again_is_fine() {
    let env = prepared().await;

    let first = env
        .run(&["agent", "add", "reviewer", "--owner", A], "")
        .await;
    let again = env
        .run(&["agent", "add", "reviewer", "--owner", A], "")
        .await;

    assert_eq!(first.code, 0, "{}", first.all());
    assert_eq!(owner(&env, "reviewer").as_deref(), Some(A));
    assert!(first.out.contains(&format!("owner {A}")), "{}", first.out);
    assert_eq!(again.code, 0, "{}", again.all());
}

#[tokio::test]
async fn add_without_an_owner_leaves_an_unmarked_namespace_unmarked() {
    let env = prepared().await;

    let run = env.run(&["agent", "add", "reviewer"], "").await;

    assert_eq!(run.code, 0, "{}", run.all());
    assert_eq!(owner(&env, "reviewer"), None);
}

#[tokio::test]
async fn add_for_another_owner_is_refused_before_anything_is_written_and_names_the_owner() {
    let env = prepared().await;
    env.run(&["agent", "add", "reviewer", "--owner", A], "")
        .await;
    let writes = env.fake.writes().len();
    let bao_writes = env.bao_writes();

    let refused = env
        .run(&["agent", "add", "reviewer", "--owner", B], "")
        .await;
    let anonymous = env.run(&["agent", "add", "reviewer"], "").await;

    for run in [&refused, &anonymous] {
        assert_eq!(run.code, 1, "{}", run.all());
        assert!(run.err.contains(&format!("belongs to {A}")), "{}", run.err);
    }
    assert!(refused.err.contains("--adopt"), "{}", refused.err);
    assert_eq!(env.fake.writes().len(), writes);
    assert_eq!(env.bao_writes(), bao_writes);
    assert_eq!(owner(&env, "reviewer").as_deref(), Some(A));
}

#[tokio::test]
async fn add_with_adopt_replaces_the_owner() {
    let env = prepared().await;
    env.run(&["agent", "add", "reviewer", "--owner", A], "")
        .await;

    let run = env
        .run(&["agent", "add", "reviewer", "--owner", B, "--adopt"], "")
        .await;

    assert_eq!(run.code, 0, "{}", run.all());
    assert_eq!(owner(&env, "reviewer").as_deref(), Some(B));
    assert!(
        run.out.contains(&format!("taken over from {A}")),
        "{}",
        run.out
    );
}

#[tokio::test]
async fn add_with_a_harness_takes_the_name_the_namespace_and_the_owner_from_the_project() {
    let env = prepared().await;
    let (_dir, file) = project("owner-add-harness", "git@github.com:acme/agents.git");
    let (_other, named) = project("owner-add-named", "https://github.com/acme/agents.git");
    std::fs::write(
        &named,
        json!({"version": 1, "name": "reviewer", "spec": "r.json",
            "cluster_name": "acme-reviewer", "namespace": "acme"})
        .to_string(),
    )
    .unwrap();

    let plain = env.run(&["agent", "add", "--harness", &file], "").await;
    let renamed = env.run(&["agent", "add", "--harness", &named], "").await;

    assert_eq!(plain.code, 0, "{}", plain.all());
    assert_eq!(owner(&env, "reviewer").as_deref(), Some(A));
    assert_eq!(renamed.code, 0, "{}", renamed.all());
    let acme = namespace(&env, "acme");
    assert_eq!(
        acme["metadata"]["labels"]["ahornblatt.io/agent"],
        "acme-reviewer"
    );
    assert_eq!(
        acme["metadata"]["annotations"][OWNER],
        "github.com/acme/agents#reviewer.harness.json"
    );
    assert!(
        env.bao
            .lock()
            .unwrap()
            .roles
            .contains_key("agent-acme-reviewer")
    );
}

#[tokio::test]
async fn the_name_prefix_of_the_workspace_names_the_agent_in_the_cluster() {
    let env = prepared().await;
    let dir = TestDir::new("owner-prefix");
    std::fs::write(
        dir.join("ahornblatt.toml"),
        "[harness]\nname_prefix = \"acme-\"\n",
    )
    .unwrap();
    let file = write_harness(&dir, json!({}));

    let run = env.run(&["agent", "add", "--harness", &file], "").await;

    assert_eq!(run.code, 0, "{}", run.all());
    assert_eq!(
        namespace(&env, "acme-reviewer")["metadata"]["labels"]["ahornblatt.io/agent"],
        "acme-reviewer"
    );
    assert_eq!(owner(&env, "acme-reviewer"), None);
}

#[tokio::test]
async fn deploy_marks_an_unmarked_agent_and_refuses_another_owner_until_adopted() {
    let env = prepared().await;
    env.run(&["agent", "add", "reviewer"], "").await;
    let (_dir, file) = project("owner-deploy", "git@github.com:acme/agents.git");
    let deploy = [
        "agent",
        "deploy",
        "--harness",
        file.as_str(),
        "--image",
        IMAGE,
    ];

    let first = env.run(&deploy, "").await;
    assert_eq!(first.code, 0, "{}", first.all());
    assert_eq!(owner(&env, "reviewer").as_deref(), Some(A));

    // Somebody else took the agent in the meantime.
    env.fake.insert("/api/v1/namespaces/reviewer", {
        let mut object = namespace(&env, "reviewer");
        object["metadata"]["annotations"][OWNER] = json!(B);
        object
    });
    let writes = env.fake.writes().len();
    let refused = env.run(&deploy, "").await;
    assert_eq!(refused.code, 1, "{}", refused.all());
    assert!(
        refused.err.contains(&format!("belongs to {B}")),
        "{}",
        refused.err
    );
    assert!(refused.err.contains("--adopt"), "{}", refused.err);
    assert_eq!(env.fake.writes().len(), writes);

    let mut adopt = deploy.to_vec();
    adopt.push("--adopt");
    let adopted = env.run(&adopt, "").await;
    assert_eq!(adopted.code, 0, "{}", adopted.all());
    assert_eq!(owner(&env, "reviewer").as_deref(), Some(A));
}

#[tokio::test]
async fn deploy_without_a_known_owner_may_not_touch_a_marked_agent() {
    let env = prepared().await;
    env.run(&["agent", "add", "reviewer", "--owner", A], "")
        .await;

    let run = env
        .run(&["agent", "deploy", "reviewer", "--image", IMAGE], "")
        .await;

    assert_eq!(run.code, 1, "{}", run.all());
    assert!(run.err.contains(&format!("belongs to {A}")), "{}", run.err);
    let unmarked = env
        .run(
            &["agent", "deploy", "reviewer", "--image", IMAGE, "--adopt"],
            "",
        )
        .await;
    assert_eq!(unmarked.code, 1, "{}", unmarked.all());
    assert!(unmarked.err.contains("no owner"), "{}", unmarked.err);
}

#[tokio::test]
async fn deploy_refuses_a_harness_whose_namespace_differs_from_where_the_agent_lives() {
    let env = prepared().await;
    env.run(&["agent", "add", "reviewer"], "").await;
    let dir = TestDir::new("owner-namespace");
    let file = write_harness(&dir, json!({"namespace": "elsewhere"}));

    let run = env
        .run(
            &["agent", "deploy", "--harness", &file, "--image", IMAGE],
            "",
        )
        .await;

    assert_eq!(run.code, 1, "{}", run.all());
    assert!(
        run.err.contains("lives in namespace reviewer"),
        "{}",
        run.err
    );
}
