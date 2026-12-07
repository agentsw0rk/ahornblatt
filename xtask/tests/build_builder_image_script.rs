//! Dry runs of scripts/build-builder-image.sh (no network, no kubectl).

use std::path::Path;
use std::process::Command;

fn dry_run_manifest() -> String {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/build-builder-image.sh");
    let out = Command::new("bash")
        .arg(script)
        .args([
            "cluster",
            "--image",
            "registry.example.invalid/ahornblatt-builder:0.1.0",
            "--version",
            "0.1.0",
            "--dry-run",
        ])
        .output()
        .expect("bash runs");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn context_dir_streams_the_tree_as_tar_stdin_without_github() {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/build-builder-image.sh");
    let out = Command::new("bash")
        .arg(script)
        .args([
            "cluster",
            "--image",
            "registry.example.invalid/ahornblatt-builder:0.3.4-dev",
            "--version",
            "0.3.4-dev",
            "--context-dir",
            "/tmp/ctx",
            "--dry-run",
        ])
        .output()
        .expect("bash runs");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    for want in [
        "tar://stdin",
        "AHORNBLATT_VERSION=0.3.4-dev",
        "--destination=registry.example.invalid/ahornblatt-builder:0.3.4-dev",
        "--push-retry=3",
        "ahornblatt-builds",
    ] {
        assert!(said.contains(want), "{want} missing in:\n{said}");
    }
    assert!(!said.contains("git://"), "{said}");
    assert!(!said.contains("github.com"), "{said}");
}

#[test]
fn context_dir_needs_a_version() {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/build-builder-image.sh");
    let out = Command::new("bash")
        .arg(script)
        .args([
            "cluster",
            "--image",
            "r.invalid/b:1",
            "--context-dir",
            "/tmp/x",
            "--dry-run",
        ])
        .output()
        .expect("bash runs");
    assert!(!out.status.success());
}

#[test]
fn the_cluster_job_retries_downloads_extraction_and_push() {
    let manifest = dry_run_manifest();
    for flag in [
        "--image-download-retry=3",
        "--image-fs-extract-retry=3",
        "--push-retry=3",
    ] {
        assert!(manifest.contains(flag), "{flag} missing in:\n{manifest}");
    }
}
