//! `delegation-probe install | remove | status` (ADR-0144) against a fake Kubernetes API server.

mod common;

use ahornblatt_k8s::testing::DeploymentOutcome;
use common::{Env, env};
use serde_json::{Value, json};

const IMAGE: &str = "registry.example.com/ahornblatt:1.0";
const NAMESPACE: &str = "/api/v1/namespaces/delegation-probe";
const DEPLOYMENT: &str = "/apis/apps/v1/namespaces/delegation-probe/deployments/delegation-probe";
const IDENTITY_POLICY: &str =
    "/apis/networking.k8s.io/v1/namespaces/identity/networkpolicies/identity-from-delegation-probe";
const ID: &str = "spiffe://agentswork.de/ns/delegation-probe/sa/delegation-probe";

async fn prepared() -> Env {
    let env = env();
    env.prepare().await;
    env.fake.set_deployment_outcome(DeploymentOutcome::Ready(
        "ahornblatt delegation-probe\n".into(),
    ));
    env
}

async fn install_identity(env: &Env) {
    env.install_identity(IMAGE).await;
}

async fn install(env: &Env) -> common::Run {
    env.run(&["delegation-probe", "install", "--image", IMAGE], "")
        .await
}

fn env_of(deployment: &Value, name: &str) -> Option<String> {
    deployment["spec"]["template"]["spec"]["containers"][0]["env"]
        .as_array()?
        .iter()
        .find(|entry| entry["name"] == name)
        .and_then(|entry| entry["value"].as_str().map(str::to_owned))
}

#[tokio::test]
async fn install_refuses_without_the_identity_service_and_names_the_next_step() {
    let env = prepared().await;
    let run = install(&env).await;
    assert_eq!(run.code, 1, "{}", run.all());
    assert!(run.err.contains("identity install"), "{}", run.err);
    assert!(env.fake.object(NAMESPACE).is_none());
}

#[tokio::test]
async fn install_writes_the_objects_of_the_probe_and_a_second_run_changes_nothing() {
    let env = prepared().await;
    install_identity(&env).await;
    let run = install(&env).await;
    assert_eq!(run.code, 0, "{}", run.all());
    assert!(run.out.contains("delegation probe: ready"), "{}", run.out);
    assert!(
        run.out
            .contains("kubectl port-forward -n delegation-probe deploy/delegation-probe 8081"),
        "{}",
        run.out
    );

    let namespace = env.fake.object(NAMESPACE).unwrap();
    let labels = &namespace["metadata"]["labels"];
    assert_eq!(labels["pod-security.kubernetes.io/enforce"], "restricted");
    assert_eq!(labels["ahornblatt.io/component"], "delegation-probe");
    assert_eq!(labels["app.kubernetes.io/managed-by"], "ahornblatt-k8-ops");
    assert!(
        env.fake
            .object("/api/v1/namespaces/delegation-probe/serviceaccounts/delegation-probe")
            .is_some()
    );
    let spiffe = env
        .fake
        .object("/apis/spire.spiffe.io/v1alpha1/clusterspiffeids/delegation-probe")
        .unwrap();
    assert_eq!(
        spiffe["spec"]["namespaceSelector"]["matchLabels"]["kubernetes.io/metadata.name"],
        "delegation-probe"
    );

    let deployment = env.fake.object(DEPLOYMENT).unwrap();
    assert_eq!(deployment["spec"]["replicas"], 1);
    let pod = &deployment["spec"]["template"]["spec"];
    assert_eq!(pod["securityContext"]["runAsNonRoot"], true);
    assert_eq!(pod["volumes"][0]["csi"]["driver"], "csi.spiffe.io");
    let container = &pod["containers"][0];
    assert_eq!(container["image"], IMAGE);
    assert_eq!(container["command"][1], "delegation-probe");
    assert_eq!(
        container["securityContext"]["capabilities"]["drop"],
        json!(["ALL"])
    );
    for (name, value) in [
        (
            "SPIFFE_ENDPOINT_SOCKET",
            "unix:///spiffe-workload-api/agent.sock",
        ),
        (
            "AHORNBLATT_IDENTITY_URL",
            "https://ahornblatt-identity.identity.svc:8443",
        ),
        (
            "AHORNBLATT_IDENTITY_SPIFFE_ID",
            "spiffe://agentswork.de/ns/identity/sa/ahornblatt-identity",
        ),
    ] {
        assert_eq!(env_of(&deployment, name).as_deref(), Some(value), "{name}");
    }

    let service = env
        .fake
        .object("/api/v1/namespaces/delegation-probe/services/delegation-probe")
        .unwrap();
    let ports = service["spec"]["ports"].to_string();
    assert!(
        ports.contains("\"name\":\"https\"") && ports.contains("\"port\":443"),
        "{ports}"
    );
    assert!(ports.contains("\"port\":8080"), "{ports}");

    let policy = env
        .fake
        .object("/apis/networking.k8s.io/v1/namespaces/delegation-probe/networkpolicies/ahornblatt-probe-ingress")
        .unwrap();
    let from = policy["spec"]["ingress"][1]["from"].to_string();
    assert!(from.contains("ahornblatt.io/agent"), "{from}");
    assert!(
        from.contains("\"ahornblatt.io/component\":\"studio\""),
        "{from}"
    );
    assert_eq!(policy["spec"]["ingress"][1]["ports"][0]["port"], 8443);

    // The identity service's ingress admits only namespaces with the agent label; the probe's
    // own policy in the identity namespace must admit the probe's namespace on the very port of
    // AHORNBLATT_IDENTITY_URL, and the probe's namespace must not get the agent label.
    assert!(labels.get("ahornblatt.io/agent").is_none());
    let admit = env
        .fake
        .object(IDENTITY_POLICY)
        .expect("identity-from-delegation-probe");
    assert_eq!(admit["metadata"]["namespace"], "identity");
    assert_eq!(
        admit["metadata"]["labels"]["app.kubernetes.io/managed-by"],
        "ahornblatt-k8-ops"
    );
    assert_eq!(
        admit["spec"]["podSelector"]["matchLabels"]["ahornblatt.io/agent"],
        "ahornblatt-identity"
    );
    let rule = &admit["spec"]["ingress"][0];
    assert_eq!(
        rule["from"][0]["namespaceSelector"]["matchLabels"]["kubernetes.io/metadata.name"],
        "delegation-probe"
    );
    let url = env_of(&deployment, "AHORNBLATT_IDENTITY_URL").unwrap();
    assert!(
        url.ends_with(&format!(":{}", rule["ports"][0]["port"])),
        "{url}"
    );

    let writes = env.fake.writes().len();
    let again = install(&env).await;
    assert_eq!(again.code, 0, "{}", again.all());
    assert!(
        !again.out.contains(": created") && !again.out.contains(": updated"),
        "{}",
        again.out
    );
    assert_eq!(env.fake.writes().len(), writes, "{}", again.out);
}

