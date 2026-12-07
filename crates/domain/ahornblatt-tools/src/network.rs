//! Network access of sandboxed tools (ADR-0135): the pure types around the host import
//! `ahornblatt::http_request` – the resolved grant, the request and response a module exchanges
//! with the host, the port that performs a request, and the masking of secrets. No IO here.

use std::time::Duration;

use futures_util::future::BoxFuture;
use serde_json::{Value, json};

/// The HTTP methods a tool may use.
pub const HTTP_METHODS: [&str; 6] = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD"];

/// Headers for the hosts matching `pattern` (exact or `*.domain`). `Debug` hides the values.
#[derive(Clone, Default)]
pub struct HostHeaders {
    /// Exact host or `*.domain`.
    pub pattern: String,
    /// `(name, value)`; a header of the model or tool with the same name is replaced.
    pub headers: Vec<(String, String)>,
}

impl std::fmt::Debug for HostHeaders {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names: Vec<&str> = self.headers.iter().map(|(name, _)| name.as_str()).collect();
        f.debug_struct("HostHeaders")
            .field("pattern", &self.pattern)
            .field("headers", &names)
            .finish()
    }
}

/// The workload identity of one host of a grant (ADR-0141), built by the host from `auth.spiffe`.
/// The domain crate does not know the identity type; the adapter that sends the request
/// (`ahornblatt-http-guard`) takes it back out with [`GrantAuth::downcast`].
#[derive(Clone)]
pub struct GrantAuth(std::sync::Arc<dyn std::any::Any + Send + Sync>);

impl GrantAuth {
    /// Wraps an identity.
    pub fn new<T: std::any::Any + Send + Sync>(identity: std::sync::Arc<T>) -> Self {
        Self(identity)
    }

    /// The identity, when it is a `T`.
    pub fn downcast<T: std::any::Any + Send + Sync>(&self) -> Option<std::sync::Arc<T>> {
        std::sync::Arc::clone(&self.0).downcast().ok()
    }
}

impl std::fmt::Debug for GrantAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("GrantAuth(..)")
    }
}

/// A network grant with its header values resolved (real secrets): what one tool may call.
#[derive(Debug, Clone)]
pub struct NetworkGrant {
    /// Exact hosts or `*.domain`.
    pub allowed_hosts: Vec<String>,
    /// Upper-case methods; empty = all six.
    pub methods: Vec<String>,
    /// `host` (any port) or `host:port` entries that may use plain `http://`.
    pub insecure_http: Vec<String>,
    /// Headers the host adds per host.
    pub headers: Vec<HostHeaders>,
    /// Workload identity per host pattern (`auth.spiffe`, ADR-0141); the first pattern that
    /// matches the host of a hop decides.
    pub auth: Vec<(String, GrantAuth)>,
    /// Secrets besides the header values that must never reach a tool (the raw parts of a
    /// `${basic:…}` credential).
    pub extra_secrets: Vec<String>,
    /// Largest response body; a longer one is cut and marked truncated.
    pub max_response_bytes: u64,
    /// Time limit per request.
    pub request_timeout: Duration,
}

impl Default for NetworkGrant {
    fn default() -> Self {
        Self {
            allowed_hosts: Vec::new(),
            methods: Vec::new(),
            insecure_http: Vec::new(),
            headers: Vec::new(),
            auth: Vec::new(),
            extra_secrets: Vec::new(),
            max_response_bytes: 1_048_576,
            request_timeout: Duration::from_secs(30),
        }
    }
}

impl NetworkGrant {
    /// The masker for every secret of this grant: each header value, its part after the scheme
    /// word (`Bearer <token>`) and the extra secrets.
    pub fn masker(&self) -> Masker {
        let mut secrets = self.extra_secrets.clone();
        for (_, value) in self.headers.iter().flat_map(|host| host.headers.iter()) {
            secrets.push(value.clone());
            if let Some((_, token)) = value.split_once(' ') {
                secrets.push(token.to_owned());
            }
        }
        Masker::new(secrets)
    }
}

/// Replaces secrets in text with `***`. Secrets shorter than 4 characters are ignored so that
/// ordinary text is not destroyed.
#[derive(Clone, Default)]
pub struct Masker {
    secrets: Vec<String>,
}

impl std::fmt::Debug for Masker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Masker({} secrets)", self.secrets.len())
    }
}

impl Masker {
    /// A masker for `secrets`.
    pub fn new(secrets: impl IntoIterator<Item = String>) -> Self {
        let mut secrets: Vec<String> = secrets
            .into_iter()
            .filter(|secret| secret.chars().count() >= 4)
            .collect();
        secrets.sort_by_key(|secret| std::cmp::Reverse(secret.len()));
        secrets.dedup();
        Self { secrets }
    }

