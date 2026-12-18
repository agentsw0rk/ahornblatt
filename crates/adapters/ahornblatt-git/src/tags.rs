//! The tags of a remote repository without fetching anything (ADR-0141 stage 3: the version tags of
//! a git tool catalog).

use crate::fetch::GitError;

/// The names of the tags of `url`, sorted (annotated tags once, not as `^{}`). `token` is sent only
/// to the origin of `url`; the error never contains it. Blocking: call it from `spawn_blocking`.
pub fn list_tags(url: &str, token: Option<&str>) -> Result<Vec<String>, GitError> {
    crate::init_libgit2();
    crate::transport::register();
    let mask = |text: String| match token {
        Some(token) if !token.is_empty() => text.replace(token, "***"),
        _ => text,
    };
    let message_of = |error: git2::Error| mask(error.message().to_owned());
    let settings = crate::transport::Settings {
        token: token.map(str::to_owned),
        origin: crate::transport::origin_of(url),
        timeout: std::time::Duration::from_secs(120),
        auth: None,
        bearer: None,
    };
    crate::transport::with_settings(settings, || {
        let mut remote = git2::Remote::create_detached(url).map_err(message_of)?;
        let connection = remote
            .connect_auth(git2::Direction::Fetch, None, None)
            .map_err(message_of)?;
        let mut tags: Vec<String> = connection
            .list()
            .map_err(message_of)?
            .iter()
            .filter_map(|head| head.name().strip_prefix("refs/tags/"))
            .filter(|name| !name.ends_with("^{}"))
            .map(str::to_owned)
            .collect();
        tags.sort();
        tags.dedup();
        Ok(tags)
    })
    .map_err(GitError)
}
