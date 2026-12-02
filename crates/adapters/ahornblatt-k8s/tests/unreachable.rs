//! The message of a failed call names the cause (connection refused, DNS failure), not only
//! "client error (Connect)". Offline: a port that nothing listens on.

use ahornblatt_k8s::Cluster;

fn kubeconfig(server: &str) -> String {
    format!(
        "\
apiVersion: v1
kind: Config
current-context: c
clusters:
- name: k
  cluster: {{server: '{server}', insecure-skip-tls-verify: true}}
users:
- name: u
  user: {{token: not-a-real-token}}
contexts:
- name: c
  context: {{cluster: k, user: u}}
"
    )
}

async fn version_error(server: &str) -> String {
    let cluster = Cluster::connect_text(&kubeconfig(server), None)
        .await
        .unwrap();
    cluster.version().await.unwrap_err().message
}

#[tokio::test]
async fn a_refused_connection_says_so() {
    let port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let message = version_error(&format!("https://127.0.0.1:{port}")).await;
    assert!(message.contains("not reachable"), "{message}");
    assert!(message.to_lowercase().contains("refused"), "{message}");
}

#[tokio::test]
async fn an_unresolvable_name_says_so() {
    // `.invalid` never resolves (RFC 6761), with or without a network.
    let message = version_error("https://does-not-exist.invalid").await;
    println!("{message}");
    assert!(message.to_lowercase().contains("dns"), "{message}");
}