    /// `text` with every secret replaced by `***` (longest first).
    pub fn mask(&self, text: &str) -> String {
        self.secrets.iter().fold(text.to_owned(), |text, secret| {
            text.replace(secret.as_str(), "***")
        })
    }
}

/// A request as the module writes it into its memory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuestHttpRequest {
    /// Upper-case method, default `GET`.
    pub method: String,
    /// Absolute URL.
    pub url: String,
    /// Header pairs (duplicates allowed).
    pub headers: Vec<(String, String)>,
    /// Text body.
    pub body: Option<String>,
}

impl GuestHttpRequest {
    /// Parses the request JSON of the module; the error text goes back to the module.
    pub fn from_json(text: &str) -> Result<Self, String> {
        let value: Value = serde_json::from_str(text)
            .map_err(|error| format!("the request is not valid JSON: {error}"))?;
        let url = value["url"]
            .as_str()
            .ok_or("the request has no 'url' string")?
            .to_owned();
        let method = match value.get("method") {
            None | Some(Value::Null) => "GET".to_owned(),
            Some(method) => method
                .as_str()
                .ok_or("'method' must be a string")?
                .to_ascii_uppercase(),
        };
        if !HTTP_METHODS.contains(&method.as_str()) {
            return Err(format!(
                "method '{method}' is not one of GET, POST, PUT, PATCH, DELETE, HEAD"
            ));
        }
        let mut headers = Vec::new();
        if let Some(list) = value.get("headers").filter(|v| !v.is_null()) {
            for pair in list.as_array().ok_or("'headers' must be a list of pairs")? {
                let (Some(name), Some(value)) = (pair[0].as_str(), pair[1].as_str()) else {
                    return Err("'headers' must be a list of [name, value] string pairs".into());
                };
                if is_refused_header(name) {
                    return Err(format!("header '{name}' cannot be set by a tool"));
                }
                headers.push((name.to_owned(), value.to_owned()));
            }
        }
        let body = match value.get("body") {
            None | Some(Value::Null) => None,
            Some(body) => Some(body.as_str().ok_or("'body' must be a string")?.to_owned()),
        };
        Ok(Self {
            method,
            url,
            headers,
            body,
        })
    }
}

/// Header names the HTTP client sets itself.
fn is_refused_header(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.starts_with("proxy-")
        || [
            "host",
            "content-length",
            "transfer-encoding",
            "connection",
            "upgrade",
            "te",
            "trailer",
            "keep-alive",
        ]
        .contains(&name.as_str())
}

/// A response as the host hands it back (before masking and encoding for the module).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuestHttpResponse {
    /// Status code.
    pub status: u16,
    /// Response headers without `Set-Cookie`.
    pub headers: Vec<(String, String)>,
    /// Body bytes, at most the grant's limit.
    pub body: Vec<u8>,
    /// The body was cut at the limit.
    pub truncated: bool,
}

impl GuestHttpResponse {
    /// The `{"ok": …}` JSON for the module: header values and a text body are masked; a body that
    /// is not UTF-8 is base64.
    pub fn to_json(&self, masker: &Masker) -> String {
        let headers: Vec<Value> = self
            .headers
            .iter()
            .map(|(name, value)| json!([name, masker.mask(value)]))
            .collect();
        let (body, base64) = match std::str::from_utf8(&self.body) {
            Ok(text) => (masker.mask(text), false),
            Err(_) => (base64_encode(&self.body), true),
        };
        json!({ "ok": {
            "status": self.status,
            "headers": headers,
            "body": body,
            "base64": base64,
            "truncated": self.truncated,
        } })
        .to_string()
    }
}

/// Standard base64 with padding (the domain takes no base64 dependency, ADR-0016).
fn base64_encode(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for (index, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            if index <= chunk.len() {
                out.push(char::from(ALPHABET[((n >> shift) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The `{"err": …}` JSON for the module, with the text masked.
pub fn error_json(text: &str, masker: &Masker) -> String {
    json!({ "err": masker.mask(text) }).to_string()
}

/// Port: performs one HTTP request of a tool under its grant (ADR-0135).
pub trait ToolHttp: Send + Sync {
    /// One request under `grant`; `timeout` is what is left of the tool's time (at most the
    /// grant's `request_timeout`). The error is the text for the tool and never contains a
    /// header value.
    fn send<'a>(
        &'a self,
        grant: &'a NetworkGrant,
        request: GuestHttpRequest,
        timeout: Duration,
    ) -> BoxFuture<'a, Result<GuestHttpResponse, String>>;
}
