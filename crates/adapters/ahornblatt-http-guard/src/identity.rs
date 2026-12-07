//! The workload identity of a hop (ADR-0110, ADR-0141).

use std::sync::Arc;

use ahornblatt_spiffe::ClientAuth;
use futures_util::future::BoxFuture;
use reqwest::header::{HeaderName, HeaderValue};

use crate::{HopHook, HopOutcome, host_matches};

/// The workload identity on every hop (ADR-0110, ADR-0111): the hook of `fetch` and of tools with
/// `network.auth` (ADR-0141). The first pattern that matches the host of a hop decides; hosts
/// without an entry get no identity.
pub struct Identity {
    auth: Vec<(String, Arc<ClientAuth>)>,
}

impl Identity {
    /// A hook for `(host pattern, authentication)` entries.
    pub fn new(auth: Vec<(String, Arc<ClientAuth>)>) -> Self {
        Self { auth }
    }

    /// The authentication of the first entry that matches `host`.
    fn auth_for(&self, host: &str) -> Option<&Arc<ClientAuth>> {
        self.auth
            .iter()
            .find(|(pattern, _)| host_matches(pattern, host))
            .map(|(_, auth)| auth)
    }
}

impl HopHook for Identity {
    fn on_hop<'a>(
        &'a self,
        host: &'a str,
        scheme: &'a str,
        builder: reqwest::ClientBuilder,
    ) -> BoxFuture<'a, HopOutcome> {
        Box::pin(async move {
            let Some(auth) = self.auth_for(host) else {
                return Ok((builder, Vec::new()));
            };
            // Never a silent fall back to plain HTTP: the identity needs TLS.
            if scheme != "https" {
                return Err(format!(
                    "refused: '{host}' needs a workload identity (`auth`), which only works \
                     over https:// (not {scheme})"
                ));
            }
            let mut builder = builder;
            if let Some(tls) = auth
                .tls_config()
                .map_err(|error| format!("workload identity for '{host}': {error}"))?
            {
                builder = builder.use_preconfigured_tls(tls);
            }
            let mut headers = Vec::new();
            let bearer = auth
                .bearer()
                .await
                .map_err(|error| format!("workload identity for '{host}': {error}"))?;
            if let Some(token) = bearer {
                let value = HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| {
                    format!("workload identity for '{host}': the token is not a header value")
                })?;
                headers.push((reqwest::header::AUTHORIZATION, value));
            }
            // The person the run acts for (ADR-0111): only to hosts with a workload identity,
            // never to external ones.
            if let Some((name, token)) = ahornblatt_tools::delegation_header().await? {
                if let (Ok(name), Ok(value)) = (
                    HeaderName::from_bytes(name.as_bytes()),
                    HeaderValue::from_str(&token),
                ) {
                    headers.push((name, value));
                }
            }
            Ok((builder, headers))
        })
    }

    fn explain(&self, host: &str, error: &reqwest::Error) -> Option<String> {
        self.auth_for(host)?;
        let reason = ahornblatt_spiffe::tls_refusal(error)?;
        Some(format!(
            "TLS handshake with {host} failed: {reason}; the request was not sent"
        ))
    }
}
