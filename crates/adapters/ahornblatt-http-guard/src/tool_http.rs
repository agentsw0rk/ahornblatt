//! The port `ToolHttp` of tool ABI v2 on top of the guard (ADR-0135).

use std::sync::Arc;
use std::time::Duration;

use ahornblatt_tools::{GuestHttpRequest, GuestHttpResponse, NetworkGrant, ToolHttp};
use futures_util::future::BoxFuture;

use ahornblatt_spiffe::ClientAuth;

use crate::{Guard, GuardConfig, GuardRequest, Identity, PlainHttp, Resolver, SystemResolver};

/// Performs the requests of sandboxed tools: one guard per request, configured from the tool's
/// grant. Error texts go back to the tool and never contain a URL or a header value.
#[derive(Clone)]
pub struct GuardedToolHttp {
    resolver: Arc<dyn Resolver>,
}

impl Default for GuardedToolHttp {
    fn default() -> Self {
        Self::new()
    }
}

impl GuardedToolHttp {
    /// With the system resolver.
    pub fn new() -> Self {
        Self {
            resolver: Arc::new(SystemResolver),
        }
    }

    /// With another resolver (tests).
    pub fn with_resolver(mut self, resolver: Arc<dyn Resolver>) -> Self {
        self.resolver = resolver;
        self
    }
}

impl ToolHttp for GuardedToolHttp {
    fn send<'a>(
        &'a self,
        grant: &'a NetworkGrant,
        request: GuestHttpRequest,
        timeout: Duration,
    ) -> BoxFuture<'a, Result<GuestHttpResponse, String>> {
        Box::pin(async move {
            let guard = Guard::new(GuardConfig {
                allowed_hosts: grant.allowed_hosts.clone(),
                http: if grant.insecure_http.is_empty() {
                    PlainHttp::Never
                } else {
                    PlainHttp::Hosts(grant.insecure_http.clone())
                },
                headers: grant.headers.clone(),
                methods: (!grant.methods.is_empty()).then(|| grant.methods.clone()),
                max_response_bytes: usize::try_from(grant.max_response_bytes).unwrap_or(usize::MAX),
                timeout: grant.request_timeout.min(timeout),
                ..GuardConfig::default()
            })
            .with_resolver(self.resolver.clone());
            let identities: Vec<_> = grant
                .auth
                .iter()
                .filter_map(|(host, auth)| Some((host.clone(), auth.downcast::<ClientAuth>()?)))
                .collect();
            let guard = if identities.is_empty() {
                guard
            } else {
                guard.with_hook(Arc::new(Identity::new(identities)))
            };
            let response = guard
                .send(GuardRequest {
                    method: request.method,
                    url: request.url,
                    headers: request.headers,
                    body: request.body,
                })
                .await
                .map_err(|error| error.to_string())?;
            Ok(GuestHttpResponse {
                status: response.status,
                headers: response.headers,
                body: response.body,
                truncated: response.truncated,
            })
        })
    }
}
