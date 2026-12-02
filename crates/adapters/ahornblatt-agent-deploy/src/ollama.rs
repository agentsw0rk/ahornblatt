//! The Ollama address of a harness (ADR-0128 addendum H14): a spec tree that uses the `ollama`
//! provider needs `OLLAMA_HOST` in the pod, or the agent reaches `localhost:11434` – the pod
//! itself. The harness's own `env` wins; without one the workspace's default (`[harness]
//! ollama_host` of `ahornblatt.toml`) is added when the harness is rendered. The harness file is
//! never rewritten, so a changed default reaches every harness with its next deploy.

use std::collections::BTreeMap;
use std::path::Path;

use ahornblatt_spec::Harness;

/// The variable the Ollama provider reads.
pub const VARIABLE: &str = "OLLAMA_HOST";

/// The warning for a spec tree that uses Ollama without an address for the cluster.
pub const MISSING: &str = "the spec uses Ollama but OLLAMA_HOST is not set for the cluster: the agent would reach localhost inside its pod; set [harness] ollama_host in ahornblatt.toml (Settings > Deployment setup) or OLLAMA_HOST in the harness's env";

/// Where the pod's `OLLAMA_HOST` comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OllamaHost {
    /// The spec tree does not use Ollama.
    NotUsed,
    /// The harness's `env` sets it.
    Own(String),
    /// The workspace's default is added to the pod's environment.
    Default(String),
    /// Ollama is used and there is no address: the pod would reach itself.
    Missing,
}

/// Decides where `OLLAMA_HOST` comes from. Pure. An `OLLAMA_HOST` of the harness that is empty is
/// an error (it would hide the default and name nothing).
pub fn decide(
    uses_ollama: bool,
    env: &BTreeMap<String, String>,
    default: Option<&str>,
) -> Result<OllamaHost, String> {
    match env.get(VARIABLE) {
        Some(own) if own.trim().is_empty() => Err(format!(
            "env: {VARIABLE} is empty: remove it to use the workspace's ollama_host, or give an address"
        )),
        Some(own) => Ok(OllamaHost::Own(own.clone())),
        None if !uses_ollama => Ok(OllamaHost::NotUsed),
        None => Ok(default
            .map(str::trim)
            .filter(|default| !default.is_empty())
            .map_or(OllamaHost::Missing, |default| {
                OllamaHost::Default(default.to_owned())
            })),
    }
}

/// Whether the spec tree at `spec` (with `links` to resolve `harness:` references) uses the
/// Ollama provider, for a model or for embeddings.
pub fn uses_ollama(
    spec: &Path,
    links: Option<ahornblatt_agent_tree::HarnessLinks>,
) -> Result<bool, String> {
    let options = ahornblatt_agent_tree::ReadOptions {
        harness_links: links,
        ..ahornblatt_agent_tree::ReadOptions::default()
    };
    let tree = ahornblatt_agent_tree::AgentTree::read(spec, &options)
        .map_err(|errors| errors.errors.join("\n"))?;
    let destinations = ahornblatt_egress::derive_tree(
        &tree,
        &ahornblatt_egress::Options {
            credentials_toml: None,
            otel: false,
        },
    );
    Ok(destinations
        .iter()
        .any(|destination| destination.from_env.as_deref() == Some(VARIABLE)))
}

/// `harness` as it is rendered: with the default `OLLAMA_HOST` in its `env` when [`decide`] says
/// so, and what was decided (the caller adds [`MISSING`] to its notes for `Missing`). An error
/// only for an empty `OLLAMA_HOST` of the harness.
pub fn with_default(
    harness: &Harness,
    spec: &Path,
    links: Option<ahornblatt_agent_tree::HarnessLinks>,
    default: Option<&str>,
) -> Result<(Harness, OllamaHost), String> {
    // A tree that cannot be read is reported by whoever reads it for its own purpose (the
    // build, the egress derivation); here it only means "no Ollama known".
    let uses = uses_ollama(spec, links).unwrap_or(false);
    let decided = decide(uses, &harness.env, default)?;
    let mut effective = harness.clone();
    if let OllamaHost::Default(address) = &decided {
        effective.env.insert(VARIABLE.to_owned(), address.clone());
    }
    Ok((effective, decided))
}

