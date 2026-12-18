//! `ahornblatt delegation-probe serve`: the probe of ADR-0144 – a service that shows, call by
//! call, whether the caller's workload identity and the person's Txn-Token are valid. No model.

use std::process::ExitCode;
use std::sync::Arc;

use ahornblatt_host::config::{Env, ProcessEnv, SpiffeServiceConfig};

use crate::cli::DelegationProbeCommand;
use crate::output::{Io, report};

/// Runs a `delegation-probe` subcommand.
pub fn run(io: &Io, command: DelegationProbeCommand) -> ExitCode {
    match command {
        DelegationProbeCommand::Serve {
            mtls_port,
            health_port,
            page_port,
        } => report(io, serve(mtls_port, health_port, page_port)),
    }
}

fn serve(mtls_port: Option<u16>, health_port: u16, page_port: u16) -> Result<(), String> {
    let env: Arc<dyn Env> = Arc::new(ProcessEnv);
    let mut settings = SpiffeServiceConfig::from_env(&*env)?;
    if settings.identity_url.is_none() {
        return Err(
            "ahornblatt delegation-probe serve needs the identity service: AHORNBLATT_IDENTITY_URL is not set"
                .into(),
        );
    }
    if let Some(port) = mtls_port {
        settings.port = port;
    }
    let runtime = crate::errors::runtime()?;
    runtime.block_on(async {
        let identity = ahornblatt_host::spiffe::workload(&*env).await?.ok_or(
            "ahornblatt delegation-probe serve needs a workload identity: SPIFFE_ENDPOINT_SOCKET is not set",
        )?;
        let client = ahornblatt_host::identity::agent_client(&settings, Arc::clone(&identity))?
            .ok_or("AHORNBLATT_IDENTITY_URL is not set")?;
        ahornblatt_server::probe::serve_probe(client, identity, &settings, health_port, page_port)
            .await
    })
}
