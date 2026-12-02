//! The agent's `ahornblatt.toml` (ADR-0110) and the server token's place in it: one implementation
//! for `ahornblatt-k8-ops` (`agent add`, `agent deploy`, `--render`) and for the studio, which renders
//! the objects without ever talking to OpenBao.

use std::collections::BTreeMap;

use crate::names::TOKEN_VARIABLE;

/// The server token's key below the agent's KV prefix.
pub const TOKEN_KEY: &str = "server-token";
/// The field of the KV secret that holds the token.
pub const TOKEN_FIELD: &str = "value";

/// What the agent's `ahornblatt.toml` says about OpenBao.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenBaoSettings {
    /// OpenBao as the agents see it.
    pub address: String,
    /// Audience of the JWT-SVIDs the agents log in with.
    pub audience: String,
    /// Mount path of the JWT auth method.
    pub jwt_mount: String,
    /// Mount path of the KV v2 secrets engine.
    pub kv_mount: String,
}

impl Default for OpenBaoSettings {
    /// The defaults of `ahornblatt-k8-ops`: the service `openbao:8200` in namespace `openbao`.
    fn default() -> Self {
        Self {
            address: "http://openbao.openbao.svc:8200".to_owned(),
            audience: "openbao".to_owned(),
            jwt_mount: "jwt".to_owned(),
            kv_mount: "kv".to_owned(),
        }
    }
}

/// The OpenBao role of an agent.
pub fn role_name(agent: &str) -> String {
    format!("agent-{agent}")
}

/// The agent's folder in the KV engine.
pub fn kv_prefix(agent: &str) -> String {
    format!("agents/{agent}")
}

/// The agent's `ahornblatt.toml` (ADR-0110): the OpenBao source for its role and the mapped
/// variables (`NAME -> openbao:kv/agents/<agent>/<key>#value`).
pub fn render_config(
    settings: &OpenBaoSettings,
    agent: &str,
    variables: &BTreeMap<String, String>,
) -> String {
    let mut text = format!(
        "[credentials.openbao]\naddress = \"{}\"\nauth = {{ spiffe = {{ audience = \"{}\", role = \"{}\", mount = \"{}\" }} }}\nrefresh = \"5m\"\n\n[credentials.variables]\n",
        settings.address,
        settings.audience,
        role_name(agent),
        settings.jwt_mount
    );
    for (name, source) in variables {
        text.push_str(&format!("{name} = \"{source}\"\n"));
    }
    text
}

/// The mapped variables of an agent's `ahornblatt.toml`.
pub fn variables_of(config: &str) -> BTreeMap<String, String> {
    config
        .parse::<toml::Table>()
        .ok()
        .and_then(|table| {
            table
                .get("credentials")?
                .get("variables")?
                .as_table()
                .map(|variables| {
                    variables
                        .iter()
                        .filter_map(|(name, value)| {
                            Some((name.clone(), value.as_str()?.to_owned()))
                        })
                        .collect()
                })
        })
        .unwrap_or_default()
}

/// What the configuration says about the server token, and the text with the mapping added.
/// Nothing is read or written; OpenBao is only *referenced*.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenMapping {
    /// `<kv>/agents/<agent>/server-token` below the KV mount, as OpenBao path.
    pub path: String,
    /// `openbao:<kv>/<path>#value`: the reference the variable is mapped to.
    pub source: String,
    /// The text of `ahornblatt.toml` as the pod will read it.
    pub config: String,
    /// The variable is mapped to something else: the configuration is kept as it is.
    pub other: Option<String>,
}

impl TokenMapping {
    /// The text differs from the configuration that was given (the mapping was added).
    pub fn adds_mapping(&self, current: &str) -> bool {
        self.other.is_none() && self.config != current
    }
}

/// Maps `AHORNBLATT_SERVER_TOKEN` to the agent's server token in `config` unless it is mapped
/// already (to this or another source).
pub fn token_mapping(settings: &OpenBaoSettings, agent: &str, config: &str) -> TokenMapping {
    let mut variables = variables_of(config);
    let path = format!("{}/{TOKEN_KEY}", kv_prefix(agent));
    let source = format!("openbao:{}/{path}#{TOKEN_FIELD}", settings.kv_mount);
    let (text, other) = match variables.get(TOKEN_VARIABLE) {
        Some(other) if *other != source => (config.to_owned(), Some(other.clone())),
        Some(_) => (config.to_owned(), None),
        None => {
            variables.insert(TOKEN_VARIABLE.to_owned(), source.clone());
            (render_config(settings, agent, &variables), None)
        }
    };
    TokenMapping {
        path,
        source,
        config: text,
        other,
    }
}

/// The configuration of an agent that is not in the cluster yet: what `agent add` writes, with
/// the server token mapped as `agent deploy` does.
pub fn default_config(settings: &OpenBaoSettings, agent: &str) -> String {
    token_mapping(
        settings,
        agent,
        &render_config(settings, agent, &BTreeMap::new()),
    )
    .config
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_token_is_mapped_once_to_its_place_in_openbao() {
        let settings = OpenBaoSettings::default();
        let plain = render_config(&settings, "bot", &BTreeMap::new());

        let mapping = token_mapping(&settings, "bot", &plain);

        assert_eq!(mapping.path, "agents/bot/server-token");
        assert_eq!(mapping.source, "openbao:kv/agents/bot/server-token#value");
        assert!(
            mapping
                .config
                .contains(&format!("AHORNBLATT_SERVER_TOKEN = \"{}\"", mapping.source))
        );
        assert!(mapping.adds_mapping(&plain));
        let again = token_mapping(&settings, "bot", &mapping.config);
        assert_eq!(again.config, mapping.config);
        assert!(!again.adds_mapping(&mapping.config));
    }

    #[test]
    fn another_mapping_of_the_token_is_kept() {
        let settings = OpenBaoSettings::default();
        let mut variables = BTreeMap::new();
        variables.insert(TOKEN_VARIABLE.to_owned(), "openbao:kv/mine#v".to_owned());
        let config = render_config(&settings, "bot", &variables);

        let mapping = token_mapping(&settings, "bot", &config);

        assert_eq!(mapping.config, config);
        assert_eq!(mapping.other.as_deref(), Some("openbao:kv/mine#v"));
    }

    #[test]
    fn the_default_configuration_names_the_role_and_maps_the_token() {
        let config = default_config(&OpenBaoSettings::default(), "bot");

        assert!(config.contains("role = \"agent-bot\""));
        assert!(config.contains("openbao:kv/agents/bot/server-token#value"));
    }
}
