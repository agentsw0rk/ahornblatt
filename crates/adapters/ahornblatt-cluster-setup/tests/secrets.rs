#![cfg(feature = "testing")]

mod common;

use ahornblatt_cluster_setup::add::{AddRequest, add};
use ahornblatt_cluster_setup::secrets::{self, Scope, SecretError};
use ahornblatt_cluster_setup::testing::UPDATED_TIME;

const VALUE: &str = "s3cr3t-value-0042";
const OWNER: &str = "github.com/acme/agents#harnesses/bot.harness.json";

fn studio() -> Scope {
    Scope::Studio {
        owner: Some(OWNER.to_owned()),
    }
}

async fn prepared(env: &common::Env, owner: Option<&str>) {
    let request = AddRequest {
        agent: "alice".to_owned(),
        owner: owner.map(str::to_owned),
        ..AddRequest::default()
    };
    add(&env.services, &request, &mut |_| {}).await.unwrap();
}

async fn set(
    env: &common::Env,
    scope: &Scope,
    key: &str,
    variable: Option<&str>,
) -> Result<secrets::SetResult, SecretError> {
    let plan = secrets::plan_set(
        &env.services,
        scope,
        "alice",
        key,
        variable.map(str::to_owned),
    )
    .await?;
    plan.write(&env.services, VALUE).await
}

