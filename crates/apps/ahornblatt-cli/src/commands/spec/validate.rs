//! `ahornblatt spec validate <file>`: check errors, unknown providers and warnings over the whole
//! agent tree – the spec and its local sub-agents (ADR-0080, ADR-0115).

use std::path::Path;
use std::process::ExitCode;

use crate::output::{Io, errln, outln, report};

/// `ahornblatt spec validate <file>`.
pub fn run(io: &Io, file: &Path) -> ExitCode {
    match ahornblatt_host::agent_tree::read(file) {
        Ok(tree) => {
            for warning in tree.warnings() {
                errln!(io, "{warning}");
            }
            // `worker_spec` entries against the envelopes of the workspace (ADR-0142 stage 5).
            match ahornblatt_host::agent_tree::check_worker_specs_in_workspace(file, &tree) {
                Ok(problems) if problems.is_empty() => {}
                Ok(problems) => return report(io, Err(problems.join("\n"))),
                Err(error) => return report(io, Err(error)),
            }
            // The network bound of the tool policy (ADR-0135), like the loader applies it.
            let config = ahornblatt_host::config::RegistryConfig::from_env(
                &ahornblatt_host::config::ProcessEnv,
            );
            match tree.network_policy_violations(&config) {
                Ok(violations) if violations.is_empty() => {}
                Ok(violations) => return report(io, Err(violations.join("\n"))),
                Err(error) => return report(io, Err(error)),
            }
            outln!(io, "{}: valid", file.display());
            ExitCode::SUCCESS
        }
        Err(failure) => {
            for warning in &failure.warnings {
                errln!(io, "{warning}");
            }
            report(io, Err(failure.to_string()))
        }
    }
}
