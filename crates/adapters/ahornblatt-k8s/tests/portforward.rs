//! The port-forward through the Kubernetes API (ADR-0136 stage 3): a websocket with the subprotocol
//! `v4.channel.k8s.io`; each port has a data channel (2n) and an error channel (2n+1), and the
//! first frame the server sends on each carries the port (two bytes, little endian).
//! A local websocket server plays the API server.

use std::sync::{Arc, Mutex};

use ahornblatt_k8s::Cluster;
use futures_util::{SinkExt, StreamExt};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio_tungstenite::accept_hdr_async;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};

/// What the fake API server saw of the upgrade.
#[derive(Default, Debug, Clone)]
struct Seen {
    uri: String,
    protocols: String,
}

#[derive(Clone, Copy)]
enum Behaviour {
    /// Echo the data upper-cased on channel 0.
    Echo,
    /// Report an error on the error channel of the port and close.
    ErrorChannel,
    /// Answer the upgrade with 404.
    NotFound,
}

// The callback's `Result<Response, ErrorResponse>` is the shape tungstenite asks for.
#[allow(clippy::result_large_err)]
async fn api_server(behaviour: Behaviour) -> (String, Arc<Mutex<Seen>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let seen = Arc::new(Mutex::new(Seen::default()));
    let record = Arc::clone(&seen);
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let record = Arc::clone(&record);
            tokio::spawn(async move {
                let callback = |request: &Request,
                                mut response: Response|
                 -> Result<Response, ErrorResponse> {
                    let mut seen = record.lock().unwrap();
                    seen.uri = request.uri().to_string();
                    seen.protocols = request
                        .headers()
                        .get("sec-websocket-protocol")
                        .and_then(|value| value.to_str().ok())
                        .unwrap_or("")
                        .to_owned();
                    if matches!(behaviour, Behaviour::NotFound) {
                        let mut refusal = ErrorResponse::new(Some("pod not found".to_owned()));
                        *refusal.status_mut() =
                            tokio_tungstenite::tungstenite::http::StatusCode::NOT_FOUND;
                        return Err(refusal);
                    }
                    response.headers_mut().insert(
                        "sec-websocket-protocol",
                        "v4.channel.k8s.io".parse().unwrap(),
                    );
                    Ok(response)
                };
                let Ok(mut socket) = accept_hdr_async(stream, callback).await else {
                    return;
                };
                // The port frames: [channel, port low, port high] on the data and the error channel.
                let port = 8080_u16.to_le_bytes();
                socket
                    .send(Message::binary(vec![0, port[0], port[1]]))
                    .await
                    .unwrap();
                socket
                    .send(Message::binary(vec![1, port[0], port[1]]))
                    .await
                    .unwrap();
                if matches!(behaviour, Behaviour::ErrorChannel) {
                    let mut frame = vec![1];
                    frame.extend_from_slice(b"connection refused");
                    socket.send(Message::binary(frame)).await.unwrap();
                    // Stay until the client has what it needs.
                    while socket.next().await.is_some() {}
                    return;
                }
                while let Some(Ok(message)) = socket.next().await {
                    if let Message::Binary(bytes) = message
                        && bytes.first() == Some(&0)
                    {
                        let mut reply = vec![0];
                        reply.extend(bytes[1..].iter().map(u8::to_ascii_uppercase));
                        socket.send(Message::binary(reply)).await.unwrap();
                    }
                }
            });
        }
    });
    (format!("http://{address}"), seen)
}

async fn cluster(server: &str) -> Cluster {
    let kubeconfig = format!(
        "apiVersion: v1\nkind: Config\ncurrent-context: t\nclusters:\n- name: t\n  cluster: {{server: '{server}'}}\nusers:\n- name: u\n  user: {{}}\ncontexts:\n- name: t\n  context: {{cluster: t, user: u}}\n"
    );
    Cluster::connect_text(&kubeconfig, None).await.unwrap()
}

#[tokio::test]
async fn bytes_go_through_the_data_channel_of_the_port() {
    let (server, seen) = api_server(Behaviour::Echo).await;
    let cluster = cluster(&server).await;

    let mut port = cluster
        .port_forward("agents", "bot-x1", 8080)
        .await
        .unwrap();
    port.write_all(b"hello pod").await.unwrap();
    let mut answer = [0_u8; 9];
    port.read_exact(&mut answer).await.unwrap();

    assert_eq!(&answer, b"HELLO POD");
    let seen = seen.lock().unwrap().clone();
    assert!(
        seen.uri
            .starts_with("/api/v1/namespaces/agents/pods/bot-x1/portforward"),
        "{seen:?}"
    );
    assert!(seen.uri.contains("ports=8080"), "{seen:?}");
    assert!(seen.protocols.contains("v4.channel.k8s.io"), "{seen:?}");
}

#[tokio::test]
async fn a_message_on_the_error_channel_is_reported() {
    let (server, _) = api_server(Behaviour::ErrorChannel).await;
    let cluster = cluster(&server).await;

    let mut port = cluster
        .port_forward("agents", "bot-x1", 8080)
        .await
        .unwrap();

    assert_eq!(port.error().await.as_deref(), Some("connection refused"));
}

#[tokio::test]
async fn a_refused_upgrade_is_an_error() {
    let (server, _) = api_server(Behaviour::NotFound).await;
    let cluster = cluster(&server).await;

    let error = cluster
        .port_forward("agents", "nobody", 8080)
        .await
        .map(|_| ())
        .unwrap_err();

    assert!(!error.message.is_empty());
}