fn config(env: &common::Env) -> String {
    env.env
        .fake
        .object("/api/v1/namespaces/alice/configmaps/ahornblatt-config")
        .unwrap()["data"]["ahornblatt.toml"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[tokio::test]
async fn set_stores_the_value_and_maps_the_variable_in_the_configuration() {
    let env = common::env();
    prepared(&env, Some(OWNER)).await;
    let written = set(&env, &studio(), "jira", Some("ATLASSIAN_API_TOKEN"))
        .await
        .unwrap();
    assert_eq!(written.path, "agents/alice/jira");
    assert_eq!(written.version, 1);
    assert_eq!(written.bytes, VALUE.len());
    assert_eq!(
        env.env.bao.lock().unwrap().kv["kv/agents/alice/jira"],
        vec![VALUE.to_owned()]
    );
    assert!(
        config(&env).contains("ATLASSIAN_API_TOKEN = \"openbao:kv/agents/alice/jira#value\""),
        "{}",
        config(&env)
    );
    let mapping = written.mapping.unwrap();
    assert_eq!(mapping.source, "openbao:kv/agents/alice/jira#value");
}

#[tokio::test]
async fn set_maps_any_valid_variable_a_spec_may_name_but_refuses_those_read_directly() {
    let env = common::env();
    prepared(&env, Some(OWNER)).await;
    set(&env, &studio(), "miro", Some("MIRO_TOKEN"))
        .await
        .unwrap();
    assert!(config(&env).contains("MIRO_TOKEN = \"openbao:kv/agents/alice/miro#value\""));
    for name in [
        "PATH",
        "SPIFFE_ENDPOINT_SOCKET",
        "OTEL_EXPORTER_OTLP_ENDPOINT",
        "1BAD",
        "A-B",
    ] {
        let error = secrets::validate_variable(name).unwrap_err();
        assert!(matches!(error, SecretError::Invalid(_)), "{name}: {error}");
    }
}

#[test]
fn a_variable_for_a_harness_must_be_one_of_ahornblatt_s_or_named_by_its_spec() {
    let spec: std::collections::BTreeSet<String> = ["MIRO_TOKEN".to_owned()].into();
    let harness = "harnesses/bot.harness.json";
    secrets::validate_variable_for_spec("MIRO_TOKEN", harness, &spec).unwrap();
    secrets::validate_variable_for_spec("ATLASSIAN_API_TOKEN", harness, &spec).unwrap();
    let error = secrets::validate_variable_for_spec("OTHER_TOKEN", harness, &spec).unwrap_err();
    assert!(matches!(error, SecretError::Invalid(_)));
    assert_eq!(
        error.to_string(),
        "OTHER_TOKEN is used neither by ahornblatt nor by the spec of harnesses/bot.harness.json: the agent would refuse to start"
    );
    let forbidden = secrets::validate_variable_for_spec("HOME", harness, &spec).unwrap_err();
    assert!(
        forbidden.to_string().contains("read directly"),
        "{forbidden}"
    );
}

#[tokio::test]
async fn set_without_a_variable_leaves_the_configuration_alone() {
    let env = common::env();
    prepared(&env, Some(OWNER)).await;
    let before = config(&env);
    let written = set(&env, &studio(), "jira", None).await.unwrap();
    assert!(written.mapping.is_none());
    assert_eq!(config(&env), before);
}

#[tokio::test]
async fn list_gives_key_variable_version_and_time_but_never_a_value() {
    let env = common::env();
    prepared(&env, Some(OWNER)).await;
    set(&env, &studio(), "jira", Some("ATLASSIAN_API_TOKEN"))
        .await
        .unwrap();
    set(&env, &studio(), "jira", Some("ATLASSIAN_API_TOKEN"))
        .await
        .unwrap();
    set(&env, &studio(), "git", None).await.unwrap();
    let rows = secrets::list(&env.services, &studio(), "alice", true)
        .await
        .unwrap();
    let jira = rows.iter().find(|row| row.key == "jira").unwrap();
    assert_eq!(jira.variable.as_deref(), Some("ATLASSIAN_API_TOKEN"));
    assert_eq!(jira.version, Some(2));
    assert_eq!(jira.updated_at.as_deref(), Some(UPDATED_TIME));
    let git = rows.iter().find(|row| row.key == "git").unwrap();
    assert_eq!(git.variable, None);
    assert!(!format!("{rows:?}").contains(VALUE));
}

#[tokio::test]
async fn delete_removes_the_secret_and_with_unmap_its_mapping() {
    let env = common::env();
    prepared(&env, Some(OWNER)).await;
    set(&env, &studio(), "jira", Some("ATLASSIAN_API_TOKEN"))
        .await
        .unwrap();
    set(&env, &studio(), "other", Some("OPENAI_API_KEY"))
        .await
        .unwrap();

    // The command line keeps the configuration as it is.
    let kept = secrets::delete(&env.services, &Scope::Operator, "alice", "other", false)
        .await
        .unwrap();
    assert!(kept.unmapped.is_empty());
    assert!(config(&env).contains("OPENAI_API_KEY"));

    let deleted = secrets::delete(&env.services, &studio(), "alice", "jira", true)
        .await
        .unwrap();
    assert_eq!(deleted.unmapped, ["ATLASSIAN_API_TOKEN"]);
    assert!(
        !env.env
            .bao
            .lock()
            .unwrap()
            .kv
            .contains_key("kv/agents/alice/jira")
    );
    assert!(!config(&env).contains("ATLASSIAN_API_TOKEN"));
    let again = secrets::delete(&env.services, &studio(), "alice", "jira", true)
        .await
        .unwrap_err();
    assert!(matches!(again, SecretError::NotFound(_)), "{again}");
}

#[tokio::test]
async fn the_studio_refuses_an_agent_of_another_owner_and_writes_nothing() {
    let env = common::env();
    prepared(&env, Some("github.com/other/agents#bot.harness.json")).await;
    let error = set(&env, &studio(), "jira", Some("ATLASSIAN_API_TOKEN"))
        .await
        .unwrap_err();
    assert!(matches!(error, SecretError::OwnedElsewhere(_)), "{error}");
    assert!(error.to_string().contains("github.com/other/agents"));
    assert!(
        !env.env
            .bao
            .lock()
            .unwrap()
            .kv
            .contains_key("kv/agents/alice/jira")
    );
    let list = secrets::list(&env.services, &studio(), "alice", true).await;
    assert!(matches!(list, Err(SecretError::OwnedElsewhere(_))));
    // The operator of the command line is not bound by the owner.
    set(&env, &Scope::Operator, "jira", None).await.unwrap();
}

#[tokio::test]
async fn the_studio_refuses_an_agent_that_is_not_prepared() {
    let env = common::env();
    let error = set(&env, &studio(), "jira", None).await.unwrap_err();
    assert!(matches!(error, SecretError::NotPrepared(_)), "{error}");
    assert!(error.to_string().contains("prepare the agent first"));
    assert!(env.env.bao.lock().unwrap().kv.is_empty());
}

#[tokio::test]
async fn a_refused_set_names_agent_and_key_but_never_the_value() {
    let env = common::env();
    prepared(&env, Some(OWNER)).await;
    env.env.bao.lock().unwrap().deny_kv_writes = true;
    let error = set(&env, &studio(), "jira", None).await.unwrap_err();
    assert!(error.to_string().contains("secret alice/jira"), "{error}");
    assert!(!format!("{error:?}").contains(VALUE));

    for (key, variable) in [("bad key", None), ("jira", Some("HOME"))] {
        let error = set(&env, &studio(), key, variable).await.unwrap_err();
        assert!(matches!(error, SecretError::Invalid(_)), "{error}");
    }
    let plan = secrets::plan_set(&env.services, &studio(), "alice", "jira", None)
        .await
        .unwrap();
    let empty = plan.write(&env.services, "").await.unwrap_err();
    assert!(matches!(empty, SecretError::Invalid(_)));
}
