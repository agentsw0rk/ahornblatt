//! The pod's environment: `--env NAME=VALUE` and the `env` of a harness go through one check.

use std::collections::BTreeMap;

use crate::names::{
    EVENTS_SWITCH, IDENTITY_SPIFFE_ID_VARIABLE, IDENTITY_URL_VARIABLE, RESERVED, RESERVED_OTEL,
};

/// The `(name, value)` pairs of `--env` and the warnings about them.
pub type ParsedEnv = (Vec<(String, String)>, Vec<String>);

/// `--env NAME=VALUE` split and checked against the variables mapped to OpenBao and the ones
/// `deploy` sets itself. The second part holds warnings.
pub fn parse_env(
    env: &[String],
    mapped: &BTreeMap<String, String>,
    otel: bool,
    events: bool,
) -> Result<ParsedEnv, String> {
    let mut values: BTreeMap<String, String> = BTreeMap::new();
    let mut warnings = Vec::new();
    for entry in env {
        let (name, value) = entry
            .split_once('=')
            .ok_or_else(|| format!("--env takes NAME=VALUE, not '{entry}'"))?;
        let valid = name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if !valid {
            return Err(format!(
                "'{name}' is not an environment variable name (letters, digits and '_')"
            ));
        }
        if mapped.contains_key(name) {
            return Err(format!(
                "{name} is mapped to a secret in OpenBao in the agent's configuration: it cannot also be set with --env"
            ));
        }
        if [IDENTITY_URL_VARIABLE, IDENTITY_SPIFFE_ID_VARIABLE].contains(&name) {
            return Err(format!(
                "{name} is set by `agent deploy --identity`; use --identity instead of --env"
            ));
        }
        if RESERVED.contains(&name) {
            return Err(format!(
                "{name} is set by `agent deploy`; --env cannot set it"
            ));
        }
        if otel && RESERVED_OTEL.contains(&name) {
            return Err(format!(
                "{name} is set by `agent deploy --otel`; use --otel-endpoint instead of --env"
            ));
        }
        if events && name == EVENTS_SWITCH {
            return Err(format!(
                "{name} is set by `agent deploy --events`; remove one of them"
            ));
        }
        if values.insert(name.to_owned(), value.to_owned()).is_some() {
            return Err(format!("--env {name} is given twice"));
        }
        if !ahornblatt_config::VARIABLES
            .iter()
            .any(|known| known.name == name)
        {
            warnings.push(format!(
                "warning: {name} is not a configuration variable of ahornblatt; it is set in the pod anyway"
            ));
        }
    }
    Ok((values.into_iter().collect(), warnings))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(entries: &[&str]) -> Vec<String> {
        entries.iter().map(|entry| (*entry).to_owned()).collect()
    }

    #[test]
    fn values_are_sorted_and_an_unknown_variable_is_a_warning() {
        let (values, warnings) = parse_env(
            &env(&["B=2", "A=1", "NOT_A_AHORNBLATT_VARIABLE=x"]),
            &BTreeMap::new(),
            false,
            false,
        )
        .unwrap();

        assert_eq!(values[0], ("A".to_owned(), "1".to_owned()));
        assert_eq!(values.len(), 3);
        assert!(
            warnings
                .iter()
                .any(|w| w.contains("NOT_A_AHORNBLATT_VARIABLE"))
        );
    }

    #[test]
    fn reserved_mapped_and_duplicate_names_are_refused() {
        let mut mapped = BTreeMap::new();
        mapped.insert("SECRET".to_owned(), "openbao:x#y".to_owned());
        for (entries, text) in [
            (vec!["SERVER_PORT=1"], "set by `agent deploy`"),
            (vec!["SECRET=1"], "mapped to a secret"),
            (vec!["A=1", "A=2"], "given twice"),
            (vec!["1A=1"], "not an environment variable name"),
        ] {
            let error = parse_env(&env(&entries), &mapped, false, false).unwrap_err();
            assert!(error.contains(text), "{error}");
        }
    }
}
