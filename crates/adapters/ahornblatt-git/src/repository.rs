//! The name of a repository that is the same whichever way its remote is written (ADR-0130,
//! ADR-0128 H12): `github.com/<owner>/<name>`.

/// `<host>/<path>` of a git remote: from `https://…`, `http://…`, `ssh://git@host[:port]/…` and
/// `git@host:path`; credentials, an ssh port, `.git` and surrounding `/` are dropped and the host is
/// lower case. `None` for what names no host (a local path, `owner/name` alone) or has no path.
pub fn normalized_repository(remote: &str) -> Option<String> {
    let remote = remote.trim();
    let (scheme, authority, path) = if let Some((scheme, rest)) = remote.split_once("://") {
        let (authority, path) = rest.split_once('/')?;
        (Some(scheme), authority, path)
    } else {
        let (user_host, path) = remote.split_once(':')?;
        if user_host.contains('/') {
            return None;
        }
        (None, user_host, path)
    };
    let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    // The port of an ssh remote is not the web host's.
    let host = match scheme {
        Some("http" | "https") => host,
        _ => host.split(':').next().unwrap_or(host),
    };
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path).trim_matches('/');
    (!host.is_empty() && !path.is_empty()).then(|| format!("{}/{path}", host.to_ascii_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_way_to_write_a_remote_gives_host_owner_name() {
        for remote in [
            "https://github.com/agentsw0rk/agents.git",
            "https://github.com/agentsw0rk/agents",
            "https://github.com/agentsw0rk/agents/",
            "https://x-access-token:secret@GitHub.com/agentsw0rk/agents.git",
            "git@github.com:agentsw0rk/agents.git",
            "ssh://git@github.com:22/agentsw0rk/agents.git",
            "ssh://git@github.com/agentsw0rk/agents",
        ] {
            assert_eq!(
                normalized_repository(remote).as_deref(),
                Some("github.com/agentsw0rk/agents"),
                "{remote}"
            );
        }
    }

    #[test]
    fn an_http_port_belongs_to_the_host_and_a_local_path_has_no_name() {
        assert_eq!(
            normalized_repository("http://localhost:3000/o/r.git").as_deref(),
            Some("localhost:3000/o/r")
        );
        assert_eq!(normalized_repository("/srv/git/agents.git"), None);
        assert_eq!(normalized_repository("owner/name"), None);
        assert_eq!(normalized_repository("https://github.com"), None);
    }
}
