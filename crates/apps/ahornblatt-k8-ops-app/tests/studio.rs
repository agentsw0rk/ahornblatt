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
async fn setting_the_a2a_token_says_that_the_studio_reads_it_at_its_start() {
    let env = env();
    ready(&env);
    let deployed = env
        .run(
            &["studio", "deploy", "--image", IMAGE, "--timeout", "5"],
            "",
        )
        .await;
    assert_eq!(deployed.code, 0, "{}", deployed.err);
    let set = env
        .run(
            &["studio", "secret", "set", "a2a-token"],
            "very-secret-a2a\n",
        )
        .await;
    assert_eq!(set.code, 0, "{}", set.err);
    assert!(
        set.out.contains("rollout restart deploy/ahornblatt-studio"),
        "{}",
        set.out
    );
    assert!(!set.out.contains("very-secret-a2a"), "{}", set.out);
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

const IDENTITY_POLICY: &str = "/apis/networking.k8s.io/v1/namespaces/identity/networkpolicies/identity-from-ahornblatt-studio";
const STUDIO_DEPLOYMENT: &str =
    "/apis/apps/v1/namespaces/ahornblatt-studio/deployments/ahornblatt-studio";

fn pod_env(deployment: &serde_json::Value, name: &str) -> Option<String> {
    deployment["spec"]["template"]["spec"]["containers"][0]["env"]
        .as_array()?
        .iter()
        .find(|entry| entry["name"] == name)
        .and_then(|entry| entry["value"].as_str().map(str::to_owned))
}

#[tokio::test]
async fn deploy_with_identity_refuses_without_the_identity_service_and_names_the_next_step() {
    let env = env();
    ready(&env);
    let run = env
        .run(&["studio", "deploy", "--image", IMAGE, "--identity"], "")
        .await;
    assert_eq!(run.code, 1, "{}", run.all());
    assert!(run.err.contains("identity install"), "{}", run.err);
    assert!(env.fake.object(STUDIO_DEPLOYMENT).is_none());
}

#[tokio::test]
async fn deploy_with_identity_tells_the_pod_the_service_and_admits_the_studio_namespace_there() {
    let env = env();
    env.prepare().await;
    env.fake
        .set_deployment_outcome(DeploymentOutcome::Ready(String::new()));
    env.install_identity(IMAGE).await;
    ready(&env);
    let args = [
        "studio",
        "deploy",
        "--image",
        IMAGE,
        "--identity",
        "--timeout",
        "5",
    ];
    let run = env.run(&args, "").await;
    assert_eq!(run.code, 0, "{}", run.all());
    let deployment = env.fake.object(STUDIO_DEPLOYMENT).unwrap();
    assert_eq!(
        pod_env(&deployment, "AHORNBLATT_IDENTITY_URL").as_deref(),
        Some("https://ahornblatt-identity.identity.svc:8443")
    );
    assert_eq!(
        pod_env(&deployment, "AHORNBLATT_IDENTITY_SPIFFE_ID").as_deref(),
        Some("spiffe://agentswork.de/ns/identity/sa/ahornblatt-identity")
    );
    let admit = env
        .fake
        .object(IDENTITY_POLICY)
        .expect("identity-from-ahornblatt-studio");
    let rule = &admit["spec"]["ingress"][0];
    assert_eq!(
        rule["from"][0]["namespaceSelector"]["matchLabels"]["kubernetes.io/metadata.name"],
        "ahornblatt-studio"
    );
    assert_eq!(rule["ports"][0]["port"], 8443);
    // The studio's namespace must not look like an agent's.
    let namespace = env
        .fake
        .object("/api/v1/namespaces/ahornblatt-studio")
        .unwrap();
    assert!(
        namespace["metadata"]["labels"]
            .get("ahornblatt.io/agent")
            .is_none()
    );

    let writes = env.fake.writes().len();
    let again = env.run(&args, "").await;
    assert_eq!(again.code, 0, "{}", again.all());
    assert!(
        !again.out.contains(": created") && !again.out.contains(": updated"),
        "{}",
        again.out
    );
    assert_eq!(env.fake.writes().len(), writes, "{}", again.out);

    let undeploy = env.run(&["studio", "undeploy"], "").await;
    assert_eq!(undeploy.code, 0, "{}", undeploy.all());
    assert!(env.fake.object(IDENTITY_POLICY).is_none());
}

#[tokio::test]
async fn deploy_without_identity_sets_no_identity_variables_and_writes_no_policy() {
    let env = env();
    env.prepare().await;
    env.fake
        .set_deployment_outcome(DeploymentOutcome::Ready(String::new()));
    env.install_identity(IMAGE).await;
    ready(&env);
    let run = env
        .run(
            &["studio", "deploy", "--image", IMAGE, "--timeout", "5"],
            "",
        )
        .await;
    assert_eq!(run.code, 0, "{}", run.all());
    let deployment = env.fake.object(STUDIO_DEPLOYMENT).unwrap();
    assert!(pod_env(&deployment, "AHORNBLATT_IDENTITY_URL").is_none());
    assert!(env.fake.object(IDENTITY_POLICY).is_none());
}

const ASSISTANT_DEPLOYMENT: &str =
    "/apis/apps/v1/namespaces/ahornblatt-studio/deployments/ahornblatt-assistant";
const ASSISTANT_SECRET: &str =
    "/api/v1/namespaces/ahornblatt-studio/secrets/ahornblatt-assistant-secrets";

#[tokio::test]
async fn deploy_makes_the_assistant_from_the_image_of_the_same_version_for_the_studio_only() {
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
        "Deployment ahornblatt-assistant: created",
        "ConfigMap ahornblatt-callers: created",
        "ClusterSPIFFEID ahornblatt-assistant: created",
        "NetworkPolicy ahornblatt-mtls-callers: created",
        "the assistant is ready",
        "studio secret set ANTHROPIC_API_KEY",
    ] {
        assert!(run.out.contains(line), "missing '{line}' in\n{}", run.out);
    }
    let assistant = env
        .fake
        .object(ASSISTANT_DEPLOYMENT)
        .expect("assistant Deployment");
    assert_eq!(
        assistant["spec"]["template"]["spec"]["containers"][0]["image"],
        "registry.example.com/ahornblatt-assistant:0.1.2"
    );
    let callers = env
        .fake
        .object("/api/v1/namespaces/ahornblatt-studio/configmaps/ahornblatt-callers")
        .unwrap();
    assert_eq!(
        callers["data"]["callers.json"].as_str().unwrap().trim(),
        "{\n  \"spiffe://agentswork.de/ns/ahornblatt-studio/sa/ahornblatt-studio\": \"studio\"\n}"
    );
    let studio = env
        .fake
        .object("/apis/apps/v1/namespaces/ahornblatt-studio/deployments/ahornblatt-studio")
        .unwrap();
    assert_eq!(
        pod_env(&studio, "AHORNBLATT_STUDIO_ASSISTANT_SPIFFE_ID").as_deref(),
        Some("spiffe://agentswork.de/ns/ahornblatt-studio/sa/ahornblatt-assistant")
    );
    assert!(
        !run.all().contains(
            env.fake.object(ASSISTANT_SECRET).unwrap()["stringData"]["server-token"]
                .as_str()
                .unwrap()
        )
    );
}

