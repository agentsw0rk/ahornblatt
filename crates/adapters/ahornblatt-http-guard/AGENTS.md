# ahornblatt-http-guard

**Layer:** `adapters` · **Status:** the shared HTTP guard of ADR-0135, extracted from the former built-in `fetch` tool (now the package `fetch`, ADR-0141): host matching (`host_matches`, `listed`: exact or `*.domain`, ignoring case), the address classification `is_internal` (loopback, private, link-local, unspecified, broadcast, shared 100.64/10, unique local, v4-mapped) and the port `Resolver` with `SystemResolver`. `Guard::new(GuardConfig).with_resolver(..).send(GuardRequest) -> GuardResponse | GuardError` (`Refused`, `Invalid`, `Failed`, `TimedOut`; texts never contain the URL or a header value): scheme rules (`PlainHttp::{Never, Any, Hosts}`: `host` = any port, `host:port`), allow list (exact or `*.domain`), resolve + pin the connection to the checked address (private addresses only for exactly listed hosts), methods, headers of the config per host (replace the caller's same-named header, values sensitive, note `header X set by the spec`), body cap (`truncated`), one timeout. Redirects are followed by hand (at most `max_redirects` = 5, `TooManyRedirects`), every hop re-runs scheme, allow list, resolve + pin and header rules; 301/302/303 become GET without a body; **https to http is refused** (`refused: redirect from https to http`, also for the `fetch` package, ADR-0135 decision 8); config headers are built per hop, and the caller's `Authorization`/`Cookie`/`Proxy-Authorization` are dropped when a redirect leaves the host. `HopHook` (`with_hook`) runs on every hop and may change the client builder and add headers (the identity of a grant: mTLS, JWT-SVID, Txn-Token). `GuardedToolHttp` (`src/tool_http.rs`, tests `tests/tool_http.rs`) implements the port `ahornblatt_tools::ToolHttp` of tool ABI v2: one guard per request, configured from the `NetworkGrant` (hosts, `insecure_http` as `PlainHttp::Hosts`, methods, headers, response limit, timeout = the smaller of the grant's and what is left of the tool's time); errors go back to the tool as text, the implementation of the port `ahornblatt_tools::ToolHttp`.

`Identity` (`src/identity.rs`, moved here from `ahornblatt-tools-web`, ADR-0141): the `HopHook` with the workload identity per host pattern (mTLS, JWT-SVID, Txn-Token, https only); `GuardedToolHttp` installs it when `NetworkGrant.auth` holds `ClientAuth`s (`GrantAuth::downcast`), so a module-set `Authorization` is replaced and plain `http://` to such a host is refused. Tests `tests/tool_http.rs` module `identity` (including: inside `with_delegation` the `Txn-Token` goes to a host with `auth` and never to one without).

## Purpose
One place for the rules that keep an HTTP client acting for a tool or the model away from the own network; used by the host import `ahornblatt::http_request` of tool ABI v2 (ADR-0135).

## Features / ADRs
E03 (F03.19 `fetch`), ADR-0098, ADR-0135

## Allowed dependencies
- ahornblatt crates: ahornblatt-tools (`HostHeaders`, later the port `ToolHttp`), ahornblatt-spiffe (`ClientAuth` for `Identity`)
- External: futures-util, reqwest, thiserror, tokio (net, time); dev: ahornblatt-spiffe (`testing`), tokio, tokio-rustls, wiremock

Other dependencies only after checking against [ADR-0016](../../../docs/adr/0016-layered-architecture.md).

## Invariants
- A request goes only to an allow-listed host, over the address that was checked (pinned); private, loopback and link-local addresses are refused unless the host is listed exactly.
- Error texts never contain a URL or a header value.

## Tests
- `tests/redirects.rs`: redirects into the own network, header scoping, https to http, the hook (an mTLS server of the SPIFFE test kit stands in for a server with a test CA; the guard has no way to switch certificate verification off).
- `tests/guard.rs`: the request rules against local wiremock servers.
- `tests/hosts.rs`: host matching, address classes, the system resolver.

## Working on this crate
- TDD: one test case per cycle, test + implementation + docs in one commit.
- `cargo test -p ahornblatt-http-guard`; before the commit `cargo fmt --all` and `cargo xtask check --affected`; before a push `cargo xtask check --full`.
- Update this file when purpose, API, dependencies, or invariants change.
