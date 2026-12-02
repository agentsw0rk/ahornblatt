//! Credential sources behind the central configuration (ADR-0110 section 3): the environment of
//! a run is the process environment with the variables of `[credentials]` answered from files
//! or OpenBao. The sources live in `ahornblatt-credentials` (feature `credentials`); without the
//! feature a configuration that asks for them is an error, not silently ignored.

use std::path::Path;
use std::sync::Arc;

use crate::config::Env;

/// A variable's name and the result of its check (`resolved <VAR> from …` or the error).
#[cfg(feature = "credentials")]
pub use ahornblatt_credentials::VariableCheck;
/// A variable's name and the result of its check (`resolved <VAR> from …` or the error).
#[cfg(not(feature = "credentials"))]
pub type VariableCheck = (String, Result<String, String>);

/// The environment for the spec `file` (`None`: no spec): `base` itself without a `[credentials]`
/// section (nothing changes), else `base` with the mapped variables from their sources. A source
/// that cannot be read, a mapped variable that is also set in `base` and an invalid section are
/// errors that name the variable and the source, never a value.
#[cfg(feature = "credentials")]
pub fn env_for(base: Arc<dyn Env>, file: Option<&Path>) -> Result<Arc<dyn Env>, String> {
    #[cfg(all(
        feature = "mcp",
        feature = "builtin",
        feature = "sandbox",
        feature = "a2a"
    ))]
    {
        ahornblatt_credentials::CredentialEnv::for_spec(
            base,
            file,
            Some(&|| match file {
                Some(file) => spec_variables(file),
                None => Ok(Default::default()),
            }),
        )
    }
    // A build without the agent tree (a generated crate) cannot read the spec tree: like
    // `env_for_image`, it does not check that a mapped variable is used.
    #[cfg(not(all(
        feature = "mcp",
        feature = "builtin",
        feature = "sandbox",
        feature = "a2a"
    )))]
    {
        ahornblatt_credentials::CredentialEnv::for_spec(base, file, None)
    }
}

/// Like [`env_for`] for the service of a generated image: it has no spec tree on disk to read, so
/// a mapped variable that is not ahornblatt's own is not checked for being used.
#[cfg(feature = "credentials")]
pub fn env_for_image(base: Arc<dyn Env>, file: Option<&Path>) -> Result<Arc<dyn Env>, String> {
    ahornblatt_credentials::CredentialEnv::for_spec(base, file, None)
}

/// The environment variables the spec `file` and its local sub-agents name themselves
/// (`AgentSpec::external_variables`): what a credential source may supply besides ahornblatt's own
/// variables (ADR-0110 addendum). Needs the features of `agent_tree`.
#[cfg(all(
    feature = "mcp",
    feature = "builtin",
    feature = "sandbox",
    feature = "a2a"
))]
pub fn spec_variables(file: &Path) -> Result<std::collections::BTreeSet<String>, String> {
    let tree = crate::agent_tree::read_for_run(file).map_err(|errors| errors.to_string())?;
    Ok(tree
        .nodes()
        .iter()
        .flat_map(|node| node.spec().external_variables())
        .collect())
}

/// Resolves `variable` for the spec `file` and reports `resolved <VAR> from <origin> (N bytes)`
/// (never the value), to check a deployment.
#[cfg(feature = "credentials")]
pub fn check(base: Arc<dyn Env>, file: Option<&Path>, variable: &str) -> Result<String, String> {
    use ahornblatt_credentials::CredentialEnv;
    let identity = ahornblatt_spiffe::WorkloadApiClient::from_env(&*base)
        .map_err(|error| error.to_string())?
        .map(|client| Arc::new(client) as Arc<dyn ahornblatt_spiffe::WorkloadIdentity>);
    CredentialEnv::check(base, file, variable, identity)
}

/// Like [`check`] for several variables (all mapped ones if `variables` is empty): one result
/// per variable, so one failing source does not hide the others.
#[cfg(feature = "credentials")]
pub fn check_many(
    base: Arc<dyn Env>,
    file: Option<&Path>,
    variables: &[String],
) -> Result<Vec<VariableCheck>, String> {
    use ahornblatt_credentials::CredentialEnv;
    let identity = ahornblatt_spiffe::WorkloadApiClient::from_env(&*base)
        .map_err(|error| error.to_string())?
        .map(|client| Arc::new(client) as Arc<dyn ahornblatt_spiffe::WorkloadIdentity>);
    CredentialEnv::check_many(base, file, variables, identity)
}

/// Without the feature `credentials`: always an error.
#[cfg(not(feature = "credentials"))]
pub fn check_many(
    _: Arc<dyn Env>,
    _: Option<&Path>,
    _: &[String],
) -> Result<Vec<VariableCheck>, String> {
    Err(
        "this build has no credential sources (Cargo feature `credentials` of ahornblatt-host)"
            .to_owned(),
    )
}

/// Without the feature `credentials`: always an error.
#[cfg(not(feature = "credentials"))]
pub fn check(_: Arc<dyn Env>, _: Option<&Path>, _: &str) -> Result<String, String> {
    Err(
        "this build has no credential sources (Cargo feature `credentials` of ahornblatt-host)"
            .to_owned(),
    )
}

