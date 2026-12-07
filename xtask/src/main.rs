//! `cargo xtask <command>` – development tools.

use std::process::ExitCode;

use xtask::check::{Command, Mode, full_plan, run};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match xtask::check::parse_args(&args) {
        Ok(Command::CheckArch) => check_arch(),
        Ok(Command::Check(Mode::Full)) => match xtask::arch::workspace_root() {
            Ok(root) => guarded(&root, |root| run(&full_plan(), root)),
            Err(error) => fail(&error),
        },
        Ok(Command::Check(Mode::Affected { base })) => match xtask::check::affected(&base) {
            Ok((root, plan)) => guarded(&root, |root| run(&plan, root)),
            Err(error) => fail(&error),
        },
        Err(usage) => fail(&usage),
    }
}

fn check_arch() -> ExitCode {
    match xtask::arch::workspace_violations() {
        Ok((count, violations)) => {
            if violations.is_empty() {
                println!("Architecture ok: {count} crates checked.");
                ExitCode::SUCCESS
            } else {
                eprintln!("Architecture violations (ADR-0016):");
                for violation in violations {
                    eprintln!("  - {violation}");
                }
                ExitCode::FAILURE
            }
        }
        Err(error) => fail(&error),
    }
}

/// Runs the check only when every source file is tracked (fails before cargo starts).
fn guarded(root: &std::path::Path, check: impl FnOnce(&std::path::Path) -> bool) -> ExitCode {
    match xtask::check::require_tracked_sources(root) {
        Ok(()) => exit_code(check(root)),
        Err(message) => fail(&message),
    }
}

fn exit_code(success: bool) -> ExitCode {
    if success {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn fail(message: &str) -> ExitCode {
    eprintln!("{message}");
    ExitCode::FAILURE
}
