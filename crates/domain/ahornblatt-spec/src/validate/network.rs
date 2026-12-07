//! Network grants of tools and self-made tools (ADR-0135): `tools[].network` and
//! `self_tools.network`. Pure checks of the grant's shape; the policy bound and the environment
//! are checked where they are known (host, CLI).

use ahornblatt_spec_model::NetworkGrantSpec;

use super::builtin_tools::{is_header_name, is_invalid_host, patterns_overlap};
use super::sections::{check_spiffe, is_env_name};
use super::{Rules, ValidationError, ValidationErrorKind, escape_pointer_token};

/// The HTTP methods a grant can allow.
pub const HTTP_METHODS: [&str; 6] = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD"];

impl Rules<'_> {
    /// The grants of all tools (`/tools/<i>/network`).
    pub(super) fn check_tool_grants(&self, errors: &mut Vec<ValidationError>) {
        for (index, tool) in self.tools.iter().enumerate() {
            if let Some(grant) = &tool.network {
                check_grant(&format!("/tools/{index}/network"), grant, errors);
            }
        }
    }

    /// The grant of the self-made tools (`/self_tools/network`).
    pub(super) fn check_self_tools_grant(&self, errors: &mut Vec<ValidationError>) {
        if let Some(grant) = self.self_tools.as_ref().and_then(|s| s.network.as_ref()) {
            check_grant("/self_tools/network", grant, errors);
            if !grant.auth.is_empty() {
                errors.push(ValidationError {
                    path: "/self_tools/network/auth".into(),
                    kind: ValidationErrorKind::SelfToolsGrantAuth,
                });
            }
        }
    }
}