/// Without the feature `credentials`: like [`env_for`].
#[cfg(not(feature = "credentials"))]
pub fn env_for_image(base: Arc<dyn Env>, file: Option<&Path>) -> Result<Arc<dyn Env>, String> {
    env_for(base, file)
}

/// Without the feature `credentials`: `base`, unless a credentials file is named or a
/// `ahornblatt.toml` next to the spec has a `[credentials` table; then an error.
#[cfg(not(feature = "credentials"))]
pub fn env_for(base: Arc<dyn Env>, file: Option<&Path>) -> Result<Arc<dyn Env>, String> {
    let named = base
        .var("AHORNBLATT_CREDENTIALS")
        .is_some_and(|value| !value.trim().is_empty());
    let dir = file
        .and_then(Path::parent)
        .unwrap_or_else(|| Path::new("."));
    let in_toml = std::fs::read_to_string(dir.join("ahornblatt.toml"))
        .is_ok_and(|text| text.contains("[credentials"));
    if named || in_toml {
        return Err(
            "this build has no credential sources (Cargo feature `credentials` of ahornblatt-host)"
                .to_owned(),
        );
    }
    Ok(base)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::MapEnv;
    use ahornblatt_test::TestDir;

    #[test]
    fn without_a_credentials_section_the_environment_is_unchanged() {
        let dir = TestDir::new("host-credentials-none");
        let base: Arc<dyn Env> = Arc::new(MapEnv::new([("GIT_TOKEN", "t")]));
        let env = env_for(Arc::clone(&base), Some(&dir.join("agent.json"))).unwrap();
        assert_eq!(env.var("GIT_TOKEN").as_deref(), Some("t"));
    }

    #[cfg(feature = "credentials")]
    #[test]
    fn a_mapped_file_credential_is_seen_through_the_environment() {
        let dir = TestDir::new("host-credentials-file");
        std::fs::write(dir.join("key"), "sk-from-file\n").unwrap();
        std::fs::write(
            dir.join("ahornblatt.toml"),
            "[credentials.variables]\nOPENAI_API_KEY = \"file:key\"\n",
        )
        .unwrap();
        let base: Arc<dyn Env> = Arc::new(MapEnv::default());
        let env = env_for(base, Some(&dir.join("agent.json"))).unwrap();
        assert_eq!(env.var("OPENAI_API_KEY").as_deref(), Some("sk-from-file"));
    }

    /// A spec with a remote MCP server whose header uses `${MIRO_TOKEN}`, and a `ahornblatt.toml`
    /// that maps `variable` to a file.
    #[cfg(feature = "credentials")]
    fn miro_spec(dir: &TestDir, variable: &str) -> std::path::PathBuf {
        std::fs::write(dir.join("token"), "miro-secret\n").unwrap();
        std::fs::write(
            dir.join("ahornblatt.toml"),
            format!("[credentials.variables]\n{variable} = \"file:token\"\n"),
        )
        .unwrap();
        let spec = dir.join("agent.json");
        std::fs::write(
            &spec,
            serde_json::json!({
                "spec_version": 1, "name": "a",
                "model": { "provider": "ollama", "id": "m" },
                "system_prompt": "s",
                "strategy": { "kind": "single_run" },
                "mcp_servers": { "miro": {
                    "url": "https://mcp.miro.com/",
                    "headers": { "Authorization": "Bearer ${MIRO_TOKEN}" },
                    "tools": ["board_list"]
                } }
            })
            .to_string(),
        )
        .unwrap();
        spec
    }

    #[cfg(feature = "credentials")]
    #[test]
    fn a_variable_of_the_spec_comes_from_the_credential_source() {
        let dir = TestDir::new("host-credentials-spec");
        let spec = miro_spec(&dir, "MIRO_TOKEN");
        let env = env_for(Arc::new(MapEnv::default()), Some(&spec)).unwrap();
        assert_eq!(env.var("MIRO_TOKEN").as_deref(), Some("miro-secret"));
        assert_eq!(
            crate::env::expand_with("Bearer ${MIRO_TOKEN}", &*env).unwrap(),
            "Bearer miro-secret"
        );
    }

    #[cfg(feature = "credentials")]
    #[test]
    fn a_mapped_variable_the_spec_does_not_use_fails_the_start() {
        let dir = TestDir::new("host-credentials-spec-typo");
        let spec = miro_spec(&dir, "MIRO_TOKN");
        let error = env_for(Arc::new(MapEnv::default()), Some(&spec))
            .err()
            .unwrap();
        assert!(
            error.contains("MIRO_TOKN is mapped in [credentials.variables] but neither ahornblatt nor the spec uses it"),
            "{error}"
        );
    }

    #[cfg(not(feature = "credentials"))]
    #[test]
    fn a_build_without_the_feature_refuses_a_credentials_section() {
        let dir = TestDir::new("host-credentials-off");
        std::fs::write(
            dir.join("ahornblatt.toml"),
            "[credentials.variables]\nOPENAI_API_KEY = \"file:key\"\n",
        )
        .unwrap();
        let base: Arc<dyn Env> = Arc::new(MapEnv::default());
        let error = env_for(base, Some(&dir.join("agent.json"))).err().unwrap();
        assert!(error.contains("no credential sources"), "{error}");
    }
}
