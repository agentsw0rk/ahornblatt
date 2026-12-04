//! The guarded HTTP request (ADR-0135): scheme rules, allow list, resolve and pin, methods,
//! per-hop headers, body cap and timeout.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ahornblatt_tools::HostHeaders;
use futures_util::future::BoxFuture;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use reqwest::{Method, Url, redirect::Policy};

use crate::{Resolver, SystemResolver, host_matches, is_internal, listed};

/// Which hosts may be called with plain `http://`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum PlainHttp {
    /// None: https only.
    #[default]
    Never,
    /// Every allowed host (the `allow_http` of `fetch`).
    Any,
    /// `host` (any port) or `host:port` entries (the `insecure_http` of a grant).
    Hosts(Vec<String>),
}

/// What a guard allows.
#[derive(Debug, Clone)]
pub struct GuardConfig {
    /// Exact hosts or `*.domain`.
    pub allowed_hosts: Vec<String>,
    /// Plain http rules.
    pub http: PlainHttp,
    /// Headers added per host (set per hop, so never carried to another host).
    pub headers: Vec<HostHeaders>,
    /// Upper-case methods; `None`: every method.
    pub methods: Option<Vec<String>>,
    /// The body is cut after this many bytes.
    pub max_response_bytes: usize,
    /// Time limit of the whole request (all hops).
    pub timeout: Duration,
    /// At most this many redirects are followed.
    pub max_redirects: usize,
}

impl Default for GuardConfig {
    fn default() -> Self {
        Self {
            allowed_hosts: Vec::new(),
            http: PlainHttp::Never,
            headers: Vec::new(),
            methods: None,
            max_response_bytes: 1024 * 1024,
            timeout: Duration::from_secs(30),
            max_redirects: 5,
        }
    }
}

/// A request to guard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardRequest {
    /// HTTP method, any case.
    pub method: String,
    /// Absolute URL.
    pub url: String,
    /// Header pairs (duplicates allowed).
    pub headers: Vec<(String, String)>,
    /// Text body.
    pub body: Option<String>,
}

/// A response with the body read up to the limit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuardResponse {
    /// Status code.
    pub status: u16,
    /// Reason phrase of the status, if known.
    pub reason: String,
    /// Response headers without `Set-Cookie`.
    pub headers: Vec<(String, String)>,
    /// Body bytes, at most the limit.
    pub body: Vec<u8>,
    /// The body was cut at the limit.
    pub truncated: bool,
    /// Headers of the request that the config replaced (`header X set by the spec`).
    pub notes: Vec<String>,
}

/// Why a request did not complete. The texts never contain the URL or a header value.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GuardError {
    /// The rules forbid the request.
    #[error("{0}")]
    Refused(String),
    /// The request itself is malformed.
    #[error("{0}")]
    Invalid(String),
    /// Transport error.
    #[error("{0}")]
    Failed(String),
    /// The time limit passed.
    #[error("the request timed out")]
    TimedOut,
    /// More redirects than allowed.
    #[error("too many redirects (more than {0})")]
    TooManyRedirects(usize),
}

/// What a [`HopHook`] returns: the client builder and the headers to add, or a refusal text.
pub type HopOutcome = Result<(reqwest::ClientBuilder, Vec<(HeaderName, HeaderValue)>), String>;

/// What a hop can still change before it is sent: the identity of `fetch` (mTLS, JWT-SVID,
/// Txn-Token) is added here. An error text is a refusal.
pub trait HopHook: Send + Sync {
    /// Called for every hop with the host and scheme of the hop; returns the client builder and
    /// headers to add (marked sensitive by the guard).
    fn on_hop<'a>(
        &'a self,
        host: &'a str,
        scheme: &'a str,
        builder: reqwest::ClientBuilder,
    ) -> BoxFuture<'a, HopOutcome>;

    /// A refusal text for a transport error of a hop (`fetch`: a refused TLS handshake), or
    /// `None` for the guard's own text.
    fn explain(&self, _host: &str, _error: &reqwest::Error) -> Option<String> {
        None
    }
}

/// The guard.
#[derive(Clone)]
pub struct Guard {
    config: GuardConfig,
    resolver: Arc<dyn Resolver>,
    hook: Option<Arc<dyn HopHook>>,
}

impl Guard {
    /// A guard with the system resolver.
    pub fn new(config: GuardConfig) -> Self {
        Self {
            config,
            resolver: Arc::new(SystemResolver),
            hook: None,
        }
    }

    /// Adds a hook that runs on every hop (`fetch`'s workload identity).
    pub fn with_hook(mut self, hook: Arc<dyn HopHook>) -> Self {
        self.hook = Some(hook);
        self
    }

