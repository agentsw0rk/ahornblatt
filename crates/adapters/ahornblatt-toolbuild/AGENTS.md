# ahornblatt-toolbuild

**Layer:** `adapters` · **Status:** Code of graphs (ADR-0102, F14.14): `ToolBuilder::build_code(&CodePiece)` / `cached_code` / `code_guest_crate(&CodePiece)` build a `code` node, an `on_code` condition or an edge transformation exactly like a tool – same code check, isolated build, cache (the key covers the generated source), tool ABI v1 and `build_sources` – as a guest crate `gw_tool_<piece name>` whose `src/lib.rs` starts with the user's function (`fn run(input: In) -> Result<Out, String>`, `fn check(value: &In) -> bool`, `fn transform(value: In) -> Out`, so compile errors map to the lines of the code at `CODE_FIRST_LINE`), followed by generated Rust types for the spec types with hand-written JSON conversions (`src/code.rs`, no serde derive; the guest keeps only `serde_json`; supported are string, integer, number, boolean, arrays and optional fields, as in the generator) and the shared `ABI_GLUE`. Output is the JSON text of the result (`true`/`false` for a condition); a panic is a trap (`panic = "abort"`), `Err(msg)` is the tool error `msg`. `ToolBuilder::build(&ToolSpec)` generates a guest crate (cdylib, only `serde_json`) and builds it via cargo into a core WASM module per Tool-ABI v1 (ADR-0029). Tool code is tokenized before the build (lexer errors with line/column in the tool code, proc-macro2 `span-locations`) and checked for forbidden constructs (`include*!`, `env!`, `option_env!`, `mod`, `extern`, `unsafe`, attributes). If `rustc`, `cargo`, or the wrapper cannot be started, the result is `BuildError::ToolchainMissing { program }` with a hint about rustup/PATH/CARGO/RUSTC instead of a bare I/O error. Content-addressed cache (`cached()`, `artifacts/<hash>.wasm`); guest crates are named `gw_tool_<name>_<hash>`; each build runs in its own working directory `builds/<crate>-<pid>-<thread>-<nanos>` (crate + target), which is deleted afterwards; artifacts are stored atomically via `rename` – parallel builds (also of the same tool, also from several processes) share no state and do not rely on cargo locks. A time limit (`with_timeout`, default 300 s) terminates the whole cargo process group. cargo runs with an empty environment except for `TOOLCHAIN_ENV` (PATH, HOME, CARGO_HOME, RUSTUP_HOME, RUSTUP_TOOLCHAIN). Dependencies only via `prepare()` (network, without tool code; shared `Cargo.lock`, stored atomically); `build()` runs `--offline` and requires a prior `prepare()` (`BuildError::NotPrepared`). Compile errors come as `BuildError::Compile { diagnostics, output }`: cargo runs with `--message-format=json`, and errors are mapped to line/column in the tool code of the spec (`CodeDiagnostic`; the code starts at line `CODE_FIRST_LINE` of the guest crate; locations outside it have no position), F13.9. Optional OS wrapper `with_wrapper(..)` as a command prefix for cargo (e.g. bwrap, docker). Via the CLI: `--build-wrapper`.

Tool sources (ADR-0095): `guest_crate(&ToolSpec)` returns the guest crate as text (`ToolSourceCrate`: `Cargo.toml` with crate name `gw_tool_<name>`, `src/lib.rs`, `hash` = `source_hash(manifest, source)`, SHA-256 over path, length and content of both files); it runs the code check (forbidden constructs) and needs no toolchain. `ToolBuilder::build_sources(&ToolSourceCrate)` compiles such a crate (offline, needs `prepare()`, not cached, errors as `BuildError::Compile` with lines relative to the tool code); the caller verifies the hash. Module bytes differ from `build()` of the same tool (other crate name) but behave the same.

`ToolBuilder::cache_dir()` exposes the cache directory; tool packages (ADR-0107) are cached below it by ahornblatt-toolpkg.

Toolchain stand-in (ADR-0115): the cache key contains `rustc --version`; where there is no `rustc` (the image of a generated service, which carries a copy of the cache) the key uses the file `<cache>/toolchain` (`TOOLCHAIN_FILE`) instead, which `ToolBuilder::export_toolchain(dir)` writes on the build machine; without `rustc` and without the file the result is `BuildError::ToolchainMissing` as before.

