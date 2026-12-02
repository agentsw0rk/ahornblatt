//! File store for conversation histories (ADR-0037, ADR-0060).

use ahornblatt_agents::memory::{ChatHistoryStore, conversation_key};
use ahornblatt_host::memory::FileChatHistoryStore;
use ahornblatt_prompt::Message;

#[tokio::test]
async fn keeps_conversations_of_users_in_their_own_directory() {
    let dir = ahornblatt_test::TestDir::new("chat-history");
    let store = FileChatHistoryStore::new(&dir);
    let anna = conversation_key(Some("anna"), "c-1").unwrap();

    store
        .save(&anna, &[Message::user("I am Anna.")])
        .await
        .unwrap();

    assert_eq!(
        store.load(&anna).await.unwrap(),
        [Message::user("I am Anna.")]
    );
    assert!(dir.join("users/616e6e61/c-1.json").is_file());
    assert!(store.load("c-1").await.unwrap().is_empty());
    for key in [
        "users/../c-1",
        "users/ZZ/c-1",
        "users/616e6e61/a.b",
        "users/616e6e61",
    ] {
        assert!(store.load(key).await.is_err(), "{key}");
    }
}

#[cfg(unix)]
fn mode(path: impl AsRef<std::path::Path>) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[cfg(unix)]
#[tokio::test]
async fn a_private_store_writes_files_readable_by_the_owner_only_in_folders_of_the_owner_only() {
    let dir = ahornblatt_test::TestDir::new("chat-history-private");
    let root = dir.join("llm");
    let store = FileChatHistoryStore::private(&root);
    let anna = conversation_key(Some("anna"), "c-1").unwrap();

    store.save("c-1", &[Message::user("secret")]).await.unwrap();
    store.save(&anna, &[Message::user("secret")]).await.unwrap();

    assert_eq!(mode(root.join("c-1.json")), 0o600);
    assert_eq!(mode(&root), 0o700);
    assert_eq!(mode(root.join("users")), 0o700);
    assert_eq!(mode(root.join("users/616e6e61")), 0o700);
    assert_eq!(mode(root.join("users/616e6e61/c-1.json")), 0o600);
    assert_eq!(store.load("c-1").await.unwrap(), [Message::user("secret")]);
}

#[cfg(unix)]
fn set_mode(path: impl AsRef<std::path::Path>, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn opening_a_private_store_tightens_files_and_folders_that_were_wider() {
    let dir = ahornblatt_test::TestDir::new("chat-history-tighten");
    let root = dir.join("llm");
    std::fs::create_dir_all(root.join("users/616e6e61")).unwrap();
    std::fs::write(root.join("c-1.json"), "[]").unwrap();
    std::fs::write(root.join("users/616e6e61/c-2.json"), "[]").unwrap();
    for path in ["llm", "llm/users", "llm/users/616e6e61"] {
        set_mode(dir.join(path), 0o755);
    }
    for path in ["llm/c-1.json", "llm/users/616e6e61/c-2.json"] {
        set_mode(dir.join(path), 0o644);
    }

    let _store = FileChatHistoryStore::private(&root);

    assert_eq!(mode(&root), 0o700);
    assert_eq!(mode(root.join("users")), 0o700);
    assert_eq!(mode(root.join("users/616e6e61")), 0o700);
    assert_eq!(mode(root.join("c-1.json")), 0o600);
    assert_eq!(mode(root.join("users/616e6e61/c-2.json")), 0o600);
}

#[cfg(unix)]
#[tokio::test]
async fn a_leftover_temporary_file_with_a_wide_mode_does_not_make_the_history_readable() {
    let dir = ahornblatt_test::TestDir::new("chat-history-partial");
    let root = dir.join("llm");
    let store = FileChatHistoryStore::private(&root);
    store.save("c-1", &[Message::user("one")]).await.unwrap();
    std::fs::write(root.join("c-1.json.partial"), "stale").unwrap();
    set_mode(root.join("c-1.json.partial"), 0o644);

    store.save("c-1", &[Message::user("two")]).await.unwrap();

    assert_eq!(mode(root.join("c-1.json")), 0o600);
    assert_eq!(store.load("c-1").await.unwrap(), [Message::user("two")]);
}

#[cfg(unix)]
#[tokio::test]
async fn the_default_store_leaves_existing_modes_alone() {
    let dir = ahornblatt_test::TestDir::new("chat-history-default");
    let root = dir.join("llm");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("c-1.json"), "[]").unwrap();
    set_mode(&root, 0o755);
    set_mode(root.join("c-1.json"), 0o644);

    let store = FileChatHistoryStore::new(&root);
    store.save("c-2", &[Message::user("x")]).await.unwrap();

    assert_eq!(mode(&root), 0o755);
    assert_eq!(mode(root.join("c-1.json")), 0o644);
}
