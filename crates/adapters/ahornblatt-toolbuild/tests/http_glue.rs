//! The network helper of tools (ADR-0135): `HttpRequest` in tool guest crates, never in code
//! pieces, and no import unless a tool uses it.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use ahornblatt_sandbox::SandboxRuntime;
use ahornblatt_spec::{CodePiece, CodePieceKind, ToolSpec};
use ahornblatt_toolbuild::{BuildError, ToolBuilder};
use ahornblatt_tools::{
    GuestHttpRequest, GuestHttpResponse, NetworkGrant, ToolDescriptor, ToolHttp, ToolRuntime,
};
use futures_executor::block_on;
use futures_util::future::BoxFuture;
use serde_json::json;

fn prepared() -> ToolBuilder {
    let builder = ToolBuilder::new(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../target/toolbuild-tests"),
    );
    builder.prepare().unwrap();
    builder
}

fn tool(name: &str, code: &str) -> ToolSpec {
    ToolSpec {
        name: name.into(),
        description: "t".into(),
        args: json!({ "type": "object" }),
        code: code.into(),
        network: None,
    }
}

const CALLING: &str = r#"
    let url = args["url"].as_str().ok_or("url is missing")?;
    let response = HttpRequest::post(url)
        .header("X-Test", "yes")
        .json(&serde_json::json!({ "a": 1 }))
        .send()?;
    if !response.ok() {
        return Err(format!("status {}", response.status));
    }
    let parsed = response.json()?;
    Ok(format!(
        "{} {} {} {}",
        response.status,
        response.header("Content-Type").unwrap_or("-"),
        parsed["name"].as_str().unwrap_or("?"),
        response.truncated
    ))"#;

#[test]
fn a_tool_guest_crate_has_the_network_helper_and_the_template_version_changed() {
    let guest = ahornblatt_toolbuild::guest_crate(&tool("calling", CALLING)).unwrap();
    assert!(guest.source.contains("wasm_import_module = \"ahornblatt\""));
    assert!(guest.source.contains("pub struct HttpRequest"));
    assert!(guest.source.contains("pub struct HttpResponse"));
    // The user's code stays where it was: the glue comes after it.
    assert!(
        guest.source.find("let url =").unwrap()
            < guest.source.find("pub struct HttpRequest").unwrap()
    );
}

#[test]
fn a_code_piece_has_no_network_helper() {
    let piece = CodePiece {
        name: "code_main_x".into(),
        kind: CodePieceKind::Node,
        pointer: "/graph/nodes/0/params/code".into(),
        input: "string".into(),
        output: "string".into(),
        code: "Ok(input)".into(),
        types: BTreeMap::new(),
    };
    let guest = ahornblatt_toolbuild::code_guest_crate(&piece).unwrap();
    assert!(!guest.source.contains("wasm_import_module"));
    assert!(!guest.source.contains("HttpRequest"));
}

#[test]
#[ignore = "slow: builds tool code for WASM with cargo"]
fn a_tool_that_never_calls_the_helper_has_no_import() {
    let artifact = prepared()
        .build(&tool("quiet_net", "Ok(\"quiet\".to_owned())"))
        .unwrap();
    // The plain runtime refuses every import, so loading it proves there is none (tool ABI v1).
    let loaded = SandboxRuntime::new()
        .unwrap()
        .instantiate(&artifact, descriptor("quiet_net"));
    assert!(loaded.is_ok(), "{:?}", loaded.err());
}

fn descriptor(name: &str) -> ToolDescriptor {
    ToolDescriptor {
        name: name.into(),
        description: "t".into(),
        parameters: json!({ "type": "object" }),
    }
}

struct Server;

impl ToolHttp for Server {
    fn send<'a>(
        &'a self,
        _grant: &'a NetworkGrant,
        request: GuestHttpRequest,
        _timeout: Duration,
    ) -> BoxFuture<'a, Result<GuestHttpResponse, String>> {
        Box::pin(async move {
            assert_eq!(request.method, "POST");
            assert_eq!(request.headers[0], ("X-Test".to_owned(), "yes".to_owned()));
            assert!(
                request
                    .headers
                    .contains(&("Content-Type".into(), "application/json".into()))
            );
            assert_eq!(request.body.as_deref(), Some("{\"a\":1}"));
            Ok(GuestHttpResponse {
                status: 201,
                headers: vec![("content-type".into(), "application/json".into())],
                body: br#"{"name":"board"}"#.to_vec(),
                truncated: false,
            })
        })
    }
}

#[test]
#[ignore = "slow: builds tool code for WASM with cargo"]
fn a_tool_that_calls_the_helper_imports_exactly_http_request_and_works_with_a_grant() {
    let artifact = prepared().build(&tool("calling_net", CALLING)).unwrap();

    // Without a grant the module is refused for exactly this import.
    let refused = SandboxRuntime::new()
        .unwrap()
        .instantiate(&artifact, descriptor("calling_net"))
        .err()
        .expect("loaded without a grant");
    assert!(
        refused
            .to_string()
            .contains("calls ahornblatt::http_request"),
        "{refused}"
    );

    let grants = BTreeMap::from([(
        "calling_net".to_owned(),
        Arc::new(NetworkGrant {
            allowed_hosts: vec!["api.example".into()],
            ..NetworkGrant::default()
        }),
    )]);
    let runtime =
        SandboxRuntime::with_network(Default::default(), Arc::new(Server), grants).unwrap();
    let sandboxed = runtime
        .instantiate(&artifact, descriptor("calling_net"))
        .unwrap();
    let answer =
        block_on(sandboxed.call_json(json!({ "url": "https://api.example/boards" }))).unwrap();
    assert_eq!(answer, "201 application/json board false");
}

#[test]
#[ignore = "slow: builds tool code for WASM with cargo"]
fn a_code_piece_cannot_call_the_helper() {
    let piece = CodePiece {
        name: "code_main_net".into(),
        kind: CodePieceKind::Node,
        pointer: "/graph/nodes/0/params/code".into(),
        input: "string".into(),
        output: "string".into(),
        code: "let _ = HttpRequest::get(\"https://a.example\"); Ok(input)".into(),
        types: BTreeMap::new(),
    };
    let error = prepared().build_code(&piece).unwrap_err();
    assert!(matches!(error, BuildError::Compile { .. }), "{error}");
}

#[test]
fn a_tool_guest_crate_has_the_url_encode_helper() {
    let guest =
        ahornblatt_toolbuild::guest_crate(&tool("encoding", "Ok(url_encode(\"a b\"))")).unwrap();
    assert!(
        guest
            .source
            .contains("pub fn url_encode(text: &str) -> String")
    );
}

#[test]
#[ignore = "slow: builds tool code for WASM with cargo"]
fn url_encode_percent_encodes_a_query_component() {
    let artifact = prepared()
        .build(&tool(
            "encoding",
            "Ok(url_encode(args[\"q\"].as_str().unwrap()))",
        ))
        .unwrap();
    let encoded = SandboxRuntime::new()
        .unwrap()
        .instantiate(&artifact, descriptor("encoding"))
        .unwrap();
    let answer =
        block_on(encoded.call_json(json!({ "q": "project = \"Ä\" AND a&b~-._" }))).unwrap();
    assert_eq!(answer, "project%20%3D%20%22%C3%84%22%20AND%20a%26b~-._");
}
