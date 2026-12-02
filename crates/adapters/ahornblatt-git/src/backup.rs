//! Saving the local work of a project clone before the clone is replaced (ADR-0130, moving the
//! project repository to another one).
//!
//! The work – commits that are not on `origin` and uncommitted or untracked files – goes first to a
//! backup branch of the clone's own `origin`. If that push fails (the repository is gone, the token
//! was revoked, no network), it is written as a git bundle file instead: libgit2 has no bundle API
//! and the studio image has no `git` program, so the bundle (format v2: header, prerequisite, ref
//! line, a pack) is written here with libgit2's pack builder. `git fetch <file>
//! refs/heads/*:refs/heads/*` restores it. Nothing in the clone changes.

use std::path::{Path, PathBuf};

use crate::project::{Credentials, local_work, push_refspec};

/// Where the local work of a clone was saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Backup {
    /// There was no local work.
    Nothing,
    /// Pushed to this branch of the clone's `origin`.
    Branch { name: String },
    /// Written as a git bundle (the push failed).
    Bundle { path: PathBuf },
}

const TEMP_REF: &str = "refs/ahornblatt/backup";

/// Saves the local work of the clone `dir`: a branch `branch_name` (`ahornblatt/backup-…`) on its
/// `origin`, else the file `bundle_path` (parent folders are created). Uncommitted and untracked
/// changes (what `.gitignore` ignores left out) are put on a commit "ahornblatt: backup of
/// uncommitted changes" that no branch points to; the working tree, the index and `HEAD` stay as
/// they are. An error only when neither way worked – then nothing may be deleted.
pub fn backup_local_work(
    dir: &Path,
    branch_name: &str,
    bundle_path: &Path,
    credentials: Option<&Credentials>,
) -> Result<Backup, String> {
    crate::init_libgit2();
    if local_work(dir)?.is_empty() {
        return Ok(Backup::Nothing);
    }
    let message_of = |error: git2::Error| error.message().to_owned();
    let repository = git2::Repository::open(dir).map_err(message_of)?;
    let tip = work_commit(&repository).map_err(message_of)?;
    repository
        .reference(TEMP_REF, tip, true, "backup")
        .map_err(message_of)?;
    let refspec = format!("{TEMP_REF}:refs/heads/{branch_name}");
    let pushed = push_refspec(&repository, &refspec, credentials);
    if let Ok(mut reference) = repository.find_reference(TEMP_REF) {
        let _ = reference.delete();
    }
    match pushed {
        Ok(()) => Ok(Backup::Branch {
            name: branch_name.to_owned(),
        }),
        Err(push_error) => {
            write_bundle(&repository, tip, branch_name, bundle_path).map_err(|error| {
                format!("the local work could not be saved: push: {push_error}; bundle: {error}")
            })?;
            Ok(Backup::Bundle {
                path: bundle_path.to_owned(),
            })
        }
    }
}

/// `HEAD`'s commit, or a new commit on top of it with every uncommitted change.
fn work_commit(repository: &git2::Repository) -> Result<git2::Oid, git2::Error> {
    let head = repository
        .head()
        .ok()
        .and_then(|head| head.peel_to_commit().ok());
    let mut index = repository.index()?;
    index.add_all(["*"], git2::IndexAddOption::DEFAULT, None)?;
    index.update_all(["*"], None)?;
    // Not written to disk: the clone's own index stays as it is.
    let tree = repository.find_tree(index.write_tree()?)?;
    if let Some(head) = head.as_ref().filter(|head| head.tree_id() == tree.id()) {
        return Ok(head.id());
    }
    let signature = repository
        .signature()
        .or_else(|_| git2::Signature::now("ahornblatt studio", "studio@ahornblatt.invalid"))?;
    let parents: Vec<&git2::Commit> = head.iter().collect();
    repository.commit(
        None,
        &signature,
        &signature,
        "ahornblatt: backup of uncommitted changes",
        &tree,
        &parents,
    )
}

fn write_bundle(
    repository: &git2::Repository,
    tip: git2::Oid,
    branch_name: &str,
    path: &Path,
) -> Result<(), String> {
    let message_of = |error: git2::Error| error.message().to_owned();
    let upstream = repository
        .head()
        .ok()
        .and_then(|head| head.shorthand().ok().map(str::to_owned))
        .and_then(|branch| {
            repository
                .refname_to_id(&format!("refs/remotes/origin/{branch}"))
                .ok()
        });
    let mut walk = repository.revwalk().map_err(message_of)?;
    walk.push(tip).map_err(message_of)?;
    if let Some(upstream) = upstream {
        walk.hide(upstream).map_err(message_of)?;
    }
    let mut builder = repository.packbuilder().map_err(message_of)?;
    builder.insert_walk(&mut walk).map_err(message_of)?;
    let mut pack = Vec::new();
    builder
        .foreach(|chunk| {
            pack.extend_from_slice(chunk);
            true
        })
        .map_err(message_of)?;
    let mut bytes = b"# v2 git bundle\n".to_vec();
    if let Some(upstream) = upstream {
        bytes.extend_from_slice(format!("-{upstream} origin\n").as_bytes());
    }
    bytes.extend_from_slice(format!("{tip} refs/heads/{branch_name}\n\n").as_bytes());
    bytes.extend_from_slice(&pack);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("{}: {error}", parent.display()))?;
    }
    std::fs::write(path, bytes).map_err(|error| format!("{}: {error}", path.display()))
}
