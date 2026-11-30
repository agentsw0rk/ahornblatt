//! The project repository (ADR-0130): a clone of one repository with a folder per harness.

use std::path::{Path, PathBuf};

/// Token for http(s) remotes. It goes to the crate's own transport (`Authorization: Basic`, user
/// `x-access-token`, only to the remote's origin), never into a URL, the configuration or a
/// message. `username` is not sent: GitHub takes a personal access token under any user name.
#[derive(Clone)]
pub struct Credentials {
    pub username: String,
    pub token: String,
}

/// A working clone of the project repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectClone {
    pub dir: PathBuf,
    pub branch: String,
}

pub fn ensure_project_clone(
    dir: &Path,
    remote_url: &str,
    branch: &str,
    credentials: Option<&Credentials>,
) -> Result<ProjectClone, String> {
    crate::init_libgit2();
    if let Ok(repository) = git2::Repository::open(dir) {
        let origin = repository
            .find_remote("origin")
            .ok()
            .and_then(|remote| remote.url().ok().map(crate::checkout::without_credentials));
        let wanted = crate::checkout::without_credentials(remote_url);
        if origin.as_deref() != Some(wanted.as_str()) {
            return Err(format!(
                "{} is a clone of {}, not of {wanted}",
                dir.display(),
                origin.as_deref().unwrap_or("no remote `origin`"),
            ));
        }
        return Ok(ProjectClone {
            dir: dir.to_owned(),
            branch: branch.to_owned(),
        });
    }
    if is_non_empty_dir(dir) {
        return adopt(dir, remote_url, branch, credentials);
    }
    // The branch may not exist yet (an empty remote): clone what there is, the first commit
    // creates the branch.
    let exists = remote_has_branch(remote_url, branch, credentials)?;
    let mut builder = git2::build::RepoBuilder::new();
    if exists {
        builder.branch(branch);
    }
    let repository = with_credentials(remote_url, credentials, || builder.clone(remote_url, dir))
        .map_err(|error| error.message().to_owned())?;
    if repository.head().is_err() {
        repository
            .set_head(&format!("refs/heads/{branch}"))
            .map_err(|error| error.message().to_owned())?;
    }
    Ok(ProjectClone {
        dir: dir.to_owned(),
        branch: branch.to_owned(),
    })
}

/// Runs `call` over the crate's transport (registered once) with the token for `remote_url`'s
/// origin; local remotes do not use it.
fn with_credentials<T>(
    remote_url: &str,
    credentials: Option<&Credentials>,
    call: impl FnOnce() -> T,
) -> T {
    crate::transport::register();
    crate::transport::with_settings(
        crate::transport::Settings {
            token: credentials.map(|credentials| credentials.token.clone()),
            origin: crate::transport::origin_of(remote_url),
            timeout: std::time::Duration::from_secs(120),
            auth: None,
            bearer: None,
        },
        call,
    )
}

/// Whether `remote_url` can be reached and pushed to with `credentials`: connects for a push (the
/// server answers the ref advertisement of `git-receive-pack` only to those who may write) and
/// changes nothing. The error never contains the token.
pub fn check_remote_writable(
    remote_url: &str,
    credentials: Option<&Credentials>,
) -> Result<(), String> {
    crate::init_libgit2();
    let message_of = |error: git2::Error| error.message().to_owned();
    let mut remote = git2::Remote::create_detached(remote_url).map_err(message_of)?;
    with_credentials(remote_url, credentials, || {
        remote
            .connect_auth(git2::Direction::Push, None, None)
            .map(drop)
            .map_err(message_of)
    })
}

fn remote_has_branch(
    remote_url: &str,
    branch: &str,
    credentials: Option<&Credentials>,
) -> Result<bool, String> {
    let message_of = |error: git2::Error| error.message().to_owned();
    let mut remote = git2::Remote::create_detached(remote_url).map_err(message_of)?;
    let wanted = format!("refs/heads/{branch}");
    with_credentials(remote_url, credentials, || {
        let connection = remote
            .connect_auth(git2::Direction::Fetch, None, None)
            .map_err(message_of)?;
        let found = connection
            .list()
            .map_err(message_of)?
            .iter()
            .any(|head| head.name() == wanted);
        Ok(found)
    })
}

fn is_non_empty_dir(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|mut entries| entries.next().is_some())
}

