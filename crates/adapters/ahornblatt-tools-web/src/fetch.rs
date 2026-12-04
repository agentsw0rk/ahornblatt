//! The `fetch` tool (ADR-0098): HTTP requests to hosts the spec names.
//!
//! The rules against requests into the own network (SSRF) live in `ahornblatt-http-guard`,
//! shared with the host import `ahornblatt::http_request` of tool ABI v2 (ADR-0135): the host
//! must be on the allow list (exact or `*.domain`), HTTPS is required unless `allow_http` is set,
//! the host name is resolved first and the connection goes to the checked address, addresses that
//! are private, loopback or link-local are refused unless the host is listed exactly, every
//! redirect is checked again and a redirect from https to http is refused. This module adds what
//! only `fetch` has: the workload identity per host and the text rendering.

use std::sync::Arc;

use ahornblatt_http_guard::{
    Guard, GuardConfig, GuardError, GuardRequest, GuardResponse, HopHook, HopOutcome, PlainHttp,
    host_matches,
};
pub use ahornblatt_http_guard::{Resolver, SystemResolver};
use ahornblatt_prompt::ToolDescriptor;
use ahornblatt_spiffe::ClientAuth;
pub use ahornblatt_tools::HostHeaders;
use ahornblatt_tools::{DynTool, ToolError};
use futures_util::future::BoxFuture;
use reqwest::header::{HeaderName, HeaderValue};
use serde_json::{Value, json};

/// Names of the fetch tool.
pub const FETCH_TOOLS: &[&str] = &["fetch"];

/// The body is cut off after this many bytes.
const MAX_BODY_BYTES: usize = 1024 * 1024;

/// Settings of the fetch tool (`builtin_tools.fetch`).
#[derive(Debug, Clone, Default)]
pub struct FetchConfig {
    /// Hosts that may be called: an exact host name or IP, or `*.domain` for all subdomains.
    pub allowed_hosts: Vec<String>,
    /// Also allow plain `http://` (default: HTTPS only).
    pub allow_http: bool,
    /// Workload identity per host (ADR-0110): `(host pattern, authentication)`; the first
    /// pattern that matches the host of a request decides. Such hosts are only called over
    /// `https://`, with mTLS (the server's SPIFFE ID is checked) or a fresh JWT-SVID as
    /// `Authorization: Bearer`. Hosts without an entry get no identity.
    pub auth: Vec<(String, Arc<ClientAuth>)>,
    /// Headers the host adds to requests to a matching host (`builtin_tools.fetch.headers`), in
    /// the order of the spec. They are added on every hop for the host of that hop only, so a
    /// redirect to another host does not carry them; the model never sees them.
    pub headers: Vec<HostHeaders>,
}

/// `fetch { url, method?, headers?, body? }` under `config`.
pub fn fetch_tool(config: FetchConfig) -> Arc<dyn DynTool> {
    fetch_tool_with(config, Arc::new(SystemResolver))
}

/// Like [`fetch_tool`] with its own [`Resolver`].
pub fn fetch_tool_with(config: FetchConfig, resolver: Arc<dyn Resolver>) -> Arc<dyn DynTool> {
    let guard = Guard::new(GuardConfig {
        allowed_hosts: config.allowed_hosts.clone(),
        http: if config.allow_http {
            PlainHttp::Any
        } else {
            PlainHttp::Never
        },
        headers: config.headers.clone(),
        methods: None,
        max_response_bytes: MAX_BODY_BYTES,
        ..GuardConfig::default()
    })
    .with_resolver(resolver)
    .with_hook(Arc::new(Identity {
        auth: config.auth.clone(),
    }));
    Arc::new(FetchTool { config, guard })
}

struct FetchTool {
    config: FetchConfig,
    guard: Guard,
}

/// The workload identity of `fetch` on every hop (ADR-0110, ADR-0111).
struct Identity {
    auth: Vec<(String, Arc<ClientAuth>)>,
}

