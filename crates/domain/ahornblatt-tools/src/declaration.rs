//! What a tool package declares it needs from the host (ADR-0135 decision 2): the network hosts
//! and credentials of a tool. The declaration is part of the manifest, so the package signature
//! covers it (decision 7); the spec's grant is narrowed to it when the package is loaded.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use ahornblatt_spec_model::NetworkGrantSpec;

use crate::HTTP_METHODS;
use crate::policy::covers;

/// The network access a tool of a package needs: `"network": { "hosts": [...], ... }`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkDeclaration {
    /// Hosts the tool calls: an exact host or `*.domain`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hosts: Vec<String>,
    /// The hosts are the ones the spec's grant lists (ADR-0141 stage 4): no host list here, the
    /// grant is the review; it stays explicit hosts, bounded by the workspace policy.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hosts_from_grant: bool,
    /// Names of the environment variables (secrets) the tool's requests need; a grant has to
    /// provide them through its headers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub credentials: Vec<String>,
    /// HTTP methods the tool uses; empty means any.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub methods: Vec<String>,
    /// Hosts (`host` or `host:port`) the tool may call over plain http.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub insecure_http: Vec<String>,
    /// Header template per host, a suggestion for the grant (`${NAME}`, `${basic:A:B}`); the
    /// variables must be listed in `credentials`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, BTreeMap<String, String>>,
}

impl NetworkDeclaration {
    /// Why the declaration cannot be used, if it cannot.
    pub fn problem(&self) -> Option<String> {
        if self.hosts_from_grant {
            if !self.hosts.is_empty() {
                return Some("`hosts` and `hosts_from_grant` exclude each other".into());
            }
            if !self.headers.is_empty() {
                return Some(
                    "header templates need declared `hosts`; with `hosts_from_grant` the grant sets the headers".into(),
                );
            }
        } else if self.hosts.is_empty() {
            return Some("`network` needs at least one host (or `hosts_from_grant`: true)".into());
        }
        if let Some(host) = self.hosts.iter().find(|host| bad_host(host)) {
            return Some(format!("'{host}' is not a host name (exact or `*.domain`)"));
        }
        if let Some(name) = self.credentials.iter().find(|name| !is_env_name(name)) {
            return Some(format!("'{name}' is not a variable name"));
        }
        if let Some(method) = self
            .methods
            .iter()
            .find(|m| !HTTP_METHODS.contains(&m.as_str()))
        {
            return Some(format!(
                "method '{method}' is not one of {}",
                HTTP_METHODS.join(", ")
            ));
        }
        if let Some(entry) = self.insecure_http.iter().find(|entry| {
            let host = entry
                .rsplit_once(':')
                .map_or(entry.as_str(), |(host, _)| host);
            entry.starts_with("*.") || bad_host(host)
        }) {
            return Some(format!(
                "'{entry}' is not a host or host:port for insecure_http"
            ));
        }
        for (host, headers) in &self.headers {
            if !self.hosts.iter().any(|own| own.eq_ignore_ascii_case(host)) {
                return Some(format!("headers for '{host}', which is not in `hosts`"));
            }
            for value in headers.values() {
                if let Some(name) = header_variables(value)
                    .into_iter()
                    .find(|name| !self.credentials.contains(name))
                {
                    return Some(format!(
                        "a header template uses ${{{name}}}, which is not listed in `credentials`"
                    ));
                }
            }
        }
        None
    }
}

/// A grant narrowed to a declaration, with a note for everything that was cut off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Narrowed {
    /// What remains of the grant: only hosts, methods and plain-http entries the package declares.
    pub grant: NetworkGrantSpec,
    /// One sentence per cut, for a validation warning.
    pub notes: Vec<String>,
}

impl NetworkDeclaration {
    /// The grant limited to what this declaration needs (ADR-0135 decision 2): a host stays when
    /// the declaration covers it (a wildcard grant over an exact declared host is cut down to that
    /// host), methods are intersected with the declared ones (a declaration without methods
    /// allows any), `insecure_http` entries must be declared, headers stay for hosts that stay.
    /// The limits are not touched (the policy bounds them).
    pub fn narrow(&self, grant: &NetworkGrantSpec) -> Narrowed {
        let mut notes = Vec::new();
        let mut hosts: Vec<String> = Vec::new();
        for host in &grant.allowed_hosts {
            if self.hosts_from_grant {
                if !hosts.contains(host) {
                    hosts.push(host.clone());
                }
                continue;
            }
            let kept = self.hosts.iter().find_map(|declared| {
                if covers(declared, host) {
                    Some(host.clone())
                } else if covers(host, declared) {
                    Some(declared.clone())
                } else {
                    None
                }
            });
            match kept {
                Some(kept) => {
                    if kept != *host {
                        notes.push(format!("host '{host}' is wider than the declared '{kept}' and was narrowed to it"));
                    }
                    if !hosts.contains(&kept) {
                        hosts.push(kept);
                    }
                }
                None => notes.push(format!(
                    "host '{host}' is not declared by the package and was removed"
                )),
            }
        }
        let methods: Vec<String> = if self.methods.is_empty() {
            grant.methods.clone()
        } else if grant.methods.is_empty() {
            self.methods.clone()
        } else {
            grant
                .methods
                .iter()
                .filter(|method| {
                    let keep = self.methods.iter().any(|d| d.eq_ignore_ascii_case(method));
                    if !keep {
                        notes.push(format!(
                            "method '{method}' is not declared by the package and was removed"
                        ));
                    }
                    keep
                })
                .cloned()
                .collect()
        };
        let insecure_http: Vec<String> = grant
            .insecure_http
            .iter()
            .filter(|entry| {
                let keep = self.hosts_from_grant
                    || self.insecure_http.iter().any(|declared| {
                        declared.eq_ignore_ascii_case(entry)
                            || entry
                                .rsplit_once(':')
                                .is_some_and(|(host, _)| declared.eq_ignore_ascii_case(host))
                    });
                if !keep {
                    notes.push(format!(
                        "plain http to '{entry}' is not declared by the package and was removed"
                    ));
                }
                keep
            })
            .cloned()
            .collect();
        let headers = grant
            .headers
            .iter()
            .filter_map(|(host, values)| {
                if self.hosts_from_grant {
                    return Some((host.clone(), values.clone()));
                }
                let key = hosts.iter().find(|kept| {
                    kept.eq_ignore_ascii_case(host)
                        || grant.allowed_hosts.iter().zip(std::iter::repeat(())).any(
                            |(allowed, ())| {
                                allowed.eq_ignore_ascii_case(host) && covers(allowed, kept)
                            },
                        )
                });
                match key {
                    Some(kept) => Some((kept.clone(), values.clone())),
                    None => {
                        notes.push(format!("headers for '{host}' were removed with the host"));
                        None
                    }
                }
            })
            .collect();
        let auth = grant
            .auth
            .iter()
            .filter_map(|(host, auth)| {
                if self.hosts_from_grant {
                    return Some((host.clone(), auth.clone()));
                }
                let kept = hosts.iter().find(|kept| kept.eq_ignore_ascii_case(host));
                if kept.is_none() {
                    notes.push(format!("auth for '{host}' was removed with the host"));
                }
                Some((kept?.clone(), auth.clone()))
            })
            .collect();
        Narrowed {
            grant: NetworkGrantSpec {
                allowed_hosts: hosts,
                methods,
                headers,
                auth,
                insecure_http,
                max_response_bytes: grant.max_response_bytes,
                request_timeout_ms: grant.request_timeout_ms,
            },
            notes,
        }
    }

