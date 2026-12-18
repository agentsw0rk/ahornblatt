//! Bounded retries of the A2A client (ADR-0133): only where the request most likely did not run.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use ahornblatt_a2a::{A2aClient, Pause};
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// Records the waits instead of sleeping; `on_first` runs during the first wait (a server that
/// comes up while the client waits).
#[derive(Default)]
struct Recorder {
    waits: Mutex<Vec<Duration>>,
    on_first: Mutex<Option<BoxFuture<'static, ()>>>,
}

impl Pause for Recorder {
    fn pause(&self, wait: Duration) -> BoxFuture<'_, ()> {
        self.waits.lock().unwrap().push(wait);
        let action = self.on_first.lock().unwrap().take();
        Box::pin(async move {
            if let Some(action) = action {
                action.await;
            }
        })
    }
}

impl Recorder {
    fn waits(&self) -> Vec<Duration> {
        self.waits.lock().unwrap().clone()
    }
}

fn card(endpoint: &str) -> Value {
    json!({
        "name": "reviewer", "description": "Reviews",
        "supportedInterfaces": [
            { "url": endpoint, "protocolBinding": "JSONRPC", "protocolVersion": "1.0" }
        ],
        "version": "1", "capabilities": {}, "defaultInputModes": ["text/plain"],
        "defaultOutputModes": ["text/plain"], "skills": []
    })
}

fn completed() -> Value {
    json!({ "jsonrpc": "2.0", "id": 1, "result": { "task": {
        "id": "t", "contextId": "c", "status": { "state": "TASK_STATE_COMPLETED" },
        "artifacts": [ { "artifactId": "a", "parts": [ { "text": "done" } ] } ] } } })
}

/// A server with the card, whose JSON-RPC endpoint is `/rpc`.
async fn serve_card() -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/.well-known/agent-card.json"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(card(&format!("{}/rpc", server.uri()))),
        )
        .mount(&server)
        .await;
    server
}

async fn client(server: &MockServer, pause: &Arc<Recorder>) -> A2aClient {
    let pause: Arc<dyn Pause> = Arc::clone(pause) as Arc<dyn Pause>;
    A2aClient::connect(&server.uri(), &[])
        .await
        .unwrap()
        .with_pause(pause)
}

fn within_jitter(wait: Duration, nominal_ms: u64) -> bool {
    let ms = wait.as_millis() as u64;
    ms >= nominal_ms * 8 / 10 && ms <= nominal_ms * 12 / 10
}

#[tokio::test]
async fn a_refused_connection_is_retried_and_the_second_attempt_succeeds() {
    // The endpoint of the card points to a port nobody listens on yet. The socket stays bound
    // (a bound socket that does not listen refuses connections), so no other test of this binary
    // can get the port from `bind("127.0.0.1:0")` and answer the first attempt.
    let reserved = tokio::net::TcpSocket::new_v4().unwrap();
    reserved.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let port = reserved.local_addr().unwrap().port();
    let card_server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/.well-known/agent-card.json"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(card(&format!("http://127.0.0.1:{port}/rpc"))),
        )
        .mount(&card_server)
        .await;
    let pause = Arc::new(Recorder::default());
    let late: Arc<Mutex<Option<MockServer>>> = Arc::default();
    let keep = Arc::clone(&late);
    *pause.on_first.lock().unwrap() = Some(Box::pin(async move {
        let listener = reserved.listen(16).unwrap().into_std().unwrap();
        let server = MockServer::builder().listener(listener).start().await;
        Mock::given(method("POST"))
            .and(path("/rpc"))
            .respond_with(ResponseTemplate::new(200).set_body_json(completed()))
            .mount(&server)
            .await;
        *keep.lock().unwrap() = Some(server);
    }));
    let client = client(&card_server, &pause).await;

    assert_eq!(client.send("go").await.unwrap(), "done");

    let waits = pause.waits();
    assert_eq!(waits.len(), 1, "{waits:?}");
    assert!(within_jitter(waits[0], 500), "{waits:?}");
}

#[tokio::test]
async fn a_503_twice_then_success_takes_three_attempts_with_growing_waits() {
    let server = serve_card().await;
    Mock::given(method("POST"))
        .and(path("/rpc"))
        .respond_with(ResponseTemplate::new(503))
        .up_to_n_times(2)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/rpc"))
        .respond_with(ResponseTemplate::new(200).set_body_json(completed()))
        .mount(&server)
        .await;
    let pause = Arc::new(Recorder::default());
    let client = client(&server, &pause).await;

    assert_eq!(client.send("go").await.unwrap(), "done");

    let waits = pause.waits();
    assert_eq!(waits.len(), 2, "{waits:?}");
    assert!(within_jitter(waits[0], 500), "{waits:?}");
    assert!(within_jitter(waits[1], 1500), "{waits:?}");
}