#[tokio::test]
async fn a_provider_without_a_key_in_the_secret_is_warned_about_with_the_exact_command() {
    let env = env();
    ready(&env);
    let args = [
        "studio",
        "deploy",
        "--image",
        IMAGE,
        "--assistant-provider",
        "anthropic",
        "--timeout",
        "5",
    ];
    let first = env.run(&args, "").await;
    assert_eq!(first.code, 0, "{}", first.all());
    for part in [
        "no ANTHROPIC_API_KEY in its Secret",
        "printf '%s' \"$KEY\" | ahornblatt-k8-ops studio secret set ANTHROPIC_API_KEY",
        "rollout restart deploy/ahornblatt-assistant",
    ] {
        assert!(
            first.err.contains(part),
            "missing '{part}' in\n{}",
            first.err
        );
    }
    env.run(
        &["studio", "secret", "set", "ANTHROPIC_API_KEY"],
        "sk-ant\n",
    )
    .await;
    let second = env.run(&args, "").await;
    assert!(!second.err.contains("ANTHROPIC_API_KEY"), "{}", second.err);
    let ollama = env
        .run(
            &[
                "studio",
                "deploy",
                "--image",
                IMAGE,
                "--assistant-provider",
                "ollama",
                "--timeout",
                "5",
            ],
            "",
        )
        .await;
    assert!(!ollama.err.contains("API_KEY"), "{}", ollama.err);
    let unknown = env
        .run(
            &[
                "studio",
                "deploy",
                "--image",
                IMAGE,
                "--assistant-provider",
                "nonesuch",
            ],
            "",
        )
        .await;
    assert_eq!(unknown.code, 1, "{}", unknown.all());
}

#[tokio::test]
async fn a_deploy_with_a_provider_closes_the_assistants_egress_and_without_one_leaves_it() {
    let env = env();
    ready(&env);
    let policy =
        "/apis/networking.k8s.io/v1/namespaces/ahornblatt-studio/networkpolicies/ahornblatt-egress";
    let plain = env
        .run(
            &["studio", "deploy", "--image", IMAGE, "--timeout", "5"],
            "",
        )
        .await;
    assert_eq!(plain.code, 0, "{}", plain.all());
    assert!(env.fake.object(policy).is_none());
    let run = env
        .run(
            &[
                "studio",
                "deploy",
                "--image",
                IMAGE,
                "--assistant-provider",
                "anthropic",
                "--timeout",
                "5",
            ],
            "",
        )
        .await;
    assert_eq!(run.code, 0, "{}", run.all());
    assert!(
        run.out.contains("NetworkPolicy ahornblatt-egress: created"),
        "{}",
        run.out
    );
    assert!(env.fake.object(policy).is_some());
    let undeploy = env.run(&["studio", "undeploy"], "").await;
    assert_eq!(undeploy.code, 0, "{}", undeploy.all());
    assert!(env.fake.object(policy).is_none());
}

