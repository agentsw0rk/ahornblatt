//! Scripts of tests start at once, also while other threads fork (ETXTBSY).
#![cfg(unix)]

use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ahornblatt_test::TestDir;

#[test]
fn a_written_script_is_executable_and_runs() {
    let dir = TestDir::new("script-runs");

    let script = dir.write_script("hello", "#!/bin/sh\necho hello \"$1\"\n");

    let out = Command::new(&script).arg("world").output().unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout), "hello world\n");
}

#[test]
fn starting_the_script_to_wait_for_it_leaves_no_trace() {
    let dir = TestDir::new("script-probe");
    let log = dir.join("calls.log");

    let script = dir.write_script(
        "logging",
        &format!("#!/bin/sh\necho started >> '{}'\n", log.display()),
    );

    assert!(!log.exists(), "the wait must not run the script's body");
    Command::new(&script).status().unwrap();
    assert_eq!(std::fs::read_to_string(&log).unwrap(), "started\n");
}

#[test]
fn scripts_start_while_other_threads_fork() {
    let dir = TestDir::new("script-fork");
    let stop = Arc::new(AtomicBool::new(false));
    let forkers: Vec<_> = (0..4)
        .map(|_| {
            let stop = Arc::clone(&stop);
            std::thread::spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    let _ = Command::new("true").status();
                }
            })
        })
        .collect();

    for n in 0..200 {
        let script = dir.write_script(&format!("s{n}"), "#!/bin/sh\nexit 0\n");
        let status = Command::new(&script)
            .status()
            .expect("a written script starts");
        assert!(status.success());
    }

    stop.store(true, Ordering::Relaxed);
    for forker in forkers {
        forker.join().unwrap();
    }
}

#[test]
fn set_mode_sets_the_bits() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TestDir::new("script-mode");

    ahornblatt_test::set_mode(dir.path(), 0o755);

    assert_eq!(
        std::fs::metadata(dir.path()).unwrap().permissions().mode() & 0o777,
        0o755
    );
}
