//! `validate <package folder>`: checks a tool package folder without building it (ADR-0118).

use std::path::Path;
use std::process::ExitCode;

use crate::output::Io;
use crate::{errln, outln};

pub fn run(io: &Io, dir: &Path) -> ExitCode {
    match ahornblatt_toolpkg::validate::check_folder(dir) {
        Ok(manifest) => {
            outln!(
                io,
                "{}: valid ({} tools)",
                dir.display(),
                manifest.tools.len()
            );
            ExitCode::SUCCESS
        }
        Err(errors) => {
            for error in errors {
                errln!(io, "{error}");
            }
            ExitCode::FAILURE
        }
    }
}
