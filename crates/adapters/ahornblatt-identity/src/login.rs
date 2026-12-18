//! What a person's sign-in is made against, shared by `ahornblatt login` (CLI) and the studio's
//! Entra sign-in (ADR-0111 addendum 2026-12-08): the settings, the scope with `offline_access`,
//! the display claims of an access token and the settings of the CLI's cache file `login.json`.

use std::path::{Path, PathBuf};

use crate::device::{DeviceEndpoints, DeviceLogin};
use crate::jose::peek_claims;

/// Entra ID's authority when none is named.
pub const DEFAULT_AUTHORITY: &str = "https://login.microsoftonline.com";
/// The file of the CLI's cached tokens, in the config directory.
pub const CACHE_FILE: &str = "login.json";

/// What a login is made against.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginSettings {
    pub authority: String,
    pub tenant: String,
    pub client_id: String,
    pub scope: String,
}

impl LoginSettings {
    /// The device code login of these settings (scope with `offline_access`).
    pub fn device_login(&self) -> Result<DeviceLogin, String> {
        DeviceLogin::new(
            DeviceEndpoints::entra(&self.authority, &self.tenant),
            &self.client_id,
            &request_scope(&self.scope),
        )
    }
}

/// The API scope plus `offline_access`, so that a refresh token comes back.
pub fn request_scope(scope: &str) -> String {
    if scope
        .split_whitespace()
        .any(|part| part == "offline_access")
    {
        scope.to_owned()
    } else {
        format!("{scope} offline_access")
    }
}

/// Who an access token names, from its unverified claims: for display only, never for a decision.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PersonClaims {
    pub name: Option<String>,
    pub upn: Option<String>,
    pub oid: Option<String>,
}

/// `None` when the token is not a JWT.
pub fn person_claims(token: &str) -> Option<PersonClaims> {
    let claims = peek_claims(token)?;
    let text = |name: &str| claims[name].as_str().map(str::to_owned);
    Some(PersonClaims {
        name: text("name"),
        upn: text("upn").or_else(|| text("preferred_username")),
        oid: text("oid"),
    })
}

/// The config directory of the CLI: `AHORNBLATT_CONFIG_DIR`, `$XDG_CONFIG_HOME/ahornblatt`,
/// `~/.config/ahornblatt`.
pub fn default_config_dir() -> Option<PathBuf> {
    let var = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
    if let Some(dir) = var("AHORNBLATT_CONFIG_DIR") {
        return Some(PathBuf::from(dir));
    }
    if let Some(dir) = var("XDG_CONFIG_HOME") {
        return Some(PathBuf::from(dir).join("ahornblatt"));
    }
    var("HOME").map(|home| PathBuf::from(home).join(".config").join("ahornblatt"))
}

/// The settings of the CLI's cache file in `dir` (never its tokens); `None` without a usable file.
pub fn cached_settings(dir: &Path) -> Option<LoginSettings> {
    let text = std::fs::read_to_string(dir.join(CACHE_FILE)).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    let field = |name: &str| value[name].as_str().map(str::to_owned);
    Some(LoginSettings {
        authority: field("authority")?,
        tenant: field("tenant")?,
        client_id: field("client_id")?,
        scope: field("scope")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_access_is_added_once() {
        assert_eq!(request_scope("api://x/a"), "api://x/a offline_access");
        assert_eq!(
            request_scope("api://x/a offline_access"),
            "api://x/a offline_access"
        );
    }

    #[test]
    fn the_settings_of_a_cache_file_are_read_without_its_tokens() {
        let dir = ahornblatt_test::TestDir::new("login-cache");
        assert_eq!(cached_settings(dir.path()), None);
        std::fs::write(
            dir.join(CACHE_FILE),
            r#"{"authority":"https://a","tenant":"t","client_id":"c","scope":"s","access_token":"x","expires_at":1}"#,
        )
        .unwrap();
        assert_eq!(
            cached_settings(dir.path()),
            Some(LoginSettings {
                authority: "https://a".into(),
                tenant: "t".into(),
                client_id: "c".into(),
                scope: "s".into()
            })
        );
    }

    #[test]
    fn a_token_that_is_no_jwt_names_nobody() {
        assert_eq!(person_claims("not-a-jwt"), None);
    }
}
