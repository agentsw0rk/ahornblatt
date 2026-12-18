//! `list_tags` against the in-process test server.

use std::collections::BTreeMap;

use ahornblatt_git::list_tags;
use ahornblatt_git::testing::{TestGitServer, commit_files, tag};

#[tokio::test]
async fn the_tags_of_a_repository_are_listed_with_the_token_only_when_it_is_right() {
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("tags-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    let files: BTreeMap<String, Vec<u8>> = [("a/x".to_owned(), b"x".to_vec())].into();
    let commit = commit_files(&path, "main", "one", &files);
    tag(&path, "atlassian-v0.1.0", commit, true);
    tag(&path, "fetch-v1.0.0", commit, false);
    let server = TestGitServer::start(&path, Some("secret")).await;
    let url = server.url("repo");

    let (denied, listed) = {
        let (a, b) = (url.clone(), url.clone());
        tokio::task::spawn_blocking(move || (list_tags(&a, None), list_tags(&b, Some("secret"))))
            .await
            .unwrap()
    };

    assert!(denied.unwrap_err().to_string().contains("401"));
    assert_eq!(listed.unwrap(), ["atlassian-v0.1.0", "fetch-v1.0.0"]);
}