#[tokio::test]
async fn no_assistant_deploys_the_studio_alone_and_an_explicit_image_wins() {
    let env = env();
    ready(&env);
    let run = env
        .run(
            &[
                "studio",
                "deploy",
                "--image",
                IMAGE,
                "--no-assistant",
                "--timeout",
                "5",
            ],
            "",
        )
        .await;
    assert_eq!(run.code, 0, "{}", run.all());
    assert!(env.fake.object(ASSISTANT_DEPLOYMENT).is_none());
    assert!(!run.out.contains("assistant"), "{}", run.out);
    let custom = env
        .run(
            &[
                "studio",
                "deploy",
                "--image",
                IMAGE,
                "--assistant-image",
                "mirror.example.com/a:9",
                "--timeout",
                "5",
            ],
            "",
        )
        .await;
    assert_eq!(custom.code, 0, "{}", custom.all());
    assert_eq!(
        env.fake.object(ASSISTANT_DEPLOYMENT).unwrap()["spec"]["template"]["spec"]["containers"][0]
            ["image"],
        "mirror.example.com/a:9"
    );
}

#[tokio::test]
async fn an_image_that_is_not_named_like_the_studio_needs_an_explicit_assistant_image() {
    let env = env();
    let run = env
        .run(
            &[
                "studio",
                "deploy",
                "--image",
                "registry.example.com/mystudio:1",
            ],
            "",
        )
        .await;
    assert_eq!(run.code, 1, "{}", run.all());
    assert!(run.err.contains("--assistant-image"), "{}", run.err);
    assert!(env.fake.writes().is_empty());
}

#[tokio::test]
async fn model_keys_of_the_assistant_go_into_its_secret_and_undeploy_removes_the_assistant() {
    let env = env();
    ready(&env);
    env.run(
        &["studio", "deploy", "--image", IMAGE, "--timeout", "5"],
        "",
    )
    .await;
    let set = env
        .run(
            &["studio", "secret", "set", "ANTHROPIC_API_KEY"],
            "sk-ant-secret\n",
        )
        .await;
    assert_eq!(set.code, 0, "{}", set.all());
    assert!(
        set.out
            .contains("rollout restart deploy/ahornblatt-assistant"),
        "{}",
        set.out
    );
    assert!(!set.all().contains("sk-ant-secret"));
    assert!(
        env.fake
            .object(ASSISTANT_SECRET)
            .unwrap()
            .to_string()
            .contains("ANTHROPIC_API_KEY")
    );
    let gone = env.run(&["studio", "undeploy"], "").await;
    assert_eq!(gone.code, 0, "{}", gone.all());
    for line in [
        "Deployment ahornblatt-assistant: deleted",
        "ClusterSPIFFEID ahornblatt-assistant: deleted",
    ] {
        assert!(gone.out.contains(line), "missing '{line}' in\n{}", gone.out);
    }
    assert!(env.fake.object(ASSISTANT_DEPLOYMENT).is_none());
    assert!(
        env.fake.object(ASSISTANT_SECRET).is_some(),
        "the keys stay without --purge-data"
    );
}

#[tokio::test]
async fn deploy_keeps_an_assistant_image_from_the_workspace_until_asked_to_replace_it() {
    let env = env();
    ready(&env);
    let args = ["studio", "deploy", "--image", IMAGE, "--timeout", "5"];
    let first = env.run(&args, "").await;
    assert_eq!(first.code, 0, "{}", first.all());
    ahornblatt_agent_deploy::studio::set_workspace_image(
        &env.fake.cluster(),
        "ahornblatt-studio",
        "ghcr.io/me/mine:1",
    )
    .await
    .unwrap();
    let image = || {
        env.fake.object(ASSISTANT_DEPLOYMENT).unwrap()["spec"]["template"]["spec"]["containers"][0]
            ["image"]
            .as_str()
            .unwrap()
            .to_owned()
    };

    let kept = env.run(&args, "").await;
    assert_eq!(kept.code, 0, "{}", kept.all());
    assert_eq!(image(), "ghcr.io/me/mine:1");
    for part in [
        "keeps its own image ghcr.io/me/mine:1",
        "--replace-assistant",
        "registry.example.com/ahornblatt-assistant:0.1.2",
    ] {
        assert!(kept.out.contains(part), "missing '{part}' in\n{}", kept.out);
    }

    let replaced = env
        .run(&[&args[..], &["--replace-assistant"]].concat(), "")
        .await;
    assert_eq!(replaced.code, 0, "{}", replaced.all());
    assert_eq!(image(), "registry.example.com/ahornblatt-assistant:0.1.2");
    assert!(
        replaced
            .out
            .contains("replaces the own image ghcr.io/me/mine:1"),
        "{}",
        replaced.out
    );
}
