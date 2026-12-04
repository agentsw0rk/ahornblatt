//! Host matching and the address rules of the guard (ADR-0135, extracted from `fetch`).

use std::net::IpAddr;

use ahornblatt_http_guard::{host_matches, is_internal, listed};

fn ip(text: &str) -> IpAddr {
    text.parse().unwrap()
}

#[test]
fn an_exact_entry_matches_the_host_ignoring_case() {
    assert!(host_matches("API.Miro.com", "api.miro.com"));
    assert!(!host_matches("api.miro.com", "x.api.miro.com"));
}

#[test]
fn a_wildcard_entry_matches_subdomains_but_not_the_domain_itself() {
    assert!(host_matches("*.example.com", "a.example.com"));
    assert!(host_matches("*.example.com", "a.b.example.com"));
    assert!(!host_matches("*.example.com", "example.com"));
    assert!(!host_matches("*.example.com", "evilexample.com"));
}

#[test]
fn listed_tells_exact_from_wildcard_entries() {
    let allowed = vec!["api.miro.com".to_owned(), "*.example.com".to_owned()];
    assert_eq!(listed(&allowed, "api.miro.com"), Some(true));
    assert_eq!(listed(&allowed, "A.example.com"), Some(false));
    assert_eq!(listed(&allowed, "other.org"), None);
    // An exact entry wins over a wildcard that also matches.
    let both = vec!["*.example.com".to_owned(), "a.example.com".to_owned()];
    assert_eq!(listed(&both, "a.example.com"), Some(true));
}

#[test]
fn internal_addresses_are_recognised() {
    for internal in [
        "127.0.0.1",
        "10.1.2.3",
        "172.16.0.1",
        "192.168.1.1",
        "169.254.169.254",
        "0.0.0.0",
        "255.255.255.255",
        "100.64.0.1",
        "::1",
        "::",
        "fc00::1",
        "fe80::1",
        "::ffff:127.0.0.1",
        "::ffff:10.0.0.1",
    ] {
        assert!(is_internal(ip(internal)), "{internal}");
    }
    for public in ["8.8.8.8", "1.1.1.1", "100.128.0.1", "2606:4700::1111"] {
        assert!(!is_internal(ip(public)), "{public}");
    }
}

#[tokio::test]
async fn the_system_resolver_resolves_localhost_to_a_loopback_address() {
    use ahornblatt_http_guard::{Resolver, SystemResolver};
    let addresses = SystemResolver.resolve("localhost").await.unwrap();
    assert!(!addresses.is_empty() && addresses.iter().all(|a| a.is_loopback()));
}
