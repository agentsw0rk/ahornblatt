//! Saving the local work of a project clone before it is replaced (ADR-0130, moving the project
//! repository).

use std::collections::BTreeMap;
use std::path::Path;

use ahornblatt_git::{
    Backup, Credentials, backup_local_work, check_remote_writable, commit_folder,
    ensure_project_clone,
};
use ahornblatt_test::TestDir;

/// A clone of a remote that has one commit on `main`.
fn seeded_clone(root: &TestDir) -> std::path::PathBuf {
    let remote = root.join("remote.git");
    git2::Repository::init_bare(&remote).unwrap();
    let files = BTreeMap::from([("bot/Dockerfile".to_owned(), b"FROM scratch\n".to_vec())]);
    ahornblatt_git::testing::commit_files(&remote, "main", "seed", &files);
    let dir = root.join("build");
    ensure_project_clone(&dir, &format!("file://{}", remote.display()), "main", None).unwrap();
    dir
}

fn write(dir: &Path, path: &str, content: &str) {
    let full = dir.join(path);
    std::fs::create_dir_all(full.parent().unwrap()).unwrap();
    std::fs::write(full, content).unwrap();
}

fn content_at(repository: &git2::Repository, commit: git2::Oid, path: &str) -> String {
    let tree = repository.find_commit(commit).unwrap().tree().unwrap();
    let blob = tree
        .get_path(Path::new(path))
        .unwrap()
        .to_object(repository)
        .unwrap();
    String::from_utf8(blob.as_blob().unwrap().content().to_vec()).unwrap()
}

#[test]
fn a_clone_without_local_work_needs_no_backup() {
    let root = TestDir::new("backup");
    let dir = seeded_clone(&root);

    let backup = backup_local_work(
        &dir,
        "ahornblatt/backup-1",
        &root.join("backups/1.bundle"),
        None,
    )
    .unwrap();

    assert_eq!(backup, Backup::Nothing);
    assert!(!root.join("backups").exists());
}

#[test]
fn unpushed_commits_and_uncommitted_files_are_pushed_to_a_backup_branch_of_the_old_remote() {
    let root = TestDir::new("backup");
    let dir = seeded_clone(&root);
    write(&dir, "bot/Dockerfile", "FROM alpine\n");
    commit_folder(&dir, "bot", "bot: local", "g", "g@example.com").unwrap();
    write(&dir, "bot/Dockerfile", "FROM debian\n");
    write(&dir, "new/untracked.txt", "mine\n");
    let head_before = git2::Repository::open(&dir)
        .unwrap()
        .head()
        .unwrap()
        .target();

    let backup = backup_local_work(
        &dir,
        "ahornblatt/backup-1",
        &root.join("backups/1.bundle"),
        None,
    )
    .unwrap();

    assert_eq!(
        backup,
        Backup::Branch {
            name: "ahornblatt/backup-1".to_owned()
        }
    );
    let remote = git2::Repository::open_bare(root.join("remote.git")).unwrap();
    let tip = remote
        .refname_to_id("refs/heads/ahornblatt/backup-1")
        .unwrap();
    assert_eq!(content_at(&remote, tip, "bot/Dockerfile"), "FROM debian\n");
    assert_eq!(content_at(&remote, tip, "new/untracked.txt"), "mine\n");
    let commit = remote.find_commit(tip).unwrap();
    assert_eq!(
        commit.summary(),
        Ok(Some("ahornblatt: backup of uncommitted changes"))
    );
    assert_eq!(commit.parent(0).unwrap().summary(), Ok(Some("bot: local")));
    // Nothing of the clone changed: the same HEAD, the files still uncommitted, no stray ref.
    let local = git2::Repository::open(&dir).unwrap();
    assert_eq!(local.head().unwrap().target(), head_before);
    assert_eq!(
        std::fs::read_to_string(dir.join("new/untracked.txt")).unwrap(),
        "mine\n"
    );
    assert!(!ahornblatt_git::local_work(&dir).unwrap().is_empty());
    assert_eq!(
        local.references_glob("refs/ahornblatt/*").unwrap().count(),
        0
    );
    assert!(!root.join("backups").exists());
}

#[test]
fn when_the_old_remote_refuses_the_work_is_written_as_a_git_bundle() {
    let root = TestDir::new("backup");
    let dir = seeded_clone(&root);
    write(&dir, "bot/Dockerfile", "FROM alpine\n");
    commit_folder(&dir, "bot", "bot: local", "g", "g@example.com").unwrap();
    write(&dir, "new/untracked.txt", "mine\n");
    std::fs::remove_dir_all(root.join("remote.git")).unwrap();
    let bundle = root.join("backups/20261129-120000.bundle");

    let backup = backup_local_work(&dir, "ahornblatt/backup-1", &bundle, None).unwrap();

    assert_eq!(
        backup,
        Backup::Bundle {
            path: bundle.clone()
        }
    );
    let bytes = std::fs::read(&bundle).unwrap();
    let text = String::from_utf8_lossy(&bytes[..bytes.len().min(400)]).into_owned();
    assert!(text.starts_with("# v2 git bundle\n-"), "{text}");
    assert!(
        text.contains(" refs/heads/ahornblatt/backup-1\n\nPACK"),
        "{text}"
    );
    // The pack is complete: it can be indexed on its own and holds both kinds of work.
    let start = bytes
        .windows(4)
        .position(|window| window == b"PACK")
        .unwrap();
    let restored_dir = root.join("restored.git");
    let restored = git2::Repository::init_bare(&restored_dir).unwrap();
    let odb = restored.odb().unwrap();
    let mut writer = odb.packwriter().unwrap();
    std::io::Write::write_all(&mut writer, &bytes[start..]).unwrap();
    writer.commit().unwrap();
    let tip_line = text
        .lines()
        .find(|line| line.ends_with(" refs/heads/ahornblatt/backup-1"))
        .unwrap();
    let tip = git2::Oid::from_str(tip_line.split(' ').next().unwrap()).unwrap();
    assert_eq!(
        content_at(&restored, tip, "bot/Dockerfile"),
        "FROM alpine\n"
    );
    assert_eq!(content_at(&restored, tip, "new/untracked.txt"), "mine\n");
}

#[tokio::test]
async fn a_remote_is_checked_for_push_access_before_anything_is_touched() {
    let root = TestDir::new("backup-access");
    let bare = root.join("remote.git");
    git2::Repository::init_bare(&bare).unwrap();
    let server = ahornblatt_git::testing::TestGitServer::start(&bare, Some("the-token")).await;
    let url = server.url("r");
    let credentials = |token: &str| Credentials {
        username: "someone".to_owned(),
        token: token.to_owned(),
    };

    let (good, wrong, none, missing) = tokio::task::spawn_blocking(move || {
        (
            check_remote_writable(&url, Some(&credentials("the-token"))),
            check_remote_writable(&url, Some(&credentials("the-wrong-token"))),
            check_remote_writable(&url, None),
            check_remote_writable("file:///does/not/exist.git", None),
        )
    })
    .await
    .unwrap();

    assert_eq!(good, Ok(()));
    assert!(wrong.clone().unwrap_err().contains("401"), "{wrong:?}");
    assert!(!wrong.unwrap_err().contains("the-wrong-token"));
    assert!(none.is_err());
    assert!(missing.is_err());
}