    /// Replaces the resolver (tests).
    pub fn with_resolver(mut self, resolver: Arc<dyn Resolver>) -> Self {
        self.resolver = resolver;
        self
    }

    /// Sends `request` under the rules; every redirect hop is checked again.
    pub async fn send(&self, request: GuardRequest) -> Result<GuardResponse, GuardError> {
        let started = Instant::now();
        let mut method = Method::from_bytes(request.method.to_ascii_uppercase().as_bytes())
            .map_err(|_| GuardError::Invalid("'method' is not an HTTP method".into()))?;
        if let Some(methods) = &self.config.methods
            && !methods
                .iter()
                .any(|m| m.eq_ignore_ascii_case(method.as_str()))
        {
            return Err(GuardError::Refused(format!(
                "refused: method {method} is not allowed (methods: {})",
                methods.join(", ")
            )));
        }
        let mut url = Url::parse(&request.url)
            .map_err(|error| GuardError::Invalid(format!("invalid URL: {error}")))?;
        let mut headers = HeaderMap::new();
        for (name, value) in &request.headers {
            headers.append(
                HeaderName::from_bytes(name.as_bytes())
                    .map_err(|_| GuardError::Invalid("a header name is not valid".into()))?,
                HeaderValue::from_str(value)
                    .map_err(|_| GuardError::Invalid("a header value is not valid".into()))?,
            );
        }
        let mut body = request.body;
        let mut notes = Vec::new();
        for _ in 0..=self.config.max_redirects {
            let (host, address) = self.check(&url).await?;
            let remaining = self.config.timeout.saturating_sub(started.elapsed());
            if remaining.is_zero() {
                return Err(GuardError::TimedOut);
            }
            let mut builder = reqwest::Client::builder()
                .redirect(Policy::none())
                .timeout(remaining)
                .resolve(&host, address);
            let mut hook_headers = Vec::new();
            if let Some(hook) = &self.hook {
                let (changed, extra) = hook
                    .on_hop(&host, url.scheme(), builder)
                    .await
                    .map_err(GuardError::Refused)?;
                builder = changed;
                hook_headers = extra;
            }
            let client = builder.build().map_err(|error| {
                GuardError::Failed(format!("request failed: {}", describe(error)))
            })?;
            let mut hop_headers = self.with_config_headers(&host, headers.clone(), &mut notes)?;
            for (name, mut value) in hook_headers {
                value.set_sensitive(true);
                hop_headers.insert(name, value);
            }
            let mut builder = client
                .request(method.clone(), url.clone())
                .headers(hop_headers);
            if let Some(body) = &body {
                builder = builder.body(body.clone());
            }
            let mut response = builder.send().await.map_err(|error| {
                match self
                    .hook
                    .as_ref()
                    .and_then(|hook| hook.explain(&host, &error))
                {
                    Some(text) => GuardError::Refused(text),
                    None => transport_error(error),
                }
            })?;
            let status = response.status();
            if status.is_redirection()
                && let Some(location) = response.headers().get(reqwest::header::LOCATION)
            {
                let location = location.to_str().map_err(|_| {
                    GuardError::Failed("the redirect has an unreadable Location".into())
                })?;
                let next = url.join(location).map_err(|error| {
                    GuardError::Failed(format!("invalid redirect target: {error}"))
                })?;
                if url.scheme() == "https" && next.scheme() == "http" {
                    return Err(GuardError::Refused(
                        "refused: redirect from https to http".into(),
                    ));
                }
                if next.host_str() != url.host_str()
                    || next.port_or_known_default() != url.port_or_known_default()
                {
                    // Like browsers: credentials of the caller stay with the host they were for.
                    for name in ["authorization", "cookie", "proxy-authorization"] {
                        headers.remove(name);
                    }
                }
                // As browsers do: 301/302/303 turn into GET without a body.
                if status.as_u16() != 307 && status.as_u16() != 308 {
                    method = Method::GET;
                    body = None;
                }
                url = next;
                continue;
            }
            let headers: Vec<(String, String)> = response
                .headers()
                .iter()
                .filter(|(name, _)| !matches!(name.as_str(), "set-cookie" | "set-cookie2"))
                .map(|(name, value)| {
                    (
                        name.as_str().to_owned(),
                        String::from_utf8_lossy(value.as_bytes()).into_owned(),
                    )
                })
                .collect();
            let mut bytes = Vec::new();
            let mut truncated = false;
            while let Some(chunk) = response.chunk().await.map_err(transport_error)? {
                bytes.extend_from_slice(&chunk);
                if bytes.len() > self.config.max_response_bytes {
                    bytes.truncate(self.config.max_response_bytes);
                    truncated = true;
                    break;
                }
            }
            return Ok(GuardResponse {
                status: status.as_u16(),
                reason: status.canonical_reason().unwrap_or("").to_owned(),
                headers,
                body: bytes,
                truncated,
                notes,
            });
        }
        Err(GuardError::TooManyRedirects(self.config.max_redirects))
    }

