# ahornblatt-egress

**Layer:** `adapters` · **Status:** ADR-0110 stage 6 (addendum B). `derive_tree(&AgentTree, &Options)` lists every destination of an agent tree: `Destination { scheme, host, port, any_port, purpose, pointer, phase, from_env }` (`Phase::Run | Build`), sorted (run before build, then scheme, host, port), merged (same destination: purposes joined with `; `, pointers with `, `), host names lower case. `derive_spec(spec, origin, &Options)` does one spec; `to_json` / `to_text` write the formats of `ahornblatt spec egress` and `app/egress.json`; `resolve` / `resolve_all(destinations, lookup)` replace the address of an entry by the value its `from_env` variable has (what `ahornblatt-k8-ops agent deploy --egress` knows); `credentials_file(tree)` reads the `ahornblatt.toml` next to the root spec.

## Purpose
One derivation for the CLI (`spec egress`, `spec generate --dockerfile`) and for `ahornblatt-k8-ops` (`agent deploy --egress`): the spec (domain) knows where it points to, `providers` (this crate) knows the default address of every model provider, and neither app may depend on the host. `providers::PROVIDER_ADDRESSES` is the one table of default addresses; the test `ahornblatt-host/tests/egress_addresses.rs` keeps it equal to the provider adapters and `OPENAI_COMPATIBLE`.

## Rules of the derivation
- Never guess: an address only a variable knows (`RKEV_BASE_URL`, `PGVECTOR_URL`, `OTEL_EXPORTER_OTLP_ENDPOINT`) has `scheme`, `host` and `port` `None` and `from_env`; an address with a default (a provider's) has the default and `from_env` names the variable that may replace it. `bedrock` has the default region and `from_env: AWS_REGION` (`BEDROCK_BASE_URL` also replaces it, see `resolve`).
- Build-phase entries (tool package registries, git sources of packages and skills) are listed with `phase: build`; they are not needed at run time.
- The OTLP endpoint is only listed with `Options::otel`; OpenBao only from `Options::credentials_toml`.

- A granted host inside the cluster (`target::is_cluster_host`: `<svc>.<ns>.svc[...]`, `*.<ns>.svc`) has `port: None` and `any_port: true` (the spec does not name a port; the Service decides, `target` prints `:*`); an external one keeps 443, and the port of an `insecure_http` entry (else 80) as `http`. Other kinds carry explicit ports or their scheme's default.

- Network grants (ADR-0135): every `tools[].network` / `self_tools.network` host is listed with `https`/443 (purpose `tool <name> (network)` / `self-made tools (network)`, pointer `…/allowed_hosts/<j>`), a cluster host with any port; each `insecure_http` entry as `http` with its port, else 80 (cluster host: any port), pointer `…/insecure_http/<j>`. `app/egress.json` and `agent deploy --egress` follow automatically.

- Package tool grants (ADR-0135 stage 2): `tool_packages[].network.<tool>` hosts are listed like tool grants (purpose `package tool <name> (network)`, pointer `/tool_packages/<i>/network/<tool>/allowed_hosts/<j>`); the grant of the spec, which may be wider than the package's declaration.

## Features / ADRs
ADR-0110 (addendum B, stage 6), ADR-0115

## Allowed dependencies
- ahornblatt crates: ahornblatt-agent-tree, ahornblatt-spec; dev: ahornblatt-test
- External: serde_json, toml

No dependency on the host or on a provider adapter.

## Working on this crate
- TDD: one test case per cycle, test + implementation + docs in one commit.
- `cargo test -p ahornblatt-egress`; before the commit `cargo fmt --all` and `cargo xtask check --affected`; before a push `cargo xtask check --full`.
- A new place in the spec that names a destination is a new case in `derive.rs` with a test in `tests/derive.rs` (and the example specs show it in `ahornblatt-cli/tests/egress.rs`).
- Update this file when purpose, API, dependencies, or invariants change.

ADR-0147 Q28 (F09.23): an MCP or A2A `url` with a `${VAR}` placeholder is a destination only the variable knows (`by_variable`, `from_env` = the first variable; `address` in `derive.rs`).

ADR-0142 stage 3 (F09.14): `derive_envelopes(&[(name, &WorkerEnvelope)], &Options)` lists what a worker pod reaches – the default hosts of the model providers of `models`, `network.allowed_hosts` (https/443, patterns as written, a cluster host any port), URL entries of `agent_tools` (`harness:<name>` entries are the caller's to resolve), the sources of `tool_packages` and `package_catalogs` (run phase: the worker fetches them at start) and OpenBao / the trace collector from `Options`; for a pool the union, merged like `derive_tree` (pointers `<envelope>:/models/0`). Tests `tests/envelope.rs`.

ADR-0142 stage 4 (F09.15): `derive_envelopes` also lists the module host of every catalog – the host of `module_url`, else for `https://github.com/…` catalogs `release-assets.githubusercontent.com` and `objects.githubusercontent.com` (release downloads there answer with a redirect), else the catalog host itself (already listed) – purpose `package module host`. Test `the_module_hosts_of_catalogs_are_destinations_too`.
