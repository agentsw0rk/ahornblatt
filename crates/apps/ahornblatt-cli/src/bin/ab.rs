//! The `ab` binary: the short alias of `ahornblatt` (ADR-0139), the same entry point.

use ahornblatt_cli::{Cli, Io, dispatch};
use clap::Parser;

fn main() -> std::process::ExitCode {
    dispatch(Cli::parse(), &Io::stdio())
}
