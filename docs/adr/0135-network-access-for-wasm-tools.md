# ADR-0135: Network access for WebAssembly tools

- **Status:** Proposed (User, 2026-11-24: "ja schreib die ADR-0135" - after asking how a self-made tool could use a token like the Jira tools do)
- **Date:** 2026-11-24

## Context
Tool code from specs, self-made tools (ADR-0075) and tool packages (ADR-0107, ADR-0124) run in a WASM sandbox (ADR-0014). The tool ABI v1 (ADR-0029) is a core WASM module **without imports**: a tool computes text from its arguments - no network, no files, no clock. That is why such a tool is safe to build by an agent and to pull from a registry.

Tools that reach other systems exist only as built-in host tools: the Atlassian tools (Jira, Confluence) are Rust code in the agent process; they read `ATLASSIAN_EMAIL` and `ATLASSIAN_API_TOKEN` from the environment before the run (in a cluster from OpenBao, ADR-0110), the host makes the HTTP call, and the model only passes arguments - it never sees the token. The built-in `fetch` (ADR-0098) does HTTP for the model, limited to `allowed_hosts`, and since 2026-11-24 adds configured per-host headers such as `Authorization: Bearer ${MIRO_TOKEN}` that the model never sees (ADR-0110 addendum).

A user who wants a tool for a service without a built-in tool (Miro, an internal REST API) has three options today: an MCP server, `run_command` with an environment allowlist, or `fetch` driven by the model. None of them lets a small, typed, reviewable WASM tool call an API itself. Giving the WASM module the token is not acceptable: the tool could print it, send it elsewhere, or leak it into the model's context.

## Decision (proposed)
A WASM tool may make HTTP requests through **one host function**, and only within a grant that the **spec** gives it. Credentials are referenced **by name** and inserted by the host; the tool never holds a secret.

1. **ABI v2 with one import.** A tool module may import `ahornblatt.http_request` (request as JSON: method, url, headers, body up to a limit; response as JSON: status, selected headers, body up to a limit, or an error). Modules without the import stay ABI v1 and run exactly as today. The call is synchronous for the module; the host runs it on its async runtime with the tool's existing time and fuel limits (ADR-0014) - a request counts against the tool's time limit.
2. **The tool declares, the spec grants.** The tool's manifest (package metadata, ADR-0124; for code in a spec its tool entry) declares what it needs: `"network": { "hosts": ["api.miro.com"], "credentials": ["MIRO_TOKEN"] }`. The spec grants it per tool:
   ```json
   "tools": { "miro_board": { "package": "…", "network": {
       "allowed_hosts": ["api.miro.com"],
       "headers": { "api.miro.com": { "Authorization": "Bearer ${MIRO_TOKEN}" } } } } }
   ```
   A tool that declares network access but has no grant is refused at load time with a message naming the hosts it wants. A grant wider than the declaration is narrowed to the declaration.
3. **The host enforces.** The same checks as `fetch`: only the granted hosts (exact or `*.domain`), `https` unless allowed, every redirect target checked again, no private/loopback/link-local addresses unless listed exactly, timeouts, response size limit. Configured headers are added only to requests to their host; a header of the same name from the tool is replaced; credentials never reach the module, the events, logs or traces (masked like `fetch`).
4. **Credentials come from the environment by name** (ADR-0110 and its 2026-11-24 addendum): `${MIRO_TOKEN}` in a grant counts as a variable the spec uses, so it may come from OpenBao (`secret set … --variable MIRO_TOKEN`, the studio's Secrets section).
5. **Self-made tools (ADR-0075) get no network by default.** An agent that builds a tool cannot grant itself network access; the grant is in the spec the owner wrote. A self-made tool that imports `http_request` is refused unless the spec has a grant for self-made tools (`builtin_tools.self_made.network` with hosts), which is off by default.
6. **Visible everywhere.** `spec validate` checks grants (hosts in `allowed_hosts`, header names, variables), `spec egress` and the egress NetworkPolicy include the granted hosts, the tool catalog shows a package's declared network access, `tools inspect` prints it, and the studio inspector shows the grant per tool.
7. **Signatures.** A package's declared network access is part of what its signature covers (ADR-0107); a changed declaration needs a new signature and shows in `tools lock` as a change.

## Consequences
- WASM tools can integrate APIs without ever seeing a secret; the pattern is the same as for built-in tools and `fetch`.
- The sandbox is no longer "no network" for every tool: a reviewer has to look at the grant. The default stays closed (no grant, no network), and the spec is the single place that opens it.
- ABI v2 needs host support in the interpreter, the generated services (codegen) and `ahornblatt-tools`; tools built for v2 do not run on an older runtime (the runtime refuses the unknown import with a clear message).
- More surface to test: request limits, redirects, masking, egress derivation, catalog metadata.

## Open decisions (owner)
1. **Response size and time limits:** e.g. 1 MiB body and the tool's time limit, or separate per-request limits?
2. **Methods:** all methods, or GET/POST only at first?
3. **Self-made tools:** network never, or only with the explicit `self_made.network` grant (proposed)?
4. **Where the grant lives for a package from the catalog:** in the spec's tool entry (proposed) or in `ahornblatt.toml` per workspace?
5. **Other capabilities later** (key-value store, clock, files) through the same import mechanism - in scope of this ADR or each one separately?
6. **Order:** ABI v2 and `http_request` for tools in specs first, then packages, signatures and the catalog?
