//! `ahornblatt-k8-ops studio deploy|undeploy|secret set` (ADR-0137 stage 1) against the fake cluster.

mod common;

use ahornblatt_k8s::testing::DeploymentOutcome;
use common::env;

const IMAGE: &str = "registry.example.com/ahornblatt-studio:0.1.2";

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
        "Namespace ahornblatt-studio: created",
        "ClusterRole ahornblatt-studio: created",
        "Deployment ahornblatt-studio: created",
        "NetworkPolicy ahornblatt-studio-ingress: created",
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
        again
            .out
            .contains("Deployment ahornblatt-studio: unchanged"),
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

const CF: [&str; 7] = [
    "studio",
    "deploy",
    "--image",
    IMAGE,
    "--tunnel-namespace",
    "default",
    "--tunnel-selector",
];

#[tokio::test]
async fn a_tunnel_namespace_with_a_selector_is_one_entry_of_the_policy_and_named_in_the_next_line()
{
    let env = env();
    ready(&env);
    let mut args = CF.to_vec();
    args.extend(["app=cloudflared", "--render"]);
    let render = env.run(&args, "").await;
    assert_eq!(render.code, 0, "{}", render.all());
    assert!(
        render.out.contains("- namespaceSelector:\n        matchLabels:\n          kubernetes.io/metadata.name: default\n      podSelector:\n        matchLabels:\n          app: cloudflared"),
        "{}",
        render.out
    );
    let mut args = CF.to_vec();
    args.extend(["app=cloudflared", "--timeout", "5"]);
    let run = env.run(&args, "").await;
    assert_eq!(run.code, 0, "{}", run.all());
    assert!(
        run.out
            .contains("only namespace default, pods app=cloudflared may reach"),
        "{}",
        run.out
    );
}

#[tokio::test]
async fn the_default_tunnel_is_the_namespace_cloudflared() {
    let env = env();
    ready(&env);
    let run = env
        .run(
            &["studio", "deploy", "--image", IMAGE, "--timeout", "5"],
            "",
        )
        .await;
    assert!(
        run.out.contains("only namespace cloudflared may reach"),
        "{}",
        run.out
    );
}

const POLICY: &str = "/apis/networking.k8s.io/v1/namespaces/ahornblatt-studio/networkpolicies/ahornblatt-studio-ingress";

fn policy_text(env: &common::Env) -> String {
    env.fake
        .object(POLICY)
        .expect("the NetworkPolicy exists")
        .to_string()
}

const KEEPING: &str = "tunnel: keeping namespace default, pods app=cloudflared (from the existing NetworkPolicy; pass --tunnel-namespace to change it)";

#[tokio::test]
async fn a_deploy_without_tunnel_options_keeps_the_tunnel_of_the_existing_policy() {
    let env = env();
    ready(&env);
    let mut args = CF.to_vec();
    args.extend(["app=cloudflared", "--timeout", "5"]);
    assert_eq!(env.run(&args, "").await.code, 0);
    let run = env
        .run(
            &["studio", "deploy", "--image", IMAGE, "--timeout", "5"],
            "",
        )
        .await;
    assert_eq!(run.code, 0, "{}", run.all());
    assert!(run.out.contains(KEEPING), "{}", run.out);
    assert!(
        run.out
            .contains("NetworkPolicy ahornblatt-studio-ingress: unchanged"),
        "{}",
        run.out
    );
    assert!(
        run.out
            .contains("only namespace default, pods app=cloudflared may reach"),
        "{}",
        run.out
    );
    assert!(
        !policy_text(&env).contains("metadata.name\":\"cloudflared"),
        "{}",
        policy_text(&env)
    );
}

#[tokio::test]
async fn explicit_tunnel_options_replace_the_tunnel_of_the_existing_policy() {
    let env = env();
    ready(&env);
    let mut args = CF.to_vec();
    args.extend(["app=cloudflared", "--timeout", "5"]);
    assert_eq!(env.run(&args, "").await.code, 0);
    let run = env
        .run(
            &[
                "studio",
                "deploy",
                "--image",
                IMAGE,
                "--tunnel-namespace",
                "edge",
                "--timeout",
                "5",
            ],
            "",
        )
        .await;
    assert_eq!(run.code, 0, "{}", run.all());
    assert!(!run.out.contains("tunnel: keeping"), "{}", run.out);
    assert!(
        run.out.contains("only namespace edge may reach"),
        "{}",
        run.out
    );
    let policy = policy_text(&env);
    assert!(policy.contains("\"edge\""), "{policy}");
    assert!(!policy.contains("cloudflared"), "{policy}");
}

#[tokio::test]
async fn a_first_deploy_without_a_policy_says_nothing_about_keeping_and_uses_the_default() {
    let env = env();
    ready(&env);
    let run = env
        .run(
            &["studio", "deploy", "--image", IMAGE, "--timeout", "5"],
            "",
        )
        .await;
    assert!(!run.out.contains("tunnel: keeping"), "{}", run.out);
    assert!(policy_text(&env).contains("cloudflared"));
}

