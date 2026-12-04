# ahornblatt-sandbox

**Layer:** `adapters` · **Status:** `SandboxRuntime` (wasmtime 50) implements `ToolRuntime` per Tool-ABI v1 (ADR-0029); a fresh instance per call, fuel and memory limit (`Limits`), modules with imports are rejected at load time. Own `rust-version` 1.97 (wasmtime)

Package limits (ADR-0124): `Limits.time` (wall clock per call, default none) and `Limits::stricter(&ToolLimits)`; `instantiate_limited` loads a tool with the stricter of the host's and the package's limits (memory in MiB, fuel, `time_ms`). Time limits use wasmtime's epoch interruption: the engine is built with it, every store gets a deadline (far away without a time limit), and a ticker thread (started once per engine with the first time-limited tool, `TICK` = 5 ms, ends with the engine via `EngineWeak`) advances the epoch; `Trap::Interrupt` becomes "ran longer than its time limit (N ms)", a memory above the limit fails the instantiation with a message naming the limit.


Tool ABI v2 (ADR-0135, tests `tests/abi_v2.rs`): a module may import exactly `ahornblatt::http_request` with type `(i32, i32) -> i64`; any other import, or the wrong type, is refused at load (`tool 'x' imports env::foo – a tool may import only ahornblatt::http_request …`), and so is a v2 module without a grant (`SandboxRuntime::with_network(limits, http, grants_by_tool_name)`, `with_fallback_grant` for self-made and `tools_dir` tools; `SandboxRuntime::new()` has no network, so every v2 module is refused). v1 modules (no imports) run exactly as before (synchronous path, `Instance::new`); v2 modules use wasmtime's `async` feature (`func_wrap_async`, `instantiate_async`, `call_async`; `InstancePre` built once at load) on the same engine – the spike showed that sync v1 and async v2 calls coexist on one engine, so no second engine is needed. Protocol (`http_request(ptr, len) -> i64`, tests `tests/abi_v2.rs`): the host reads the request JSON from guest memory (out of bounds = trap; above `MAX_REQUEST_JSON` = 2 MiB = `err` without reading; not JSON/UTF-8, unknown method, forbidden header = `err`), calls `ToolHttp::send` with the grant, then calls the guest's own `gw_alloc` from inside the host function and writes the `{"ok":…}`/`{"err":…}` answer there (packed pointer/length like `gw_call`). At most `MAX_REQUESTS_PER_CALL` (32) requests per call, then `err`; every refusal and transport error is an `err` the tool can handle, never a trap. Time (commit 10): every request gets `min(grant.request_timeout, time left of the call)`, with no time left the request is not sent (`the tool's time limit is used up`); the epoch deadline still stops a guest that runs on after the deadline. Dropping the `call_json` future drops the suspended fiber and the request in flight (tests with a network that never answers). Masking: the answer handed to the module (header values and text body), every `err` text and the tool's final output and error go through the grant's `Masker` (`NetworkGrant::masker()`, `***`), so an echoing server cannot give a header secret to the tool and events and logs never see it. A v2 tool without a time limit gets `DEFAULT_V2_TIME` (120 s).

## Purpose
ToolRuntime via wasmtime: loads prebuilt tool modules (core modules per Tool-ABI v1, ADR-0029) and enforces the fuel and memory limit.

## Features / ADRs
E13 (F13.11, F13.15 execution), ADR-0014, ADR-0029

## Allowed dependencies
- ahornblatt crates: ahornblatt-tools
- External: wasmtime (without default features: async, cranelift, runtime, std, wat), serde_json, futures-util, thiserror; dev: futures-executor

Other dependencies only after checking against [ADR-0016](../../../docs/adr/0016-layered-architecture.md).

## Invariants
- Modules without imports (ADR-0029): no file system, no network, no host access; the only import allowed is `ahornblatt::http_request`, and only with a network grant (ADR-0135); everything else is rejected at load time.
- The fuel and memory limits always apply; a fresh instance per call.
- **Goal:** pass the ToolRuntime conformance suite (not yet in ahornblatt-test).

## Working on this crate
- TDD: one test case per cycle, test + implementation + docs in one commit.
- `cargo test -p ahornblatt-sandbox`; before the commit `cargo fmt --all` and `cargo xtask check --affected`; before a push `cargo xtask check --full`.
- Update this file when purpose, API, dependencies, or invariants change.
