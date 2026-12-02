//! `agent token rotate` (F14.37): the server token of an agent. The logic is
//! `ahornblatt_cluster_setup::server_token` (shared with the studio); this program words the lines.
//! The token is never printed.
//!
//! `agent user add | list | remove`: the user tokens (`ahornblatt_cluster_setup::users`); `add` prints
//! the new token once.

use ahornblatt_cluster_setup::secrets::Scope;
use ahornblatt_cluster_setup::{server_token, users};

use crate::cli::{TokenCommand, UserCommand};
use crate::io::Io;
use crate::services::Services;

pub async fn token(
    services: &Services,
    io: &mut Io<'_>,
    command: TokenCommand,
) -> Result<(), String> {
    match command {
        TokenCommand::Rotate { agent } => {
            let rotated = server_token::rotate(services, &Scope::Operator, &agent).await?;
            io.line(&format!(
                "server token {}/{}: rotated (version {})",
                services.settings.kv_mount, rotated.path, rotated.version
            ));
            io.line(&format!("note: {}", server_token::TAKES_EFFECT));
            io.line(&format!(
                "read it with: ahornblatt-k8-ops secret get {agent} server-token --reveal"
            ));
            Ok(())
        }
    }
}

pub async fn user(
    services: &Services,
    io: &mut Io<'_>,
    command: UserCommand,
) -> Result<(), String> {
    let scope = Scope::Operator;
    match command {
        UserCommand::Add { agent, user } => {
            let added = users::add(services, &scope, &agent, &user).await?;
            io.line(&format!("user {} of {agent} added", added.user));
            io.line(&format!("token: {}", added.token));
            io.line("this is the only time the token is shown: only its hash is stored");
            io.line("a running agent that watches its users file takes it within seconds; an agent of an older release after its next restart");
        }
        UserCommand::List { agent } => {
            let names = users::list(services, &scope, &agent).await?;
            if names.is_empty() {
                io.line(&format!("{agent} has no users"));
            }
            for name in names {
                io.line(&name);
            }
        }
        UserCommand::Remove { agent, user } => {
            users::remove(services, &scope, &agent, &user).await?;
            io.line(&format!("user {user} of {agent} removed"));
        }
    }
    Ok(())
}