/// Header names the HTTP client sets itself; a grant cannot configure them.
fn is_forbidden_header(name: &str) -> bool {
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

/// Why the `${…}` placeholders of `value` are malformed: `${NAME}` or `${basic:USER:PASSWORD}`.
fn placeholder_problem(value: &str) -> Option<String> {
    let mut rest = value;
    while let Some(start) = rest.find("${") {
        let Some(end) = rest[start..].find('}') else {
            return Some("unterminated `${` in the header value".into());
        };
        let inner = &rest[start + 2..start + end];
        let names: Vec<&str> = match inner.strip_prefix("basic:") {
            Some(pair) => {
                let parts: Vec<&str> = pair.split(':').collect();
                if parts.len() != 2 {
                    return Some(
                        "`${basic:…}` needs two variable names: `${basic:USER:PASSWORD}`".into(),
                    );
                }
                parts
            }
            None => vec![inner],
        };
        if let Some(bad) = names.iter().find(|name| !is_env_name(name)) {
            return Some(format!("'{bad}' is not a variable name"));
        }
        rest = &rest[start + end + 1..];
    }
    None
}

/// `auth` per host of a grant (ADR-0141): the same rules as `builtin_tools.fetch.auth`, and it
/// excludes an `Authorization` header and plain `http://` for the same host.
fn check_grant_auth(base: &str, grant: &NetworkGrantSpec, errors: &mut Vec<ValidationError>) {
    let mut push = |path: String, kind| errors.push(ValidationError { path, kind });
    let mut specs = Vec::new();
    for (host, auth) in &grant.auth {
        let key = escape_pointer_token(host);
        let path = format!("{base}/auth/{key}");
        if !grant
            .allowed_hosts
            .iter()
            .any(|entry| entry.trim().eq_ignore_ascii_case(host.trim()))
        {
            push(
                path.clone(),
                ValidationErrorKind::AuthHostNotAllowed { host: host.clone() },
            );
        }
        for (name, _) in grant
            .headers
            .iter()
            .filter(|(pattern, _)| patterns_overlap(pattern, host))
            .flat_map(|(_, headers)| headers)
        {
            if name.eq_ignore_ascii_case("authorization") {
                push(
                    format!(
                        "{base}/headers/{}/{}",
                        escape_pointer_token(host),
                        escape_pointer_token(name)
                    ),
                    ValidationErrorKind::AuthorizationHeaderWithAuth { host: host.clone() },
                );
            }
        }
        if grant.insecure_http.iter().any(|entry| {
            let entry_host = entry.rsplit_once(':').map_or(entry.as_str(), |(h, _)| h);
            patterns_overlap(host, entry_host)
        }) {
            push(
                path.clone(),
                ValidationErrorKind::AuthWithInsecureHttp { host: host.clone() },
            );
        }
        specs.push((path, &auth.spiffe));
    }
    for (path, spiffe) in specs {
        check_spiffe(&path, spiffe, errors);
    }
}

/// Checks one grant; `base` is its JSON pointer.
pub(super) fn check_grant(base: &str, grant: &NetworkGrantSpec, errors: &mut Vec<ValidationError>) {
    check_grant_auth(base, grant, errors);
    let mut push = |path: String, kind| errors.push(ValidationError { path, kind });
    if grant.allowed_hosts.is_empty() {
        push(
            format!("{base}/allowed_hosts"),
            ValidationErrorKind::GrantWithoutHosts,
        );
    }
    for (index, host) in grant.allowed_hosts.iter().enumerate() {
        if is_invalid_host(host) {
            push(
                format!("{base}/allowed_hosts/{index}"),
                ValidationErrorKind::InvalidAllowedHost { host: host.clone() },
            );
        }
    }
    for (host, headers) in &grant.headers {
        let key = escape_pointer_token(host);
        if !grant
            .allowed_hosts
            .iter()
            .any(|entry| entry.trim().eq_ignore_ascii_case(host.trim()))
        {
            push(
                format!("{base}/headers/{key}"),
                ValidationErrorKind::HeadersHostNotAllowed { host: host.clone() },
            );
        }
        for (name, value) in headers {
            let path = format!("{base}/headers/{key}/{}", escape_pointer_token(name));
            if !is_header_name(name) {
                push(
                    path,
                    ValidationErrorKind::InvalidHeaderName { name: name.clone() },
                );
            } else if is_forbidden_header(name) {
                push(
                    path,
                    ValidationErrorKind::ForbiddenGrantHeader { name: name.clone() },
                );
            } else if let Some(reason) = placeholder_problem(value) {
                push(path, ValidationErrorKind::InvalidPlaceholder { reason });
            }
        }
    }
    for (index, entry) in grant.insecure_http.iter().enumerate() {
        let path = format!("{base}/insecure_http/{index}");
        let (host, port_ok) = match entry.rsplit_once(':') {
            Some((host, port)) if !host.contains(':') || host.starts_with('[') => {
                (host, port.parse::<u16>().is_ok_and(|port| port != 0))
            }
            _ => (entry.as_str(), true),
        };
        if entry.starts_with("*.") || is_invalid_host(host) || !port_ok {
            push(
                path,
                ValidationErrorKind::InvalidInsecureHttpEntry {
                    entry: entry.clone(),
                },
            );
        } else if !grant
            .allowed_hosts
            .iter()
            .any(|allowed| crate::host_matches(allowed, host))
        {
            push(
                path,
                ValidationErrorKind::InsecureHttpHostNotAllowed {
                    host: host.to_owned(),
                },
            );
        }
    }
    for (field, value, max) in [
        ("max_response_bytes", grant.max_response_bytes, 67_108_864),
        ("request_timeout_ms", grant.request_timeout_ms, 300_000),
    ] {
        if let Some(value) = value.filter(|value| !(1..=max).contains(value)) {
            push(
                format!("{base}/{field}"),
                ValidationErrorKind::NetworkLimitOutOfRange {
                    field: field.into(),
                    reason: format!("must be from 1 to {max}, not {value}"),
                },
            );
        }
    }
    for (index, method) in grant.methods.iter().enumerate() {
        if !HTTP_METHODS.contains(&method.as_str()) {
            push(
                format!("{base}/methods/{index}"),
                ValidationErrorKind::InvalidHttpMethod {
                    method: method.clone(),
                },
            );
        }
    }
}
