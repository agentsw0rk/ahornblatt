//! The user tokens of an agent (F11.12, F14.37, ADR-0136): `ahornblatt-k8-ops agent user add | list |
//! remove` and the studio's Users list. The ConfigMap `ahornblatt-users` holds hashes only
//! (`sha256:<hex>`); a token exists in the result of [`add`] and nowhere else. The service
//! watches the file, so a change takes effect without a restart (from the release that has the
//! watch on; older images read it at start).
//!
//! The token format and the hash are those of `ahornblatt_server::new_user_token` and
//! `token_hash` (this crate must not depend on the server); a test of ahornblatt-studio, which
//! reaches both, guards that they stay identical.

use std::fmt;

use ahornblatt_agent_deploy::users::{USERS_MAP, Users, read_users, users_object};
use ahornblatt_k8s::kinds;
use sha2::{Digest, Sha256};

use crate::secrets::{self, Scope, SecretError};
use crate::services::Services;

/// The longest user name, as `ahornblatt_agents::memory::check_user_id` (which `Users::from_json`
/// uses) allows.
const MAX_USER_LEN: usize = 128;

/// A user's new token, handed out once. `Debug` does not show it.
pub struct Added {
    pub user: String,
    pub token: String,
}

impl fmt::Debug for Added {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Added")
            .field("user", &self.user)
            .field("token", &"<hidden>")
            .finish()
    }
}

/// New user token: `gw_` and 128 bits of randomness as hex text (as `ahornblatt_server::new_user_token`).
pub fn new_user_token() -> Result<String, SecretError> {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes)
        .map_err(|error| SecretError::Failed(format!("cannot get random bytes: {error}")))?;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(format!("gw_{hex}"))
}

/// SHA-256 of `token` as hex text (as `ahornblatt_server::token_hash`).
pub fn token_hash(token: &str) -> String {
    Sha256::digest(token.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The user names as `Users::from_json` accepts them: 1 to 128 bytes.
pub fn validate_user(user: &str) -> Result<(), SecretError> {
    if user.is_empty() || user.len() > MAX_USER_LEN {
        return Err(SecretError::Invalid(format!(
            "invalid user name: 1 to {MAX_USER_LEN} bytes allowed"
        )));
    }
    Ok(())
}

fn failed(error: impl fmt::Display) -> SecretError {
    SecretError::Failed(error.to_string())
}

async fn locate(
    services: &Services,
    scope: &Scope,
    agent: &str,
) -> Result<(String, Users), SecretError> {
    let namespace = secrets::guard(services, scope, agent, true).await?;
    let namespace = namespace.ok_or_else(|| {
        SecretError::NotFound(format!(
            "agent {agent} not found (`ahornblatt-k8-ops agent add {agent}`)"
        ))
    })?;
    let users = read_users(&services.cluster, &namespace)
        .await
        .map_err(failed)?
        .unwrap_or_default();
    Ok((namespace, users))
}

async fn write(services: &Services, namespace: &str, users: &Users) -> Result<(), SecretError> {
    services
        .cluster
        .ensure(
            &kinds::CONFIG_MAP,
            Some(namespace),
            &users_object(namespace, users),
        )
        .await
        .map(|_| ())
        .map_err(|error| failed(format!("ConfigMap {namespace}/{USERS_MAP}: {error}")))
}

/// The names of the users of an agent, sorted – never a hash.
pub async fn list(
    services: &Services,
    scope: &Scope,
    agent: &str,
) -> Result<Vec<String>, SecretError> {
    let (_, users) = locate(services, scope, agent).await?;
    Ok(users.into_keys().collect())
}

/// Gives `user` a new token: its hash is stored, the token is returned (once). A user that has a
/// token already is refused: remove it first.
pub async fn add(
    services: &Services,
    scope: &Scope,
    agent: &str,
    user: &str,
) -> Result<Added, SecretError> {
    validate_user(user)?;
    let (namespace, mut users) = locate(services, scope, agent).await?;
    if users.contains_key(user) {
        return Err(SecretError::Invalid(format!(
            "user {user} of {agent} has a token already: remove the user first (`agent user remove {agent} {user}`)"
        )));
    }
    let token = new_user_token()?;
    users.insert(user.to_owned(), format!("sha256:{}", token_hash(&token)));
    write(services, &namespace, &users).await?;
    Ok(Added {
        user: user.to_owned(),
        token,
    })
}

/// Removes `user`; a user that is not there is `NotFound`.
pub async fn remove(
    services: &Services,
    scope: &Scope,
    agent: &str,
    user: &str,
) -> Result<(), SecretError> {
    let (namespace, mut users) = locate(services, scope, agent).await?;
    if users.remove(user).is_none() {
        return Err(SecretError::NotFound(format!(
            "agent {agent} has no user {user}"
        )));
    }
    write(services, &namespace, &users).await
}
