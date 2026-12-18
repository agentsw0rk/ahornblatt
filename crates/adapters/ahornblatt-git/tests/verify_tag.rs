//! `verify_tag` (ADR-0142 stage 4): only a signed annotated tag counts, never a signed commit;
//! the signer is picked by the key's name; the signed message comes back.

use std::collections::BTreeMap;

use ahornblatt_git::testing::{
    TestGitServer, TestSigner, commit_files, commit_files_signed, tag, tag_signed_with_message,
};
use ahornblatt_git::{
    AllowedSigners, FetchRequest, SignatureError, SignedObjects, Wanted, fetch_files, verify_tag,
};

fn directory(name: &str) -> std::path::PathBuf {
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("verify-tag-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn files() -> BTreeMap<String, Vec<u8>> {
    BTreeMap::from([("a.txt".to_owned(), b"A".to_vec())])
}

async fn fetched(path: &std::path::Path, tag: &str) -> (String, SignedObjects) {
    let server = TestGitServer::start(path, None).await;
    let request = FetchRequest::new(server.url("r"), Wanted::Tag(tag.to_owned()));
    let fetched = tokio::task::spawn_blocking(move || fetch_files(&request, None, &|_| false))
        .await
        .unwrap()
        .unwrap();
    (fetched.commit, fetched.objects)
}

fn named(signer: &TestSigner, name: &str) -> AllowedSigners {
    AllowedSigners::parse(&signer.allowed_signers(name, None)).unwrap()
}

#[tokio::test]
async fn a_signed_tag_of_a_named_key_verifies_and_returns_its_message() {
    let path = directory("ok");
    let signer = TestSigner::new();
    let commit = commit_files(&path, "main", "one", &files());
    tag_signed_with_message(&path, "p-v1.0.0", commit, &signer, "release\nline two");
    let (id, objects) = fetched(&path, "p-v1.0.0").await;
    let all = named(&signer, "owner-tags");
    let signers = all.named(&["owner-tags".to_owned()]);
    let verified = verify_tag(&objects, &id, "p-v1.0.0", &signers).unwrap();
    assert_eq!(verified.verified.fingerprint, signer.fingerprint());
    assert!(verified.message.starts_with("release\nline two"));
}

#[tokio::test]
async fn a_key_under_another_name_is_not_a_signer() {
    let path = directory("name");
    let signer = TestSigner::new();
    let commit = commit_files(&path, "main", "one", &files());
    tag_signed_with_message(&path, "p-v1.0.0", commit, &signer, "m");
    let (id, objects) = fetched(&path, "p-v1.0.0").await;
    let signers = named(&signer, "somebody-else").named(&["owner-tags".to_owned()]);
    assert!(signers.is_empty());
    let error = verify_tag(&objects, &id, "p-v1.0.0", &signers).unwrap_err();
    assert!(matches!(error, SignatureError::Invalid(_)), "{error}");
}

#[tokio::test]
async fn a_lightweight_or_unsigned_tag_is_refused_even_on_a_signed_commit() {
    let path = directory("light");
    let signer = TestSigner::new();
    let commit = commit_files_signed(&path, "main", "one", &files(), &signer);
    tag(&path, "lw-v1.0.0", commit, false);
    tag(&path, "an-v1.0.0", commit, true);
    let signers = named(&signer, "k").named(&["k".to_owned()]);
    for name in ["lw-v1.0.0", "an-v1.0.0"] {
        let (id, objects) = fetched(&path, name).await;
        assert_eq!(
            verify_tag(&objects, &id, name, &signers).unwrap_err(),
            SignatureError::Unsigned,
            "{name}"
        );
    }
}

#[tokio::test]
async fn a_tag_signed_by_an_unknown_key_is_invalid() {
    let path = directory("unknown");
    let known = TestSigner::new();
    let stranger = TestSigner::new();
    let commit = commit_files(&path, "main", "one", &files());
    tag_signed_with_message(&path, "p-v1.0.0", commit, &stranger, "m");
    let (id, objects) = fetched(&path, "p-v1.0.0").await;
    let signers = named(&known, "k").named(&["k".to_owned()]);
    let error = verify_tag(&objects, &id, "p-v1.0.0", &signers).unwrap_err();
    assert!(matches!(error, SignatureError::Invalid(_)), "{error}");
}