#[tokio::test]
async fn a_503_that_never_ends_stops_after_three_attempts_and_says_so() {
    let server = serve_card().await;
    Mock::given(method("POST"))
        .and(path("/rpc"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&server)
        .await;
    let pause = Arc::new(Recorder::default());
    let client = client(&server, &pause).await;

    let error = client.send("go").await.unwrap_err().to_string();

    assert!(error.contains("503"), "{error}");
    assert!(error.contains("3 attempts"), "{error}");
    assert_eq!(pause.waits().len(), 2);
    let requests = server.received_requests().await.unwrap();
    assert_eq!(
        requests
            .iter()
            .filter(|r| r.method.as_str() == "POST")
            .count(),
        3
    );
}

#[tokio::test]
async fn a_500_is_not_retried() {
    let server = serve_card().await;
    Mock::given(method("POST"))
        .and(path("/rpc"))
        .respond_with(ResponseTemplate::new(500).set_body_string("boom"))
        .mount(&server)
        .await;
    let pause = Arc::new(Recorder::default());
    let client = client(&server, &pause).await;

    let error = client.send("go").await.unwrap_err().to_string();

    assert!(error.contains("500"), "{error}");
    assert!(pause.waits().is_empty());
    let requests = server.received_requests().await.unwrap();
    assert_eq!(
        requests
            .iter()
            .filter(|r| r.method.as_str() == "POST")
            .count(),
        1
    );
}

#[tokio::test]
async fn a_jsonrpc_error_is_not_retried() {
    let server = serve_card().await;
    Mock::given(method("POST"))
        .and(path("/rpc"))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            json!({ "jsonrpc": "2.0", "id": 1, "error": { "code": -32603, "message": "no" } }),
        ))
        .mount(&server)
        .await;
    let pause = Arc::new(Recorder::default());
    let client = client(&server, &pause).await;

    assert!(client.send("go").await.is_err());
    assert!(pause.waits().is_empty());
}

#[tokio::test]
async fn retry_after_of_a_429_is_waited_for() {
    let server = serve_card().await;
    Mock::given(method("POST"))
        .and(path("/rpc"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "2"))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/rpc"))
        .respond_with(ResponseTemplate::new(200).set_body_json(completed()))
        .mount(&server)
        .await;
    let pause = Arc::new(Recorder::default());
    let client = client(&server, &pause).await;

    assert_eq!(client.send("go").await.unwrap(), "done");

    assert_eq!(pause.waits(), vec![Duration::from_secs(2)]);
}

#[tokio::test]
async fn a_retry_after_beyond_the_cap_ends_the_call_without_waiting() {
    let server = serve_card().await;
    Mock::given(method("POST"))
        .and(path("/rpc"))
        .respond_with(ResponseTemplate::new(503).insert_header("Retry-After", "30"))
        .mount(&server)
        .await;
    let pause = Arc::new(Recorder::default());
    let client = client(&server, &pause).await;

    let error = client.send("go").await.unwrap_err().to_string();

    assert!(error.contains("not retried"), "{error}");
    assert!(pause.waits().is_empty());
}

/// A server that sends the headers of a long answer and closes the connection in the body.
async fn cut_body_server(port_card: &MockServer) -> (u16, Arc<Mutex<u32>>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let hits = Arc::new(Mutex::new(0));
    let counter = Arc::clone(&hits);
    tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            *counter.lock().unwrap() += 1;
            let mut buffer = vec![0; 8192];
            let _ = socket.read(&mut buffer).await;
            let _ = socket
                .write_all(
                    b"HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 1000\r\n\r\n{\"jsonrpc\"",
                )
                .await;
            let _ = socket.shutdown().await;
        }
    });
    Mock::given(method("GET"))
        .and(path("/.well-known/agent-card.json"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(card(&format!("http://127.0.0.1:{port}/rpc"))),
        )
        .mount(port_card)
        .await;
    (port, hits)
}

#[tokio::test]
async fn a_body_cut_after_the_headers_is_not_retried_and_the_message_says_why() {
    let card_server = MockServer::start().await;
    let (_, hits) = cut_body_server(&card_server).await;
    let pause = Arc::new(Recorder::default());
    let client = client(&card_server, &pause).await;

    let error = client.send("go").await.unwrap_err().to_string();

    assert!(
        error.contains("closed the connection while answering"),
        "{error}"
    );
    assert!(error.contains("not retried"), "{error}");
    assert!(error.contains("may already have run"), "{error}");
    assert!(pause.waits().is_empty());
    assert_eq!(*hits.lock().unwrap(), 1);
}

#[tokio::test]
async fn the_streaming_call_is_retried_before_the_stream_starts() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/.well-known/agent-card.json"))
        .respond_with(ResponseTemplate::new(200).set_body_json({
            let mut card = card(&format!("{}/rpc", server.uri()));
            card["capabilities"] = json!({ "streaming": true });
            card
        }))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/rpc"))
        .respond_with(ResponseTemplate::new(503))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    let event = json!({ "jsonrpc": "2.0", "id": 1, "result": { "message": {
        "messageId": "m", "role": "ROLE_AGENT", "parts": [ { "text": "hi" } ] } } });
    Mock::given(method("POST"))
        .and(path("/rpc"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("content-type", "text/event-stream")
                .set_body_string(format!("data: {event}\n\n")),
        )
        .mount(&server)
        .await;
    let pause = Arc::new(Recorder::default());
    let client = client(&server, &pause).await;

    assert_eq!(client.send_streaming("go", |_| {}).await.unwrap(), "hi");
    assert_eq!(pause.waits().len(), 1);
}