Missing wasm32 target: a compile error that contains rustc's "can't find crate for `core`" is shown with `MISSING_TARGET_HINT` (`rustup target add wasm32-unknown-unknown`; a Rust without rustup, e.g. Homebrew's, cannot add targets); `missing_target_hint(output)` is the pure mapping, `wasm_target_installed()` / `target_installed_in(rustc)` probe the sysroot (`lib/rustlib/wasm32-unknown-unknown`; `None` when `rustc` cannot be asked). Tests `tests/missing_target.rs` (a stand-in cargo through the wrapper).

`ToolBuilder::rustc_version()` → `rustc --version` of the toolchain (or the exported `toolchain` file), recorded in packed tool packages (ADR-0124).


Tool ABI v2 (ADR-0135, tests `tests/http_glue.rs`): `HTTP_GLUE` is appended to the guest source of **tools** only (never code pieces, so `HttpRequest` is a compile error there): `HttpRequest` (`get/post/put/patch/delete/head/new`, `header`, `body`, `json`, `send() -> Result<HttpResponse, String>`) and `HttpResponse` (`status`, `headers`, `body`, `base64`, `truncated`, `ok()`, `header(name)`, `json()`) around the import `ahornblatt::http_request`. The glue comes after the user's code, so `CODE_FIRST_LINE` is unchanged. **The linker drops the import for a tool that never calls `send`** (verified: such a tool loads in a runtime that refuses every import), so tools without network stay ABI v1 modules; no per-grant injection was needed. `url_encode(&str) -> String` (ADR-0141 stage 1, RFC 3986 percent-encoding of a component) is part of the same glue. Shared code of a tool package (ADR-0141): `build_with_shared(&ToolSpec, shared)` / `guest_crate_with_shared` put the package's `src/shared.rs` into the guest crate **after** the tool body (so `CODE_FIRST_LINE` stays; errors inside the shared code have positions past the body, which are shown without a place only when outside `src/lib.rs`), with the same source checks (error names `shared.rs`); the cache key covers it. Tests `tests/shared.rs`. Config (ADR-0141): `gw_call` unwraps the envelope `{"args","config"}` (exactly these two keys) and keeps the config for `config() -> Value` (null otherwise); test `a_tool_reads_the_config_the_host_sends_in_the_envelope`. `GUEST_TEMPLATE_VERSION` is `abi-v2.3` (one-time cache rebuild).

## Purpose
Builds tool code from specs into WASM modules (`ToolArtifact`: name, bytes, hash) with a content-addressed cache.

## Features / ADRs
E13 (F13.11 build, F13.15 build isolation), ADR-0024, ADR-0029

## Allowed dependencies
- ahornblatt crates: ahornblatt-spec, ahornblatt-tools; dev: ahornblatt-sandbox, ahornblatt-test (`TestDir`), futures-util
- External: thiserror, sha2 (hash of tool sources), proc-macro2 (token check), serde_json (compiler messages); process invocation via std::process, the build is synchronous; dev: futures-executor, serde_json

Other dependencies only after checking against [ADR-0016](../../../docs/adr/0016-layered-architecture.md).

## Invariants
- Cache key = hash(template version `GUEST_TEMPLATE_VERSION` (covers the ABI and the crate allowlist), tool name, code, args schema, `rustc --version`). When the guest template changes, raise the template version.
- Isolation in layers per ADR-0030. **Goal:** the build runs hermetically; dependencies only from the allowlist (v1: only `serde_json`) via a vendored offline registry.
- Delivers artifacts, never runs them.
- If the guest template is changed before the tool code, `CODE_FIRST_LINE` must move with it (test `reports_compile_errors_with_lines_relative_to_the_tool_code`).
- Tool code must not access the host during compilation (F13.15); new Rust features that would allow this go into `FORBIDDEN_MACROS`/`FORBIDDEN_KEYWORDS`.

## Platform
- Unix only (process groups via `std::os::unix`, abort via `kill -KILL -<pgid>`).

## Working on this crate
- TDD: one test case per cycle, test + implementation + docs in one commit.
- `cargo test -p ahornblatt-toolbuild`; before the commit `cargo fmt --all` and `cargo xtask check --affected`; before a push `cargo xtask check --full`.
- Update this file when purpose, API, dependencies, or invariants change.