/// Turns a folder with files into a clone: `git init`, `origin`, and if the remote has `branch`,
/// `HEAD` and the index are moved to its tip while the files stay as they are (the first commit
/// records the difference).
fn adopt(
    dir: &Path,
    remote_url: &str,
    branch: &str,
    credentials: Option<&Credentials>,
) -> Result<ProjectClone, String> {
    let message = |error: git2::Error| error.message().to_owned();
    let repository = git2::Repository::init(dir).map_err(message)?;
    let mut remote = repository.remote("origin", remote_url).map_err(message)?;
    let refspec = format!("+refs/heads/{branch}:refs/remotes/origin/{branch}");
    with_credentials(remote_url, credentials, || {
        remote.fetch(&[refspec.as_str()], None, None)
    })
    .map_err(message)?;
    let tracking = format!("refs/remotes/origin/{branch}");
    if let Ok(tip) = repository.refname_to_id(&tracking) {
        let commit = repository.find_object(tip, None).map_err(message)?;
        repository
            .reference(&format!("refs/heads/{branch}"), tip, true, "project clone")
            .map_err(message)?;
        repository
            .set_head(&format!("refs/heads/{branch}"))
            .map_err(message)?;
        repository
            .reset(&commit, git2::ResetType::Mixed, None)
            .map_err(message)?;
    } else {
        repository
            .set_head(&format!("refs/heads/{branch}"))
            .map_err(message)?;
    }
    Ok(ProjectClone {
        dir: dir.to_owned(),
        branch: branch.to_owned(),
    })
}

/// Commits every change below `folder` (relative to `dir`) on the current branch and returns the
/// commit id, or `None` when the folder did not change. Nothing outside the folder is committed.
pub fn commit_folder(
    dir: &Path,
    folder: &str,
    message: &str,
    author_name: &str,
    author_email: &str,
) -> Result<Option<String>, String> {
    crate::init_libgit2();
    let message_of = |error: git2::Error| error.message().to_owned();
    let repository = git2::Repository::open(dir).map_err(message_of)?;
    let parent = repository
        .head()
        .ok()
        .and_then(|head| head.peel_to_commit().ok());
    let mut index = repository.index().map_err(message_of)?;
    // Start from the last commit, so that only this folder's changes get in.
    match &parent {
        Some(parent) => index.read_tree(&parent.tree().map_err(message_of)?),
        None => index.clear(),
    }
    .map_err(message_of)?;
    index
        .add_all([folder], git2::IndexAddOption::DEFAULT, None)
        .map_err(message_of)?;
    index.update_all([folder], None).map_err(message_of)?;
    index.write().map_err(message_of)?;
    let tree = repository
        .find_tree(index.write_tree().map_err(message_of)?)
        .map_err(message_of)?;
    let unchanged = match &parent {
        Some(parent) => parent.tree_id() == tree.id(),
        None => tree.is_empty(),
    };
    if unchanged {
        return Ok(None);
    }
    let signature = git2::Signature::now(author_name, author_email).map_err(message_of)?;
    let parents: Vec<&git2::Commit> = parent.iter().collect();
    let id = repository
        .commit(
            Some("HEAD"),
            &signature,
            &signature,
            message,
            &tree,
            &parents,
        )
        .map_err(message_of)?;
    Ok(Some(id.to_string()))
}

/// The newest commit of the current branch that changed `folder` (relative to `dir`): its id and
/// time (seconds since the epoch). Looks at the last `limit` commits only, reads the local
/// repository and never the network; `None` when the folder is not in the last commit, no commit
/// within `limit` changed it, or `dir` is no repository.
pub fn last_commit_of_folder(dir: &Path, folder: &str, limit: usize) -> Option<(String, i64)> {
    crate::init_libgit2();
    let repository = git2::Repository::open(dir).ok()?;
    let folder_id = |commit: &git2::Commit| {
        commit
            .tree()
            .ok()?
            .get_path(Path::new(folder))
            .ok()
            .map(|entry| entry.id())
    };
    let head = repository.head().ok()?.peel_to_commit().ok()?;
    folder_id(&head)?;
    let mut walk = repository.revwalk().ok()?;
    walk.push(head.id()).ok()?;
    for id in walk.take(limit) {
        let commit = repository.find_commit(id.ok()?).ok()?;
        let own = folder_id(&commit);
        let changed = own.is_some() && commit.parents().all(|parent| folder_id(&parent) != own);
        if changed {
            return Some((commit.id().to_string(), commit.time().seconds()));
        }
    }
    None
}