impl Identity {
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

impl FetchTool {
    async fn run(&self, args: Value) -> Result<String, ToolError> {
        let invalid = |reason: &str| ToolError::InvalidArgs {
            tool: "fetch".to_owned(),
            reason: reason.to_owned(),
        };
        let url = args["url"]
            .as_str()
            .ok_or_else(|| invalid("missing field 'url' (text)"))?
            .to_owned();
        let method = args["method"]
            .as_str()
            .unwrap_or("GET")
            .to_ascii_uppercase();
        reqwest::Method::from_bytes(method.as_bytes())
            .map_err(|_| invalid("'method' is not an HTTP method"))?;
        let mut headers = Vec::new();
        if let Some(map) = args["headers"].as_object() {
            for (name, value) in map {
                let value = value
                    .as_str()
                    .ok_or_else(|| invalid("'headers' must map names to text"))?;
                HeaderName::from_bytes(name.as_bytes())
                    .map_err(|_| invalid("a header name is not valid"))?;
                HeaderValue::from_str(value).map_err(|_| invalid("a header value is not valid"))?;
                headers.push((name.clone(), value.to_owned()));
            }
        }
        let response = self
            .guard
            .send(GuardRequest {
                method,
                url,
                headers,
                body: args["body"].as_str().map(str::to_owned),
            })
            .await
            .map_err(|error| match error {
                GuardError::Invalid(text) if text.starts_with("invalid URL") => {
                    ToolError::Execution(text)
                }
                other => ToolError::Execution(other.to_string()),
            })?;
        Ok(render(response))
    }
}

/// Status line, a few headers and the body as text.
fn render(response: GuardResponse) -> String {
    let header = |name: &str| {
        response
            .headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.clone())
    };
    let (content_type, content_length) = (header("content-type"), header("content-length"));
    let mut text = String::from_utf8_lossy(&response.body).into_owned();
    if content_type
        .as_deref()
        .is_some_and(|kind| kind.to_ascii_lowercase().contains("html"))
    {
        text = html_to_text(&text);
    }
    let mut out = format!("HTTP {} {}", response.status, response.reason)
        .trim_end()
        .to_owned();
    if let Some(kind) = content_type {
        out.push_str(&format!("\ncontent-type: {kind}"));
    }
    if let Some(length) = content_length {
        out.push_str(&format!("\ncontent-length: {length}"));
    }
    out.push_str("\n\n");
    out.push_str(&text);
    if response.truncated {
        out.push_str("\n[truncated after 1 MiB]");
    }
    for note in &response.notes {
        out.push_str(&format!("\n\n{note}"));
    }
    out
}

/// HTML reduced to text: scripts, styles and comments dropped, tags removed, common entities
/// decoded, whitespace collapsed.
fn html_to_text(html: &str) -> String {
    let drop =
        regex::Regex::new(r"(?is)<script\b.*?</script\s*>|<style\b.*?</style\s*>|<!--.*?-->")
            .expect("valid regex");
    let block = regex::Regex::new(
        r"(?i)</?(p|div|br|li|ul|ol|h[1-6]|tr|table|section|article|header|footer)\b[^>]*>",
    )
    .expect("valid regex");
    let tags = regex::Regex::new(r"(?s)<[^>]*>").expect("valid regex");
    let without = drop.replace_all(html, " ");
    let broken = block.replace_all(&without, "\u{1}");
    let text = tags.replace_all(&broken, " ");
    let text = text
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&");
    text.split('\u{1}')
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

impl DynTool for FetchTool {
    fn name(&self) -> &str {
        "fetch"
    }

    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "fetch".to_owned(),
            description: format!(
                "Makes an HTTP request and returns the status line, a few headers and the body \
                 as text (HTML is reduced to its text; at most 1 MiB). Only these hosts may be \
                 called: {}.",
                self.config.allowed_hosts.join(", ")
            ),
            parameters: json!({
                "type": "object",
                "properties": {
                    "url": { "type": "string", "description": "The URL to fetch" },
                    "method": { "type": "string", "description": "HTTP method (default GET)" },
                    "headers": {
                        "type": "object",
                        "additionalProperties": { "type": "string" },
                        "description": "Request headers"
                    },
                    "body": { "type": "string", "description": "Request body" }
                },
                "required": ["url"]
            }),
        }
    }

    fn call_json(&self, args: Value) -> BoxFuture<'_, Result<String, ToolError>> {
        Box::pin(self.run(args))
    }
}
