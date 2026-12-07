//! The shared code of a tool package (ADR-0141): `src/shared.rs` is part of every tool's guest
//! crate and passes the same source checks.

use std::path::PathBuf;

use ahornblatt_sandbox::SandboxRuntime;
use ahornblatt_spec::ToolSpec;
use ahornblatt_toolbuild::{BuildError, ToolBuilder, guest_crate, guest_crate_with_shared};
use ahornblatt_tools::{ToolDescriptor, ToolRuntime};
use futures_executor::block_on;
use serde_json::json;

fn tool(code: &str) -> ToolSpec {
    ToolSpec {
        name: "shout".into(),
        description: "t".into(),
        args: json!({ "type": "object" }),
        code: code.into(),
        network: None,
    }
}

const SHARED: &str = "fn loud(text: &str) -> String { text.to_uppercase() + \"!\" }";

#[test]
fn the_guest_crate_has_the_shared_items_after_the_body_and_a_different_hash() {
    let plain = guest_crate(&tool("Ok(String::new())")).unwrap();
    let shared = guest_crate_with_shared(&tool("Ok(loud(\"a\"))"), SHARED).unwrap();
    assert!(shared.source.contains(SHARED));
    // The body stays where it was, so line numbers of compiler errors still point into it.
    assert!(shared.source.find("Ok(loud").unwrap() < shared.source.find(SHARED).unwrap());
    assert_ne!(plain.hash, shared.hash);
    assert!(!plain.source.contains("shared.rs"));
}

#[test]
fn shared_code_gets_the_same_source_checks_as_tool_code() {
    for forbidden in [
        "mod evil { }",
        "unsafe fn f() {}",
        "const A: &str = include_str!(\"/etc/passwd\");",
    ] {
        let error = guest_crate_with_shared(&tool("Ok(String::new())"), forbidden).unwrap_err();
        assert!(
            matches!(error, BuildError::ForbiddenCode { ref tool, .. } if tool == "shared.rs"),
            "{error}"
        );
    }
}

#[test]
#[ignore = "slow: builds tool code for WASM with cargo"]
fn a_tool_can_call_the_shared_functions() {
    let builder = ToolBuilder::new(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../target/toolbuild-tests"),
    );
    builder.prepare().unwrap();
    let artifact = builder
        .build_with_shared(&tool("Ok(loud(args[\"t\"].as_str().unwrap()))"), SHARED)
        .unwrap();
    let loaded = SandboxRuntime::new()
        .unwrap()
        .instantiate(
            &artifact,
            ToolDescriptor {
                name: "shout".into(),
                description: "t".into(),
                parameters: json!({ "type": "object" }),
            },
        )
        .unwrap();
    assert_eq!(
        block_on(loaded.call_json(json!({ "t": "hi" }))).unwrap(),
        "HI!"
    );
}

#[test]
#[ignore = "slow: builds tool code for WASM with cargo"]
fn a_tool_reads_the_config_the_host_sends_in_the_envelope() {
    let builder = ToolBuilder::new(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../target/toolbuild-tests"),
    );
    builder.prepare().unwrap();
    let artifact = builder
        .build(&tool(
            "Ok(format!(\"{}:{}\", args[\"t\"], config()[\"base\"]))",
        ))
        .unwrap();
    let loaded = SandboxRuntime::new()
        .unwrap()
        .instantiate(
            &artifact,
            ToolDescriptor {
                name: "shout".into(),
                description: "t".into(),
                parameters: json!({ "type": "object" }),
            },
        )
        .unwrap();
    let call = json!({ "args": { "t": "hi" }, "config": { "base": "b" } });
    assert_eq!(block_on(loaded.call_json(call)).unwrap(), "\"hi\":\"b\"");
    assert_eq!(
        block_on(loaded.call_json(json!({ "t": "x" }))).unwrap(),
        "\"x\":null"
    );
}
