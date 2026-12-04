//! `new <name>` (ADR-0124): scaffolds a tool package folder that builds, validates and packs as it
//! is – manifest with the metadata fields, one example tool, its test, a README and a CI workflow.
//! The files come from `ahornblatt_toolpkg::scaffold`, which the studio uses as well.

use std::path::{Path, PathBuf};

use ahornblatt_toolpkg::scaffold::{scaffold, write_files};

use crate::outln;
use crate::output::Io;

/// Writes the scaffold of `name` into `dir` (default `./<name>`), which must not exist or be
/// empty.
pub fn run(io: &Io, name: &str, tool: &str, dir: Option<&Path>) -> Result<(), String> {
    let files = scaffold(name, tool)?;
    let dir: PathBuf = dir.map_or_else(|| PathBuf::from(name), Path::to_path_buf);
    write_files(&dir, &files)?;
    outln!(
        io,
        "{}: new tool package `{name}` with the tool `{tool}`",
        dir.display()
    );
    outln!(
        io,
        "next: cd {} && ahornblatt-tools validate . && ahornblatt-tools pack .",
        dir.display()
    );
    Ok(())
}
