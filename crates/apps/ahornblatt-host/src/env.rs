//! Values from the environment in specs (`${VAR}` in headers of MCP servers and A2A agents).

use crate::config::{Env, ProcessEnv};

/// Replaces `${VAR}` with the value of the environment variable of the process; a missing
/// variable is an error.
pub fn expand(value: &str) -> Result<String, String> {
    expand_with(value, &ProcessEnv)
}

/// Replaces `${VAR}` with the value of the variable in `env`; a missing variable is an error.
pub fn expand_with(value: &str, env: &dyn Env) -> Result<String, String> {
    let mut expanded = String::new();
    let mut rest = value;
    while let Some(start) = rest.find("${") {
        let end = rest[start..]
            .find('}')
            .ok_or_else(|| format!("`${{` without `}}` in '{value}'"))?;
        let variable = &rest[start + 2..start + end];
        let replacement = env
            .var(variable)
            .ok_or_else(|| format!("missing environment variable {variable}"))?;
        expanded.push_str(&rest[..start]);
        expanded.push_str(&replacement);
        rest = &rest[start + end + 1..];
    }
    expanded.push_str(rest);
    Ok(expanded)
}

/// A header value with its placeholders resolved: `${VAR}` as in [`expand_with`] and
/// `${basic:USER:PASSWORD}` (ADR-0135), which becomes `Basic base64(user:password)` from the two
/// variables. `secrets` are the values that must never be shown (the raw user and password, the
/// base64 form and every `${VAR}` value).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpandedHeader {
    /// The value to send.
    pub value: String,
    /// What a mask must hide.
    pub secrets: Vec<String>,
}

/// Resolves the placeholders of a header value from `env`; a missing variable is an error that
/// names it (never its value).
pub fn expand_header_with(value: &str, env: &dyn Env) -> Result<ExpandedHeader, String> {
    use base64::Engine;

    let mut expanded = String::new();
    let mut secrets = Vec::new();
    let mut rest = value;
    while let Some(start) = rest.find("${") {
        let end = rest[start..]
            .find('}')
            .ok_or_else(|| format!("`${{` without `}}` in '{value}'"))?;
        let inner = &rest[start + 2..start + end];
        let lookup = |variable: &str| {
            env.var(variable)
                .ok_or_else(|| format!("missing environment variable {variable}"))
        };
        expanded.push_str(&rest[..start]);
        if let Some(pair) = inner.strip_prefix("basic:") {
            let (user, password) = pair.split_once(':').ok_or_else(|| {
                "`${basic:…}` needs two variable names: `${basic:USER:PASSWORD}`".to_owned()
            })?;
            let (user, password) = (lookup(user)?, lookup(password)?);
            let encoded =
                base64::engine::general_purpose::STANDARD.encode(format!("{user}:{password}"));
            expanded.push_str(&format!("Basic {encoded}"));
            secrets.extend([user, password, encoded]);
        } else {
            let replacement = lookup(inner)?;
            expanded.push_str(&replacement);
            secrets.push(replacement);
        }
        rest = &rest[start + end + 1..];
    }
    expanded.push_str(rest);
    Ok(ExpandedHeader {
        value: expanded,
        secrets,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::MapEnv;

    #[test]
    fn a_basic_placeholder_becomes_a_basic_authorization_value() {
        let env = MapEnv::new([("USER_NAME", "anna"), ("USER_PASS", "s3cret")]);
        let header = expand_header_with("${basic:USER_NAME:USER_PASS}", &env).unwrap();
        assert_eq!(header.value, "Basic YW5uYTpzM2NyZXQ=");
        assert!(header.secrets.contains(&"s3cret".to_owned()));
        assert!(header.secrets.contains(&"YW5uYTpzM2NyZXQ=".to_owned()));
    }

    #[test]
    fn plain_and_basic_placeholders_can_be_mixed_with_text() {
        let env = MapEnv::new([("A", "x"), ("B", "y"), ("T", "tok")]);
        let header = expand_header_with("Bearer ${T}", &env).unwrap();
        assert_eq!(header.value, "Bearer tok");
        assert_eq!(header.secrets, ["tok"]);
        assert_eq!(expand_header_with("plain", &env).unwrap().value, "plain");
        assert!(
            expand_header_with("${basic:A:B}", &env)
                .unwrap()
                .value
                .starts_with("Basic ")
        );
    }

    #[test]
    fn a_missing_variable_is_named_and_a_broken_basic_placeholder_is_an_error() {
        let env = MapEnv::new([("USER_NAME", "anna")]);
        assert_eq!(
            expand_header_with("${basic:USER_NAME:USER_PASS}", &env).unwrap_err(),
            "missing environment variable USER_PASS"
        );
        assert!(
            expand_header_with("${basic:ONLY}", &env)
                .unwrap_err()
                .contains("needs two variable names")
        );
        assert!(
            expand_header_with("a ${b", &env)
                .unwrap_err()
                .contains("without")
        );
    }

    #[test]
    fn replaces_variables_from_the_given_environment() {
        let env = MapEnv::new([("TOKEN", "abc"), ("EMPTY", "")]);
        assert_eq!(
            expand_with("Bearer ${TOKEN}${EMPTY}!", &env).unwrap(),
            "Bearer abc!"
        );
        assert_eq!(expand_with("plain", &env).unwrap(), "plain");
    }

    #[test]
    fn a_missing_variable_and_an_open_brace_are_errors() {
        let env = MapEnv::default();
        assert_eq!(
            expand_with("${NOPE}", &env).unwrap_err(),
            "missing environment variable NOPE"
        );
        assert_eq!(
            expand_with("a ${b", &env).unwrap_err(),
            "`${` without `}` in 'a ${b'"
        );
    }
}