#[tokio::test]
async fn every_tunnel_entry_of_a_hand_edited_policy_is_kept_but_not_the_studios_own_pods() {
    let env = env();
    ready(&env);
    assert_eq!(
        env.run(
            &["studio", "deploy", "--image", IMAGE, "--timeout", "5"],
            ""
        )
        .await
        .code,
        0
    );
    let ns = |name: &str| serde_json::json!({"namespaceSelector": {"matchLabels": {"kubernetes.io/metadata.name": name}}});
    let mut policy = env.fake.object(POLICY).unwrap();
    policy["spec"]["ingress"][0]["from"] = serde_json::json!([
        {"namespaceSelector": {"matchLabels": {"kubernetes.io/metadata.name": "default"}},
         "podSelector": {"matchLabels": {"app": "cloudflared"}}},
        ns("edge"),
        {"podSelector": {"matchLabels": {"app.kubernetes.io/name": "ahornblatt-studio"}}},
    ]);
    env.fake.insert(POLICY, policy);
    let run = env
        .run(
            &["studio", "deploy", "--image", IMAGE, "--timeout", "5"],
            "",
        )
        .await;
    assert_eq!(run.code, 0, "{}", run.all());
    assert!(
        run.out.contains("tunnel: keeping namespace default, pods app=cloudflared or namespace edge (from the existing NetworkPolicy; pass --tunnel-namespace to change it)"),
        "{}",
        run.out
    );
    let policy = policy_text(&env);
    assert!(
        policy.contains("\"edge\"") && policy.contains("\"default\""),
        "{policy}"
    );
}

#[tokio::test]
async fn render_never_reads_the_cluster_and_uses_the_default_tunnel() {
    let env = env();
    ready(&env);
    let mut args = CF.to_vec();
    args.extend(["app=cloudflared", "--timeout", "5"]);
    assert_eq!(env.run(&args, "").await.code, 0);
    let run = env
        .run(&["studio", "deploy", "--image", IMAGE, "--render"], "")
        .await;
    assert_eq!(run.code, 0, "{}", run.all());
    assert!(
        run.out.contains("kubernetes.io/metadata.name: cloudflared"),
        "{}",
        run.out
    );
    assert!(!run.out.contains("tunnel: keeping"), "{}", run.out);
}

#[tokio::test]
async fn a_bad_tunnel_selector_or_namespace_or_a_selector_alone_is_refused_before_writing() {
    let env = env();
    for (extra, message) in [
        (
            vec!["--tunnel-namespace", "default", "--tunnel-selector", "app"],
            "--tunnel-selector",
        ),
        (
            vec!["--tunnel-namespace", "default", "--tunnel-selector=-a=b"],
            "--tunnel-selector",
        ),
        (
            vec![
                "--tunnel-namespace",
                "default",
                "--tunnel-selector",
                "a=b c",
            ],
            "--tunnel-selector",
        ),
        (
            vec!["--tunnel-namespace", "Not_Valid"],
            "--tunnel-namespace",
        ),
        (
            vec!["--tunnel-selector", "app=cloudflared"],
            "requires --tunnel-namespace",
        ),
    ] {
        let mut args = vec!["studio", "deploy", "--image", IMAGE];
        args.extend(extra.clone());
        let run = env.run(&args, "").await;
        assert_eq!(run.code, 1, "{extra:?}");
        assert!(run.err.contains(message), "{extra:?}: {}", run.err);
    }
    assert!(env.fake.writes().is_empty());
}

#[tokio::test]
async fn a_tunnel_without_a_pod_is_a_warning_and_with_a_pod_it_is_not() {
    let env = env();
    ready(&env);
    let mut args = CF.to_vec();
    args.extend(["app=cloudflared", "--timeout", "5"]);
    let run = env.run(&args, "").await;
    assert_eq!(run.code, 0, "{}", run.all());
    assert!(
        run.err.contains("warning: no tunnel pod found in default (app=cloudflared): the studio would be unreachable through it"),
        "{}",
        run.err
    );
    env.fake.insert(
        "/api/v1/namespaces/default/pods/cloudflared-abc",
        serde_json::json!({"apiVersion": "v1", "kind": "Pod",
            "metadata": {"name": "cloudflared-abc", "namespace": "default", "labels": {"app": "cloudflared"}}}),
    );
    let run = env.run(&args, "").await;
    assert!(!run.err.contains("no tunnel pod"), "{}", run.err);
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
        .object("/api/v1/namespaces/ahornblatt-studio/secrets/ahornblatt-studio-secrets")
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
        run.out.contains("Deployment ahornblatt-studio: deleted"),
        "{}",
        run.out
    );
    assert!(run.out.contains("kept"), "{}", run.out);
    assert!(
        env.fake
            .object(
                "/api/v1/namespaces/ahornblatt-studio/persistentvolumeclaims/ahornblatt-studio-data"
            )
            .is_some()
    );
    let purge = env
        .run(&["studio", "undeploy", "--purge-data", "--yes"], "")
        .await;
    assert_eq!(purge.code, 0, "{}", purge.all());
    assert!(
        env.fake
            .object("/api/v1/namespaces/ahornblatt-studio")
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
            .object("/api/v1/namespaces/ahornblatt-studio")
            .is_some()
    );
}
