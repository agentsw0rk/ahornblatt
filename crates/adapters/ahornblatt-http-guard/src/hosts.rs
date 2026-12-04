//! Host matching and address classification.

use std::net::IpAddr;

/// Whether `host` (lower case) is matched by `pattern`: exactly, or `*.domain` for subdomains.
pub fn host_matches(pattern: &str, host: &str) -> bool {
    let pattern = pattern.trim().to_ascii_lowercase();
    let host = host.to_ascii_lowercase();
    match pattern.strip_prefix("*.") {
        Some(domain) => host.len() > domain.len() + 1 && host.ends_with(&format!(".{domain}")),
        None => pattern == host,
    }
}

/// Whether `host` is on the list of `allowed` entries: `Some(true)` for an exact entry,
/// `Some(false)` for a `*.domain` entry, `None` when it is not listed.
pub fn listed(allowed: &[String], host: &str) -> Option<bool> {
    let host = host.to_ascii_lowercase();
    let mut found = None;
    for entry in allowed {
        let entry = entry.trim().to_ascii_lowercase();
        if entry == host {
            return Some(true);
        }
        if host_matches(&entry, &host) {
            found = Some(false);
        }
    }
    found
}

/// `true` for addresses inside a network: loopback, private, link-local, unspecified, shared.
pub fn is_internal(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            ip.is_loopback()
                || ip.is_private()
                || ip.is_link_local()
                || ip.is_unspecified()
                || ip.is_broadcast()
                // Shared address space 100.64.0.0/10 (carrier-grade NAT).
                || (ip.octets()[0] == 100 && (ip.octets()[1] & 0xc0) == 64)
        }
        IpAddr::V6(ip) => {
            if let Some(mapped) = ip.to_ipv4_mapped() {
                return is_internal(IpAddr::V4(mapped));
            }
            ip.is_loopback()
                || ip.is_unspecified()
                // Unique local fc00::/7 and link-local fe80::/10.
                || (ip.segments()[0] & 0xfe00) == 0xfc00
                || (ip.segments()[0] & 0xffc0) == 0xfe80
        }
    }
}
