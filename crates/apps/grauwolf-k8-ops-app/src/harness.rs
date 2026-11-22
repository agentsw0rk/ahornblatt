//! The harness file of ADR-0128 as the input of `agent add --harness` and `agent deploy --harness`
//! (decision 6), with the agent's name in the cluster and its owner (addendum H12).

use std::path::{Path, PathBuf};

use grauwolf_agent_deploy::owner::owner_value;
use grauwolf_spec::{ClusterIdentity, Harness};

/// Reads a harness file; errors name the file and the field.
pub fn read(file: &Path) -> Result<Harness, String> {
    let json =
        std::fs::read_to_string(file).map_err(|error| format!("{}: {error}", file.display()))?;
    Harness::parse_named(&file.display().to_string(), &json)
}

/// What a harness file says about the agent in the cluster.
pub struct Placement {
    /// The agent's name and namespace (`cluster_name`, `[harness] name_prefix`, `namespace`).
    pub identity: ClusterIdentity,
    /// `<project repository>#<harness path>`, if the project repository is known.
    pub owner: Option<String>,
}

/// The name, namespace and owner of `harness`, read from `file`.
pub fn place(file: &Path, harness: &Harness) -> Result<Placement, String> {
    let config = grauwolf_agent_tree::harness_config(file)?;
    let identity = harness
        .cluster_identity(config.name_prefix.as_deref())
        .map_err(|message| format!("{}: {message}", file.display()))?;
    let root = workspace_root(file, config.root);
    let repository = [root.join("build").join(&harness.name), parent_of(file)]
        .iter()
        .filter(|folder| folder.is_dir())
        .find_map(|folder| grauwolf_git::checkout_of(folder)?.remote)
        .and_then(|remote| grauwolf_git::normalized_repository(&remote));
    let owner = repository.map(|repository| owner_value(&repository, &relative(file, &root)));
    Ok(Placement { identity, owner })
}

fn parent_of(file: &Path) -> PathBuf {
    match file.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

/// The workspace root of the harness path in the owner: the folder of the nearest `grauwolf.toml`,
/// else the top of the git checkout the harness file lies in, else the harness file's folder.
fn workspace_root(file: &Path, config_root: Option<PathBuf>) -> PathBuf {
    let folder = parent_of(file);
    config_root
        .or_else(|| {
            let absolute = folder.canonicalize().ok()?;
            absolute
                .ancestors()
                .find(|dir| dir.join(".git").exists())
                .map(Path::to_path_buf)
        })
        .unwrap_or(folder)
}

/// `file` relative to `root`, `/`-separated (the file name alone if it is not below `root`).
fn relative(file: &Path, root: &Path) -> String {
    let below = file
        .canonicalize()
        .ok()
        .zip(root.canonicalize().ok())
        .and_then(|(file, root)| file.strip_prefix(root).ok().map(Path::to_path_buf));
    let path = below.unwrap_or_else(|| file.file_name().map(PathBuf::from).unwrap_or_default());
    path.components()
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

#[cfg(test)]
mod tests {
    use grauwolf_test::TestDir;

    use super::*;

    #[test]
    fn the_harness_path_is_relative_to_the_folder_of_the_nearest_config() {
        let dir = TestDir::new("owner-relative");
        std::fs::create_dir_all(dir.join("harnesses")).unwrap();
        let file = dir.join("harnesses/bot.harness.json");
        std::fs::write(&file, "{}").unwrap();

        let root = workspace_root(&file, Some(dir.path().to_path_buf()));

        assert_eq!(relative(&file, &root), "harnesses/bot.harness.json");
    }

    #[test]
    fn without_a_config_the_top_of_the_git_checkout_is_the_root_and_then_the_folder() {
        let dir = TestDir::new("owner-git-root");
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        std::fs::create_dir_all(dir.join("a/b")).unwrap();
        let file = dir.join("a/b/bot.harness.json");
        std::fs::write(&file, "{}").unwrap();
        let loose = TestDir::new("owner-no-root");
        let loose_file = loose.join("bot.harness.json");
        std::fs::write(&loose_file, "{}").unwrap();

        let root = workspace_root(&file, None);
        assert_eq!(relative(&file, &root), "a/b/bot.harness.json");
        assert_eq!(
            relative(&loose_file, &workspace_root(&loose_file, None)),
            "bot.harness.json"
        );
    }
}
