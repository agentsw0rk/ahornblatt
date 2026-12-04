//! Executable scripts for tests, written so that starting them cannot fail with ETXTBSY.
//!
//! Cause of the sporadic "Text file busy (os error 26)": `fork` copies every open file descriptor of
//! the process until the child has called `exec`. When one test thread writes a script while another
//! thread is between `fork` and `exec` of its own child, that child still holds the script's write
//! descriptor, and executing the script fails with ETXTBSY. A test must never write a script and
//! mark it executable by hand (`set_permissions` with `0o755`; `cargo xtask check-arch` rejects it):
//! use [`write_script`] or [`TestDir::write_script`](crate::TestDir::write_script).

#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

/// The error number of "Text file busy".
const ETXTBSY: i32 = 26;
/// Set while the helper starts the script once to see that it can start (see [`write_script`]).
pub const PROBE_ENV: &str = "AHORNBLATT_SCRIPT_PROBE";

/// Writes `content` to `path`, marks it executable (`0o755`) and returns once it can be started.
///
/// The wait starts the script once (stdin closed, output discarded, `AHORNBLATT_SCRIPT_PROBE=1` in
/// its environment) and retries while that fails with ETXTBSY. For a shell script (`#!/bin/sh`,
/// `#!/bin/bash`, `#!/usr/bin/env sh|bash`) a first line `[ -z "${AHORNBLATT_SCRIPT_PROBE:-}" ] || exit 0`
/// is added after the shebang, so the probe leaves no trace (no log line, no side effect). A script of
/// another interpreter runs for real once, so it must be harmless when started without arguments.
///
/// # Panics
/// If the file cannot be written or still cannot be started after about two seconds of ETXTBSY.
pub fn write_script(path: impl AsRef<Path>, content: &str) {
    let path = path.as_ref();
    std::fs::write(path, with_probe_guard(content)).expect("write the script");
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
        .expect("make the script executable");
    wait_until_startable(path);
}

/// Sets the unix permission bits of `path` (a directory or a file that is no script), for tests
/// of code that must tighten or check modes.
///
/// # Panics
/// If the mode cannot be set.
pub fn set_mode(path: impl AsRef<Path>, mode: u32) {
    std::fs::set_permissions(path.as_ref(), std::fs::Permissions::from_mode(mode))
        .expect("set the mode");
}

fn with_probe_guard(content: &str) -> String {
    let guard = "[ -z \"${AHORNBLATT_SCRIPT_PROBE:-}\" ] || exit 0\n";
    match content.split_once('\n') {
        Some((shebang, rest)) if is_shell_shebang(shebang) => format!("{shebang}\n{guard}{rest}"),
        _ => content.to_owned(),
    }
}

fn is_shell_shebang(line: &str) -> bool {
    let Some(interpreter) = line.strip_prefix("#!") else {
        return false;
    };
    let mut words = interpreter.split_whitespace();
    let program = words.next().unwrap_or_default();
    let program = if program.ends_with("/env") {
        words.next().unwrap_or_default()
    } else {
        program
    };
    matches!(program.rsplit('/').next(), Some("sh" | "bash"))
}

fn wait_until_startable(script: &Path) {
    for _ in 0..100 {
        match Command::new(script)
            .env(PROBE_ENV, "1")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
        {
            Err(error) if error.raw_os_error() == Some(ETXTBSY) => {
                std::thread::sleep(Duration::from_millis(20));
            }
            // Started, or failed for another reason (a missing interpreter): not a busy file.
            _ => return,
        }
    }
    panic!("{} is still busy (ETXTBSY) after 2 s", script.display());
}