/// [`with_default`] for a harness file: the default is `[harness] ollama_host` of the nearest
/// `ahornblatt.toml` (the one source the CLI and the studio both read), the spec and the links to
/// `harness:` references are the harness file's.
pub fn for_harness_file(
    harness: &Harness,
    harness_file: &Path,
) -> Result<(Harness, OllamaHost), String> {
    let default = ahornblatt_agent_tree::harness_config(harness_file)?.ollama_host;
    let spec = harness_file
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(&harness.spec);
    let links = ahornblatt_agent_tree::HarnessLinks::for_harness_file(harness_file).ok();
    with_default(harness, &spec, links, default.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
        entries
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    const DEFAULT: Option<&str> = Some("http://ollama.ollama.svc:11434");

    #[test]
    fn the_default_is_added_when_the_tree_uses_ollama_and_the_harness_sets_nothing() {
        assert_eq!(
            decide(true, &env(&[]), DEFAULT),
            Ok(OllamaHost::Default("http://ollama.ollama.svc:11434".into()))
        );
    }

    #[test]
    fn the_harness_s_own_value_wins() {
        assert_eq!(
            decide(true, &env(&[(VARIABLE, "http://10.0.0.1:11434")]), DEFAULT),
            Ok(OllamaHost::Own("http://10.0.0.1:11434".into()))
        );
    }

    #[test]
    fn nothing_is_added_without_ollama() {
        assert_eq!(decide(false, &env(&[]), DEFAULT), Ok(OllamaHost::NotUsed));
    }

    #[test]
    fn ollama_without_any_address_is_missing() {
        assert_eq!(decide(true, &env(&[]), None), Ok(OllamaHost::Missing));
        assert_eq!(decide(true, &env(&[]), Some("  ")), Ok(OllamaHost::Missing));
    }

    #[test]
    fn an_empty_own_value_is_an_error() {
        let error = decide(true, &env(&[(VARIABLE, "")]), DEFAULT).unwrap_err();
        assert!(error.contains("OLLAMA_HOST is empty"), "{error}");
    }

    fn write_tree(name: &str, provider: &str) -> (ahornblatt_test::TestDir, std::path::PathBuf) {
        let dir = ahornblatt_test::TestDir::new(name);
        std::fs::write(
            dir.join("bot.json"),
            format!(
                r#"{{ "spec_version": 1, "name": "bot", "model": {{ "provider": "{provider}", "id": "m" }},
                    "strategy": {{ "kind": "single_run" }} }}"#
            ),
        )
        .unwrap();
        let spec = dir.join("bot.json");
        (dir, spec)
    }

    fn harness() -> Harness {
        Harness::parse(r#"{ "version": 1, "name": "bot", "spec": "bot.json" }"#).unwrap()
    }

    #[test]
    fn a_tree_with_the_ollama_provider_gets_the_default_in_its_env() {
        let (_dir, spec) = write_tree("ollama-default-env", "ollama");
        let (effective, decided) = with_default(&harness(), &spec, None, DEFAULT).unwrap();
        assert!(matches!(decided, OllamaHost::Default(_)));
        assert_eq!(
            effective.env.get(VARIABLE).map(String::as_str),
            Some("http://ollama.ollama.svc:11434")
        );
        assert!(harness().env.is_empty(), "the harness itself is unchanged");
    }

    #[test]
    fn the_default_reaches_the_deployment_and_the_egress_destination() {
        let (_dir, spec) = write_tree("ollama-default-render", "ollama");
        let (effective, _) = with_default(&harness(), &spec, None, DEFAULT).unwrap();
        let identity = effective.cluster_identity(None).unwrap();

        let rendered = crate::harness::render_harness(
            &effective,
            &identity,
            "ghcr.io/x/bot@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            &crate::harness::ClusterFacts::default(),
            &crate::config::OpenBaoSettings::default(),
        )
        .unwrap();
        let deployment = rendered
            .objects
            .iter()
            .find(|object| object["kind"] == "Deployment")
            .unwrap();
        let variables = deployment["spec"]["template"]["spec"]["containers"][0]["env"]
            .as_array()
            .unwrap();
        assert!(
            variables.iter().any(|variable| variable["name"] == VARIABLE
                && variable["value"] == "http://ollama.ollama.svc:11434"),
            "{variables:?}"
        );

        let env: Vec<(String, String)> = effective.env.clone().into_iter().collect();
        let (destinations, _) =
            crate::egress::derive(&spec, "", None, &env, &BTreeMap::new()).unwrap();
        assert!(
            destinations
                .iter()
                .any(|d| d.host.as_deref() == Some("ollama.ollama.svc") && d.port == Some(11434)),
            "{destinations:?}"
        );
    }

    #[test]
    fn the_default_of_a_harness_file_comes_from_ahornblatt_toml() {
        let (dir, _) = write_tree("ollama-default-toml", "ollama");
        std::fs::write(
            dir.join("ahornblatt.toml"),
            "[harness]\nollama_host = \"http://192.168.178.10:11434\"\n",
        )
        .unwrap();
        let (effective, decided) =
            for_harness_file(&harness(), &dir.join("bot.harness.json")).unwrap();
        assert_eq!(
            decided,
            OllamaHost::Default("http://192.168.178.10:11434".into())
        );
        assert_eq!(effective.env[VARIABLE], "http://192.168.178.10:11434");
    }

    #[test]
    fn a_tree_that_cannot_be_read_is_not_this_function_s_error() {
        let dir = ahornblatt_test::TestDir::new("ollama-no-spec");
        let (effective, decided) =
            with_default(&harness(), &dir.join("missing.json"), None, DEFAULT).unwrap();
        assert_eq!(decided, OllamaHost::NotUsed);
        assert!(effective.env.is_empty());
    }

    #[test]
    fn a_tree_with_another_provider_keeps_its_env() {
        let (_dir, spec) = write_tree("ollama-other-provider", "openai");
        let (effective, decided) = with_default(&harness(), &spec, None, DEFAULT).unwrap();
        assert_eq!(decided, OllamaHost::NotUsed);
        assert!(effective.env.is_empty());
    }
}
