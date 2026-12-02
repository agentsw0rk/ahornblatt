//! After SIGTERM the service keeps accepting for `DRAIN_DELAY` (ADR-0133); Ctrl+C does not wait.
#![cfg(all(unix, feature = "service"))]

use std::time::{Duration, Instant};

use ahornblatt_server::service::{DRAIN_DELAY, shutdown_signal};

#[tokio::test]
async fn sigterm_starts_the_shutdown_only_after_the_drain_delay() {
    let shutdown = tokio::spawn(shutdown_signal());
    // Let the handler register.
    tokio::time::sleep(Duration::from_millis(200)).await;
    let sent = Instant::now();
    let status = std::process::Command::new("kill")
        .args(["-TERM", &std::process::id().to_string()])
        .status()
        .unwrap();
    assert!(status.success());

    tokio::time::sleep(Duration::from_millis(800)).await;
    assert!(
        !shutdown.is_finished(),
        "the shutdown must wait for the endpoint removal"
    );
    tokio::time::timeout(DRAIN_DELAY + Duration::from_secs(2), shutdown)
        .await
        .expect("the shutdown starts after the delay")
        .unwrap();
    assert!(sent.elapsed() >= DRAIN_DELAY - Duration::from_millis(100));
}
