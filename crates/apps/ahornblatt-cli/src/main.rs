//! The `ahornblatt` binary: parses the command line and hands it to the library.

use ahornblatt_cli::{Cli, Io, dispatch};
use clap::Parser;

fn main() -> std::process::ExitCode {
    dispatch(Cli::parse(), &Io::stdio())
}