    /// Whether plain http is allowed for `host:port`.
    fn plain_http_allowed(&self, host: &str, port: u16) -> bool {
        match &self.config.http {
            PlainHttp::Never => false,
            PlainHttp::Any => true,
            PlainHttp::Hosts(entries) => entries.iter().any(|entry| {
                let entry = entry.trim().to_ascii_lowercase();
                match entry.rsplit_once(':') {
                    Some((entry_host, entry_port))
                        if !entry_host.contains(':') || entry_host.starts_with('[') =>
                    {
                        entry_host.trim_matches(['[', ']']) == host
                            && entry_port.parse() == Ok(port)
                    }
                    _ => entry.trim_matches(['[', ']']) == host,
                }
            }),
        }
    }

    /// Checks scheme and host of `url` and returns the host and the address to connect to.
    async fn check(&self, url: &Url) -> Result<(String, SocketAddr), GuardError> {
        let host = url
            .host_str()
            .ok_or_else(|| GuardError::Refused("refused: the URL has no host".into()))?
            .trim_matches(['[', ']'])
            .to_ascii_lowercase();
        let port = url.port_or_known_default().unwrap_or(443);
        match url.scheme() {
            "https" => {}
            "http" if self.plain_http_allowed(&host, port) => {}
            "http" => {
                return Err(GuardError::Refused(
                    "refused: only https:// URLs may be called for this host (plain http is not allowed)"
                        .into(),
                ));
            }
            other => {
                return Err(GuardError::Refused(format!(
                    "refused: scheme '{other}' is not supported"
                )));
            }
        }
        let exact = listed(&self.config.allowed_hosts, &host).ok_or_else(|| {
            GuardError::Refused(format!(
                "refused: host '{host}' is not in allowed_hosts ({})",
                self.config.allowed_hosts.join(", ")
            ))
        })?;
        let addresses =
            match host.parse::<IpAddr>() {
                Ok(ip) => vec![ip],
                Err(_) => self.resolver.resolve(&host).await.map_err(|error| {
                    GuardError::Failed(format!("cannot resolve '{host}': {error}"))
                })?,
            };
        let address = addresses
            .iter()
            .copied()
            .find(|ip| exact || !is_internal(*ip))
            .ok_or_else(|| {
                if addresses.is_empty() {
                    GuardError::Failed(format!("cannot resolve '{host}': no address"))
                } else {
                    GuardError::Refused(format!(
                        "refused: '{host}' resolves to a private, loopback or link-local address; \
                         list the host exactly in allowed_hosts to allow it"
                    ))
                }
            })?;
        Ok((host, SocketAddr::new(address, port)))
    }

    /// `headers` with the configured headers for `host` applied (they win); the names of the
    /// replaced headers are added to `notes`.
    fn with_config_headers(
        &self,
        host: &str,
        mut headers: HeaderMap,
        notes: &mut Vec<String>,
    ) -> Result<HeaderMap, GuardError> {
        for entry in self
            .config
            .headers
            .iter()
            .filter(|entry| host_matches(&entry.pattern, host))
        {
            for (name, value) in &entry.headers {
                let (Ok(name), Ok(mut value)) = (
                    HeaderName::from_bytes(name.as_bytes()),
                    HeaderValue::from_str(value),
                ) else {
                    return Err(GuardError::Invalid(format!(
                        "a header the spec sets for '{host}' is not valid"
                    )));
                };
                value.set_sensitive(true);
                if headers.contains_key(&name) {
                    let note = format!("note: header {name} set by the spec");
                    if !notes.contains(&note) {
                        notes.push(note);
                    }
                    headers.remove(&name);
                }
                headers.append(name, value);
            }
        }
        Ok(headers)
    }
}

fn transport_error(error: reqwest::Error) -> GuardError {
    if error.is_timeout() {
        GuardError::TimedOut
    } else {
        GuardError::Failed(format!("request failed: {}", describe(error)))
    }
}

/// The error with its causes, without the URL (it may carry secrets).
fn describe(error: reqwest::Error) -> String {
    let error = error.without_url();
    let mut text = error.to_string();
    let mut source = std::error::Error::source(&error);
    while let Some(cause) = source {
        text.push_str(&format!(": {cause}"));
        source = cause.source();
    }
    text
}
