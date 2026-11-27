//! `grauwolf-k8-ops studio deploy|undeploy|secret set` (ADR-0137 stage 1) against the fake cluster.

mod common;

use common::env;
use grauwolf_k8s::testing::DeploymentOutcome;

const IMAGE: &str = "registry.example.com/grauwolf-studio:0.1.2";

fn ready(env: &common::Env) {
    env.fake.on_proxy(|_, _, _, _| (200, "ok".to_owned()));
    env.fake
        .set_deployment_outcome(DeploymentOutcome::Ready(String::new()));
}

#[tokio::test]
async fn deploy_renders_nothing_to_the_cluster_with_render_and_prints_the_yaml() {
    let env = env();
    let run = env
        .run(&["studio", "deploy", "--image", IMAGE, "--render"], "")
        .await;
    assert_eq!(run.code, 0, "{}", run.all());
    assert!(run.out.contains("kind: Deployment"), "{}", run.out);
    assert!(run.out.contains(IMAGE));
    assert!(env.fake.writes().is_empty(), "{:?}", env.fake.writes());
}

#[tokio::test]
async fn deploy_applies_the_objects_waits_and_says_what_is_left_to_do() {
    let env = env();
    ready(&env);
    let run = env
        .run(
            &["studio", "deploy", "--image", IMAGE, "--timeout", "5"],
            "",
        )
        .await;
    assert_eq!(run.code, 0, "{}", run.all());
    for line in [
        "Namespace grauwolf-studio: created",
        "ClusterRole grauwolf-studio: created",
        "Deployment grauwolf-studio: created",
        "NetworkPolicy grauwolf-studio-ingress: created",
        "studio secret set github-token",
        "cloudflared",
    ] {
        assert!(run.out.contains(line), "missing '{line}' in\n{}", run.out);
    }
    let again = env
        .run(
            &["studio", "deploy", "--image", IMAGE, "--timeout", "5"],
            "",
        )
        .await;
    assert!(
        again.out.contains("Deployment grauwolf-studio: unchanged"),
        "{}",
        again.out
    );
}

#[tokio::test]
async fn deploy_takes_namespace_storage_and_pull_secret_options() {
    let env = env();
    let run = env
        .run(
            &[
                "studio",
                "deploy",
                "--image",
                IMAGE,
                "--namespace",
                "studio-x",
                "--storage-size",
                "20Gi",
                "--storage-class",
                "fast",
                "--pull-secret",
                "regcred",
                "--render",
            ],
            "",
        )
        .await;
    assert_eq!(run.code, 0, "{}", run.all());
    for text in ["studio-x", "20Gi", "storageClassName: fast", "regcred"] {
        assert!(run.out.contains(text), "missing {text}");
    }
}

#[tokio::test]
async fn deploy_refuses_more_than_one_replica_and_a_bad_image_before_writing() {
    let env = env();
    let many = env
        .run(
            &["studio", "deploy", "--image", IMAGE, "--replicas", "2"],
            "",
        )
        .await;
    assert_eq!(many.code, 1);
    assert!(many.err.contains("stage 2"), "{}", many.err);
    let bad = env
        .run(&["studio", "deploy", "--image", "https://x/y:1"], "")
        .await;
    assert_eq!(bad.code, 1);
    assert!(bad.err.contains("--image"), "{}", bad.err);
    assert!(env.fake.writes().is_empty());
}

#[tokio::test]
async fn a_pod_that_cannot_pull_its_image_fails_the_deploy_with_the_reason() {
    let env = env();
    env.fake
        .set_deployment_outcome(DeploymentOutcome::ImagePullFails);
    let run = env
        .run(
            &["studio", "deploy", "--image", IMAGE, "--timeout", "5"],
            "",
        )
        .await;
    assert_eq!(run.code, 1);
    assert!(run.err.contains("ImagePullBackOff"), "{}", run.err);
}

#[tokio::test]
async fn secret_set_reads_the_value_from_stdin_and_never_prints_it() {
    let env = env();
    ready(&env);
    env.run(
        &["studio", "deploy", "--image", IMAGE, "--timeout", "5"],
        "",
    )
    .await;
    let run = env
        .run(
            &["studio", "secret", "set", "github-token"],
            "ghp_topsecret\n",
        )
        .await;
    assert_eq!(run.code, 0, "{}", run.all());
    assert!(!run.all().contains("ghp_topsecret"));
    assert!(run.out.contains("github-token"));
    let secret = env
        .fake
        .object("/api/v1/namespaces/grauwolf-studio/secrets/grauwolf-studio-secrets")
        .unwrap();
    assert_eq!(secret["stringData"]["github-token"], "ghp_topsecret");
    let unknown = env.run(&["studio", "secret", "set", "password"], "x").await;
    assert_eq!(unknown.code, 1);
    assert!(unknown.err.contains("github-token"), "{}", unknown.err);
}

#[tokio::test]
async fn undeploy_keeps_the_data_and_purge_data_removes_it() {
    let env = env();
    ready(&env);
    env.run(
        &["studio", "deploy", "--image", IMAGE, "--timeout", "5"],
        "",
    )
    .await;
    let run = env.run(&["studio", "undeploy"], "").await;
    assert_eq!(run.code, 0, "{}", run.all());
    assert!(
        run.out.contains("Deployment grauwolf-studio: deleted"),
        "{}",
        run.out
    );
    assert!(run.out.contains("kept"), "{}", run.out);
    assert!(
        env.fake
            .object(
                "/api/v1/namespaces/grauwolf-studio/persistentvolumeclaims/grauwolf-studio-data"
            )
            .is_some()
    );
    let purge = env
        .run(&["studio", "undeploy", "--purge-data", "--yes"], "")
        .await;
    assert_eq!(purge.code, 0, "{}", purge.all());
    assert!(
        env.fake
            .object("/api/v1/namespaces/grauwolf-studio")
            .is_none()
    );
}

#[tokio::test]
async fn purge_data_asks_first_and_stops_without_an_answer() {
    let env = env();
    ready(&env);
    env.run(
        &["studio", "deploy", "--image", IMAGE, "--timeout", "5"],
        "",
    )
    .await;
    let run = env.run(&["studio", "undeploy", "--purge-data"], "").await;
    assert_eq!(run.code, 1);
    assert!(run.err.contains("cancelled"), "{}", run.err);
    assert!(
        env.fake
            .object("/api/v1/namespaces/grauwolf-studio")
            .is_some()
    );
}
