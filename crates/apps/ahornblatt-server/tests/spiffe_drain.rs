//! Shutting down the mTLS listener (ADR-0133): requests in flight finish, they are not dropped.

use std::sync::Arc;
use std::time::Duration;

use ahornblatt_server::{CallerMap, SpiffeInbound};
use ahornblatt_spiffe::testing::{FakeIdentity, TestCa};
use ahornblatt_spiffe::{SpiffeMatch, TlsIdentity};

const SERVICE: &str = "spiffe://agentswork.de/ns/reviewer/sa/reviewer";
const CALLER: &str = "spiffe://agentswork.de/ns/coordinator/sa/coordinator";

#[tokio::test]
async fn a_request_in_flight_when_the_mtls_listener_shuts_down_still_gets_its_answer() {
    let ca = TestCa::new("agentswork.de");
    let server = FakeIdentity::with_ca(&ca, SERVICE);
    let inbound = SpiffeInbound::with_identity(
        0,
        Arc::new(server.clone()),
        CallerMap::empty(),
        None,
        &["agentswork.de".to_owned()],
        true,
    )
    .unwrap();
    let router = axum::Router::new().route(
        "/slow",
        axum::routing::get(|| async {
            tokio::time::sleep(Duration::from_millis(600)).await;
            "finished"
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let serving = tokio::spawn(async move {
        inbound
            .serve(listener, router, async {
                let _ = stopped.await;
            })
            .await
    });
    let tls = FakeIdentity::with_ca(&ca, CALLER)
        .client_tls(&SpiffeMatch::Id(
            ahornblatt_spiffe::SpiffeId::parse(SERVICE).unwrap(),
        ))
        .unwrap();
    let client = reqwest::Client::builder()
        .use_preconfigured_tls(tls)
        .build()
        .unwrap();

    let call = tokio::spawn(async move {
        client
            .get(format!("https://localhost:{port}/slow"))
            .send()
            .await?
            .text()
            .await
    });
    tokio::time::sleep(Duration::from_millis(200)).await;
    stop.send(()).unwrap();

    assert_eq!(call.await.unwrap().unwrap(), "finished");
    serving.await.unwrap().unwrap();
}