#[tokio::test]
async fn status_prints_the_id_and_the_port_forward_command_and_remove_deletes_only_its_own() {
    let env = prepared().await;
    let missing = env.run(&["delegation-probe", "status"], "").await;
    assert!(missing.out.contains("not installed"), "{}", missing.out);

    install_identity(&env).await;
    install(&env).await;
    let status = env.run(&["delegation-probe", "status"], "").await;
    assert!(status.out.contains("installed, ready"), "{}", status.out);
    assert!(status.out.contains(ID), "{}", status.out);
    let json: Value = serde_json::from_str(
        env.run(&["delegation-probe", "status", "--json"], "")
            .await
            .out
            .trim(),
    )
    .unwrap();
    assert_eq!(json["spiffe_id"], ID);
    assert_eq!(json["identity_policy"], true);
    assert!(
        status.out.contains("identity-from-delegation-probe"),
        "{}",
        status.out
    );
    assert_eq!(
        json["port_forward"],
        "kubectl port-forward -n delegation-probe deploy/delegation-probe 8081"
    );

    let removed = env.run(&["delegation-probe", "remove"], "").await;
    assert_eq!(removed.code, 0, "{}", removed.all());
    assert!(env.fake.object(NAMESPACE).is_none());
    assert!(env.fake.object(IDENTITY_POLICY).is_none());
    assert!(
        env.fake
            .object("/apis/spire.spiffe.io/v1alpha1/clusterspiffeids/delegation-probe")
            .is_none()
    );

    // A namespace of that name that the probe did not make is never touched.
    env.fake.insert(
        "/api/v1/namespaces/mine",
        json!({"metadata": {"name": "mine"}}),
    );
    for command in ["install", "remove"] {
        let mut args = vec!["delegation-probe", command, "--namespace", "mine"];
        if command == "install" {
            args.extend(["--image", IMAGE]);
        }
        let run = env.run(&args, "").await;
        assert_eq!(run.code, 1, "{}", run.all());
        assert!(run.err.contains("was not made by"), "{}", run.err);
    }
    assert!(env.fake.object("/api/v1/namespaces/mine").is_some());
}
