#![cfg(feature = "testing")]

//! `credentials_check`: the Job of `agent check` and what its log says per variable.

mod common;

use ahornblatt_cluster_setup::add::{AddRequest, add};
use ahornblatt_cluster_setup::credentials_check::{Verdict, execute, prepare};
use ahornblatt_k8s::testing::JobOutcome;

async fn alice() -> common::Env {
    let env = common::env();
    let request = AddRequest {
        agent: "alice".to_owned(),
        ..AddRequest::default()
    };
    add(&env.services, &request, &mut |_| {}).await.unwrap();
    env
}

#[tokio::test]
async fn without_variables_every_mapped_one_is_checked_and_an_unmapped_name_is_refused() {
    let env = alice().await;

    let job = prepare(&env.services, "alice", Vec::new()).await.unwrap();
    assert_eq!(job.namespace, "alice");
    assert_eq!(job.variables, ["AHORNBLATT_SERVER_TOKEN"]);

    let error = prepare(&env.services, "alice", vec!["NOPE".to_owned()])
        .await
        .unwrap_err();
    assert!(error.contains("NOPE is not mapped"), "{error}");
    let error = prepare(&env.services, "ghost", Vec::new())
        .await
        .unwrap_err();
    assert!(error.contains("agent ghost not found"), "{error}");
}

#[tokio::test]
async fn the_log_is_read_per_variable_and_the_job_is_deleted() {
    let env = alice().await;
    env.env.fake.set_job_outcome(JobOutcome::Succeeds(
        "starting\nresolved AHORNBLATT_SERVER_TOKEN from openbao (64 bytes)\n".into(),
    ));
    let job = prepare(&env.services, "alice", Vec::new()).await.unwrap();

    let report = execute(&env.services, &job, "img:1", 30).await.unwrap();

    assert_eq!(report.verdict, Verdict::Succeeded);
    assert_eq!(report.results.len(), 1);
    assert!(report.results[0].ok);
    assert_eq!(report.results[0].variable, "AHORNBLATT_SERVER_TOKEN");
    assert_eq!(report.results[0].source.as_deref(), Some("openbao"));
    assert_eq!(report.log.len(), 2);
    assert!(
        env.env
            .fake
            .paths("/api/v1/namespaces/alice/jobs/")
            .is_empty()
    );
}

#[tokio::test]
async fn a_failed_variable_names_its_source_and_reason_and_a_denied_read_gets_the_hint() {
    let env = alice().await;
    env.env.fake.set_job_outcome(JobOutcome::Fails(
        "credentials: AHORNBLATT_SERVER_TOKEN from openbao:kv/agents/other/x#value: read: HTTP 403: permission denied\n".into(),
    ));
    let job = prepare(&env.services, "alice", Vec::new()).await.unwrap();

    let report = execute(&env.services, &job, "img:1", 30).await.unwrap();

    assert_eq!(report.verdict, Verdict::Failed);
    let result = &report.results[0];
    assert!(!result.ok);
    assert_eq!(
        result.source.as_deref(),
        Some("openbao:kv/agents/other/x#value")
    );
    assert_eq!(
        result.reason.as_deref(),
        Some("read: HTTP 403: permission denied")
    );
    assert!(
        report.log[0]
            .hint
            .as_deref()
            .unwrap_or_default()
            .contains("only reads kv/data/agents/alice/*"),
        "{:?}",
        report.log
    );
}

#[tokio::test]
async fn a_check_that_does_not_finish_times_out_and_the_job_is_deleted() {
    let env = alice().await;
    env.env.fake.set_job_outcome(JobOutcome::Never);
    let job = prepare(&env.services, "alice", Vec::new()).await.unwrap();

    let report = execute(&env.services, &job, "img:1", 1).await.unwrap();

    assert_eq!(report.verdict, Verdict::TimedOut);
    assert!(!report.results[0].ok);
    assert!(
        env.env
            .fake
            .paths("/api/v1/namespaces/alice/jobs/")
            .is_empty()
    );
}
