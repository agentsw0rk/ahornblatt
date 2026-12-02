//! `secret set | get | list | delete`: the values of an agent at `<kv>/agents/<agent>/<key>`, field
//! `value` (ADR-0120 decision 5). A value is read from stdin or a hidden prompt and never
//! printed; errors name agent and key only. The logic is `ahornblatt_cluster_setup::secrets`
//! (shared with the studio); this program asks for the value and words the lines.

use ahornblatt_cluster_setup::secrets::{self, FIELD, Scope};
use serde_json::{Value, json};

use crate::agent::CONFIG_MAP;
use crate::cli::SecretCommand;
use crate::io::Io;
use crate::report;
use crate::services::Services;

pub async fn run(
    services: &Services,
    io: &mut Io<'_>,
    command: SecretCommand,
) -> Result<(), String> {
    match command {
        SecretCommand::Set {
            agent,
            key,
            variable,
        } => set(services, io, &agent, &key, variable).await,
        SecretCommand::List { agent, json } => list(services, io, &agent, json).await,
        SecretCommand::Get { agent, key, reveal } => get(services, io, &agent, &key, reveal).await,
        SecretCommand::Delete { agent, key } => delete(services, io, &agent, &key).await,
    }
}

async fn set(
    services: &Services,
    io: &mut Io<'_>,
    agent: &str,
    key: &str,
    variable: Option<String>,
) -> Result<(), String> {
    // Everything that can be checked is checked before the secret is asked for or written.
    let foreign = variable
        .clone()
        .filter(|name| !secrets::is_ahornblatt_variable(name));
    let plan = secrets::plan_set(services, &Scope::Operator, agent, key, variable).await?;
    if let Some(name) = foreign {
        io.error(&format!(
            "note: {name} is not a variable of ahornblatt; the agent reads it only if its spec uses ${{{name}}} (or lists it in builtin_tools.command.env)"
        ));
    }
    let value = io.read_secret(&format!("Value for {agent}/{key} (hidden): "))?;
    let written = plan.write(services, &value).await?;
    io.line(&format!(
        "secret {}/{}#{FIELD}: stored (version {}, {} bytes)",
        written.mount, written.path, written.version, written.bytes
    ));
    if let Some(mapping) = written.mapping {
        io.line(&format!(
            "variable {} -> {} in {}/{CONFIG_MAP}: {}",
            mapping.variable,
            mapping.source,
            mapping.namespace,
            report::k8s(mapping.outcome)
        ));
    }
    Ok(())
}

async fn list(services: &Services, io: &mut Io<'_>, agent: &str, json: bool) -> Result<(), String> {
    let rows: Vec<Value> = secrets::list(services, &Scope::Operator, agent, false)
        .await?
        .into_iter()
        .map(|row| json!({"key": row.key, "version": row.version}))
        .collect();
    if json {
        io.line(&Value::Array(rows).to_string());
    } else if rows.is_empty() {
        io.line(&format!("no secrets for agent {agent}"));
    } else {
        for row in rows {
            io.line(&format!(
                "{}  version {}",
                row["key"].as_str().unwrap_or(""),
                row["version"].as_u64().unwrap_or(0)
            ));
        }
    }
    Ok(())
}

/// The value of a secret on stdout and nothing else; the one place where a value is printed
/// (ADR-0121 decision 4), so it needs `--reveal`. Errors name agent and key only.
async fn get(
    services: &Services,
    io: &mut Io<'_>,
    agent: &str,
    key: &str,
    reveal: bool,
) -> Result<(), String> {
    crate::agent::validate_name(agent)?;
    secrets::validate_key(key)?;
    if !reveal {
        return Err(format!(
            "this prints the value of secret {agent}/{key}: add --reveal if you want that"
        ));
    }
    io.value(&secrets::read_value(services, agent, key).await?);
    Ok(())
}

async fn delete(
    services: &Services,
    io: &mut Io<'_>,
    agent: &str,
    key: &str,
) -> Result<(), String> {
    let deleted = secrets::delete(services, &Scope::Operator, agent, key, false).await?;
    io.line(&format!(
        "secret {}/{}: deleted (all versions)",
        deleted.mount, deleted.path
    ));
    Ok(())
}
