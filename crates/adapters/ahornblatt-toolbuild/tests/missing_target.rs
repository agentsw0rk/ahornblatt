//! The wasm32 target is missing from the Rust toolchain: the compiler's own message ("can't find
//! crate for `core`") is explained with what to run. A stand-in for cargo (through the isolation
//! wrapper) prints rustc's message, so no real toolchain state is needed.

use std::os::unix::fs::PermissionsExt;

use ahornblatt_spec::ToolSpec;
use ahornblatt_toolbuild::{BuildError, ToolBuilder, target_installed_in};
use serde_json::json;

fn noop() -> ToolSpec {
    ToolSpec {
        name: "noop".into(),
        description: "Does nothing".into(),
        args: json!({ "type": "object" }),
        code: "Ok(String::new())".into(),
    }
}

/// A builder whose cargo fails with `message`, in a cache that counts as prepared.
fn failing_with(name: &str, message: &str) -> (ahornblatt_test::TestDir, ToolBuilder) {
    let cache = ahornblatt_test::TestDir::new(name);
    std::fs::write(cache.path().join("Cargo.lock"), "").unwrap();
    let wrapper = vec![
        "sh".to_string(),
        "-c".to_string(),
        "printf '%s\\n' \"$0\" >&2; exit 101".to_string(),
        message.to_string(),
    ];
    let builder = ToolBuilder::new(cache.path()).with_wrapper(wrapper);
    (cache, builder)
}

#[test]
fn a_build_without_the_wasm_target_says_what_to_install() {
    let (_cache, builder) = failing_with(
        "missing-target",
        "error[E0463]: can't find crate for `core`",
    );

    let error = builder.build(&noop()).unwrap_err();

    assert!(matches!(error, BuildError::Compile { .. }), "{error:?}");
    let text = error.to_string();
    assert!(text.contains("can't find crate for `core`"), "{text}");
    assert!(
        text.contains("rustup target add wasm32-unknown-unknown"),
        "{text}"
    );
    assert!(text.contains("Homebrew"), "{text}");
}

#[test]
fn other_compile_errors_get_no_hint() {
    let (_cache, builder) = failing_with("other-error", "error: expected one of `;`");

    let text = builder.build(&noop()).unwrap_err().to_string();

    assert!(text.contains("expected one of"), "{text}");
    assert!(!text.contains("rustup"), "{text}");
}

#[test]
fn the_target_is_installed_when_the_sysroot_of_rustc_has_it() {
    let dir = ahornblatt_test::TestDir::new("sysroot-probe");
    let sysroot = dir.path().join("sysroot");
    let rustc = dir.path().join("rustc");
    std::fs::write(&rustc, format!("#!/bin/sh\necho '{}'\n", sysroot.display())).unwrap();
    std::fs::set_permissions(&rustc, std::fs::Permissions::from_mode(0o755)).unwrap();
    let rustc = rustc.to_str().unwrap();

    assert_eq!(target_installed_in(rustc), Some(false));

    std::fs::create_dir_all(sysroot.join("lib/rustlib/wasm32-unknown-unknown")).unwrap();
    assert_eq!(target_installed_in(rustc), Some(true));
}

#[test]
fn without_rustc_nothing_is_known_about_the_target() {
    assert_eq!(target_installed_in("/no/such/rustc"), None);
}

#[test]
fn the_diagnostics_that_callers_print_themselves_carry_the_hint() {
    let cache = ahornblatt_test::TestDir::new("missing-target-json");
    std::fs::write(cache.path().join("Cargo.lock"), "").unwrap();
    let message = r#"{"reason":"compiler-message","message":{"level":"error","message":"can't find crate for `core`","spans":[]}}"#;
    let wrapper = vec![
        "sh".to_string(),
        "-c".to_string(),
        "printf '%s\\n' \"$0\"; exit 101".to_string(),
        message.to_string(),
    ];
    let builder = ToolBuilder::new(cache.path()).with_wrapper(wrapper);

    let error = builder.build(&noop()).unwrap_err();

    let BuildError::Compile { diagnostics, .. } = &error else {
        panic!("{error:?}");
    };
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert!(
        diagnostics[0]
            .message
            .contains("rustup target add wasm32-unknown-unknown"),
        "{diagnostics:?}"
    );
    assert_eq!(
        error.to_string().matches("rustup target add").count(),
        1,
        "{error}"
    );
}
