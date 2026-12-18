//! The identity service as seen by an agent's deployment (ADR-0111, ADR-0144 D7): the URL of the
//! service and its place in an egress policy.

use ahornblatt_egress::{Destination, Phase};

/// `(scheme, host, port)` of an `http(s)://` URL; the port defaults to the scheme's.
pub fn url_parts(url: &str) -> Option<(String, String, u16)> {
    let (scheme, rest) = url.split_once("://")?;
    let default = match scheme {
        "http" => 80,
        "https" => 443,
        _ => return None,
    };
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.is_empty() || authority.contains(['@', ' ']) {
        return None;
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) if !host.ends_with(']') || port.parse::<u16>().is_ok() => {
            (host, port.parse::<u16>().ok()?)
        }
        _ => (authority, default),
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    (!host.is_empty()).then(|| (scheme.to_owned(), host.to_lowercase(), port))
}

/// The identity service as a destination of an agent's egress policy.
pub fn destination_of(url: &str) -> Option<Destination> {
    let (scheme, host, port) = url_parts(url)?;
    Some(Destination {
        scheme: Some(scheme),
        host: Some(host),
        port: Some(port),
        any_port: false,
        purpose: "the identity service (delegation)".to_owned(),
        pointer: "--identity".to_owned(),
        phase: Phase::Run,
        from_env: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_are_split_into_scheme_host_and_port() {
        assert_eq!(
            url_parts("https://entra.example.com/t/discovery/v2.0/keys"),
            Some(("https".into(), "entra.example.com".into(), 443))
        );
        assert_eq!(
            url_parts("http://openbao.openbao.svc:8200"),
            Some(("http".into(), "openbao.openbao.svc".into(), 8200))
        );
        assert_eq!(url_parts("ftp://x"), None);
        assert_eq!(url_parts("https://"), None);
    }
}