    /// The declared credentials that no header of `grant` uses.
    pub fn credentials_not_provided(&self, grant: &NetworkGrantSpec) -> Vec<String> {
        let used: Vec<String> = grant
            .headers
            .values()
            .flat_map(|headers| headers.values())
            .flat_map(|value| header_variables(value))
            .collect();
        self.credentials
            .iter()
            .filter(|name| !used.contains(name))
            .cloned()
            .collect()
    }
}

fn bad_host(host: &str) -> bool {
    let body = host.strip_prefix("*.").unwrap_or(host);
    body.is_empty() || body.contains(['/', ':', ' ', '@', '*'])
}

fn is_env_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// The variable names a header value uses: `${NAME}` and both of `${basic:USER:PASSWORD}`.
pub fn header_variables(value: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut rest = value;
    while let Some(start) = rest.find("${") {
        let Some(end) = rest[start..].find('}') else {
            break;
        };
        let inner = &rest[start + 2..start + end];
        match inner.strip_prefix("basic:") {
            Some(pair) => names.extend(pair.split(':').map(str::to_owned)),
            None => names.push(inner.to_owned()),
        }
        rest = &rest[start + end + 1..];
    }
    names
}

/// Whether the WebAssembly module `bytes` imports `ahornblatt::http_request` (tool ABI v2). A
/// module that cannot be parsed counts as not importing it; the sandbox refuses it anyway.
pub fn imports_http_request(bytes: &[u8]) -> bool {
    imports(bytes).is_some_and(|list| {
        list.iter()
            .any(|(module, name)| module == "ahornblatt" && name == "http_request")
    })
}

/// The (module, name) pairs of the import section.
fn imports(bytes: &[u8]) -> Option<Vec<(String, String)>> {
    let mut reader = Reader { bytes, at: 8 };
    if bytes.len() < 8 || &bytes[..4] != b"\0asm" {
        return None;
    }
    while reader.at < bytes.len() {
        let id = reader.byte()?;
        let size = reader.leb()? as usize;
        let end = reader.at.checked_add(size)?;
        if end > bytes.len() {
            return None;
        }
        if id == 2 {
            let mut list = Vec::new();
            for _ in 0..reader.leb()? {
                let module = reader.name()?;
                let name = reader.name()?;
                match reader.byte()? {
                    0 => {
                        reader.leb()?;
                    }
                    1 => {
                        reader.byte()?;
                        reader.limits()?;
                    }
                    2 => reader.limits()?,
                    3 => {
                        reader.byte()?;
                        reader.byte()?;
                    }
                    4 => {
                        reader.byte()?;
                        reader.leb()?;
                    }
                    _ => return None,
                }
                list.push((module, name));
            }
            return Some(list);
        }
        reader.at = end;
    }
    Some(Vec::new())
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn byte(&mut self) -> Option<u8> {
        let byte = *self.bytes.get(self.at)?;
        self.at += 1;
        Some(byte)
    }

    fn leb(&mut self) -> Option<u64> {
        let (mut value, mut shift) = (0u64, 0);
        loop {
            let byte = self.byte()?;
            value |= u64::from(byte & 0x7f).checked_shl(shift)?;
            if byte & 0x80 == 0 {
                return Some(value);
            }
            shift += 7;
        }
    }

    fn name(&mut self) -> Option<String> {
        let len = self.leb()? as usize;
        let end = self.at.checked_add(len)?;
        let text = std::str::from_utf8(self.bytes.get(self.at..end)?).ok()?;
        self.at = end;
        Some(text.to_owned())
    }

    fn limits(&mut self) -> Option<()> {
        let flags = self.byte()?;
        self.leb()?;
        if flags & 1 != 0 {
            self.leb()?;
        }
        Some(())
    }
}
