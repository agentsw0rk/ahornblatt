//! Port-forward through the Kubernetes API (ADR-0136 stage 3): a websocket to
//! `/api/v1/namespaces/<ns>/pods/<pod>/portforward?ports=<port>` with the subprotocol
//! `v4.channel.k8s.io`. Each port has a data channel (2n) and an error channel (2n+1); the first
//! frame the server sends on each channel carries the port (two bytes, little endian). kube-rs'
//! `Portforwarder` does the framing; this wraps it into one byte stream that needs no local port.

use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};

use k8s_openapi::api::core::v1::Pod;
use kube::Api;
use kube::api::Portforwarder;
use tokio::io::{AsyncRead, AsyncWrite, DuplexStream, ReadBuf};

use crate::Cluster;
use crate::cluster::K8sError;
use crate::error_text::with_causes;

type ErrorFuture = Pin<Box<dyn Future<Output = Option<String>> + Send>>;

/// One port of a pod as an `AsyncRead + AsyncWrite` stream.
pub struct ForwardedPort {
    stream: DuplexStream,
    error: Option<ErrorFuture>,
    _forwarder: Portforwarder,
}

impl ForwardedPort {
    /// Resolves with the message the pod's error channel carried (the port cannot be used any
    /// more), or `None` when that channel closed without one.
    pub async fn error(&mut self) -> Option<String> {
        match self.error.take() {
            Some(error) => error.await,
            None => None,
        }
    }
}

impl AsyncRead for ForwardedPort {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.stream).poll_read(cx, buf)
    }
}

impl AsyncWrite for ForwardedPort {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write(cx, data)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}

impl Cluster {
    /// Opens `port` of `pod` in `namespace` through the API server (what `kubectl port-forward`
    /// does, without a local listener).
    pub async fn port_forward(
        &self,
        namespace: &str,
        pod: &str,
        port: u16,
    ) -> Result<ForwardedPort, K8sError> {
        let pods: Api<Pod> = Api::namespaced(self.client().clone(), namespace);
        let mut forwarder = pods
            .portforward(pod, &[port])
            .await
            .map_err(|error| K8sError {
                status: None,
                message: format!(
                    "port-forward to {namespace}/{pod}:{port} failed: {}",
                    with_causes(&error)
                ),
            })?;
        let (stream, error) = (forwarder.take_stream(port), forwarder.take_error(port));
        let (Some(stream), Some(error)) = (stream, error) else {
            return Err(K8sError {
                status: None,
                message: format!(
                    "port-forward to {namespace}/{pod}:{port}: no stream for the port"
                ),
            });
        };
        Ok(ForwardedPort {
            stream,
            error: Some(Box::pin(error)),
            _forwarder: forwarder,
        })
    }
}