/// Pushes `refs/heads/<branch>` to `origin`. A refusal (not a fast-forward, rejected by the
/// server) is an error with the server's message.
pub fn push(dir: &Path, branch: &str, credentials: Option<&Credentials>) -> Result<(), String> {
    crate::init_libgit2();
    let message_of = |error: git2::Error| error.message().to_owned();
    let repository = git2::Repository::open(dir).map_err(message_of)?;
    push_refspec(
        &repository,
        &format!("refs/heads/{branch}:refs/heads/{branch}"),
        credentials,
    )
}

/// Pushes `refspec` to `origin` of `repository`; a refusal by the server is an error.
pub(crate) fn push_refspec(
    repository: &git2::Repository,
    refspec: &str,
    credentials: Option<&Credentials>,
) -> Result<(), String> {
    let message_of = |error: git2::Error| error.message().to_owned();
    let mut remote = repository.find_remote("origin").map_err(message_of)?;
    let refused = std::cell::RefCell::new(None::<String>);
    let mut callbacks = git2::RemoteCallbacks::new();
    callbacks.push_update_reference(|reference, status| {
        if let Some(status) = status {
            *refused.borrow_mut() = Some(format!("{reference} was refused: {status}"));
        }
        Ok(())
    });
    let mut options = git2::PushOptions::new();
    options.remote_callbacks(callbacks);
    let url = remote.url().unwrap_or_default().to_owned();
    with_credentials(&url, credentials, || {
        remote.push(&[refspec], Some(&mut options))
    })
    .map_err(message_of)?;
    match refused.take() {
        Some(refusal) => Err(refusal),
        None => Ok(()),
    }
}

/// What a clone holds that a new clone would not have (ADR-0130, switching the project repository).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LocalWork {
    /// Paths with uncommitted changes (tracked or untracked; what `.gitignore` ignores is left out).
    pub changed_files: Vec<String>,
    /// Number of commits on the local branch that are not on its upstream.
    pub unpushed_commits: usize,
    /// The subjects (first lines) of the newest unpushed commits, newest first, at most
    /// [`SUBJECTS_SHOWN`].
    pub unpushed_subjects: Vec<String>,
}

/// How many subjects of unpushed commits `local_work` lists.
pub const SUBJECTS_SHOWN: usize = 5;

impl LocalWork {
    /// Nothing would be lost by deleting the clone.
    pub fn is_empty(&self) -> bool {
        self.changed_files.is_empty() && self.unpushed_commits == 0
    }
}

/// The local work in the clone `dir`: uncommitted changes and commits that are not on
/// `refs/remotes/origin/<branch>` (as of the last fetch or push; without that ref every commit of
/// the branch counts, an unborn branch has none). Reads the local repository only.
pub fn local_work(dir: &Path) -> Result<LocalWork, String> {
    crate::init_libgit2();
    let message_of = |error: git2::Error| error.message().to_owned();
    let repository = git2::Repository::open(dir).map_err(message_of)?;
    let mut options = git2::StatusOptions::new();
    options
        .include_untracked(true)
        .recurse_untracked_dirs(true)
        .include_ignored(false);
    let statuses = repository
        .statuses(Some(&mut options))
        .map_err(message_of)?;
    let mut changed_files: Vec<String> = statuses
        .iter()
        .filter(|entry| entry.status() != git2::Status::CURRENT)
        .filter_map(|entry| entry.path().ok().map(str::to_owned))
        .collect();
    changed_files.sort();
    let (unpushed_commits, unpushed_subjects) = unpushed(&repository).map_err(message_of)?;
    Ok(LocalWork {
        changed_files,
        unpushed_commits,
        unpushed_subjects,
    })
}

/// The commits of `HEAD` that are not on `refs/remotes/origin/<branch>`: their number and the
/// subjects of the newest ones.
fn unpushed(repository: &git2::Repository) -> Result<(usize, Vec<String>), git2::Error> {
    let Ok(head) = repository.head() else {
        return Ok((0, Vec::new()));
    };
    let Some(tip) = head.target() else {
        return Ok((0, Vec::new()));
    };
    let mut walk = repository.revwalk()?;
    walk.push(tip)?;
    if let Ok(branch) = head.shorthand()
        && let Ok(upstream) = repository.refname_to_id(&format!("refs/remotes/origin/{branch}"))
    {
        walk.hide(upstream)?;
    }
    let mut count = 0;
    let mut subjects = Vec::new();
    for id in walk {
        count += 1;
        if subjects.len() < SUBJECTS_SHOWN {
            let commit = repository.find_commit(id?)?;
            subjects.push(
                commit
                    .summary()
                    .ok()
                    .flatten()
                    .unwrap_or_default()
                    .to_owned(),
            );
        }
    }
    Ok((count, subjects))
}
