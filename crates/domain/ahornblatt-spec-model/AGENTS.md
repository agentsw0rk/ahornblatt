# ahornblatt-spec-model

**Layer:** `domain` · **Status:** `CODE_KIND`/`ON_CODE_KIND`, `CodeNodeParams`/`OnCodeParams`, `TransformSpec` (the optional `transform` of an `EdgeSpec`) and `CodePiece`/`CodePieceKind` – the code in graphs (ADR-0102, F14.14; `src/code.rs`). the data model of the agent spec DSL, split off from `ahornblatt-spec` in ADR-0108 stage 6.

`FOR_EACH_KIND`/`AGENT_KIND` and `ForEachParams::parse` (the parameters of a `for_each` node; ADR-0101); `to_mermaid` links a `for_each` node to its body subgraph.

`ToolNamespace` (`src/namespace.rs`, ADR-0117): every tool of a spec with name, `ToolOrigin` and JSON pointer in declaration order (`AgentSpec::tool_namespace()`); queries for the names taken, the names taken by everything else, and duplicates (later declaration + the earlier one). Callers add what the model cannot know (code pieces) with `push`.

`BUILTIN_GROUPS` (`src/builtin_groups.rs`, ADR-0117): one row per built-in tool group (`BuiltinGroup`: tools, `section`, `needs_root`; the order is the host's build order); `BuiltinGroup::of_tool`, `BuiltinToolsSpec::tools_of/groups/has_section`. Cargo feature names stay out (ADR-0016): the generator and the host map a group to their features themselves.

`Harness` (`src/harness.rs`, ADR-0128): the harness file `<name>.harness.json` – `version`, `name`, `spec` (the root spec, relative to the file), optional `image`, `port`, `env`, `replicas` (at least 1, `/replicas`; above 1 refused with `data_size`), `resources` (`cpu`, `memory`) `ingress` (`host` required and checked by `is_host_name`, optional `tls_issuer` and `class`, errors at `/ingress/…`) and `data_size` (quantities checked by `is_quantity`, errors at `/resources/cpu`, `/resources/memory`, `/data_size`); `default_image(registry, version)` is `<registry>/<name>:<version>` (ADR-0128 H7) (an object `NAME` → value; for `ahornblatt-k8-ops agent deploy --harness`); `Harness::parse_named(name, json)` gives the same errors as text starting with the file's name (`<name>:<pointer>: …`, `<name>: invalid harness JSON: …`), for the CLI and `ahornblatt-k8-ops`; `Harness::parse` reports format errors like `AgentSpec::parse` refuses another `version` than `SUPPORTED_HARNESS_VERSION` (`/version`) and an `image` that starts with a URL scheme (`<letters>://`, `/image`: an image reference has none, Kaniko would fail with "lookup https: no such host") and a `name` that is no DNS label (`/name`; a–z, 0–9, `-`, starts with a letter, at most 63 characters). ADR-0128 H12: the optional `cluster_name` and `namespace` (DNS labels, errors at `/cluster_name`, `/namespace`) and `Harness::cluster_identity(name_prefix) -> ClusterIdentity { name, namespace }`, the one place that decides the agent's name and namespace in the cluster (`cluster_name`, else prefix + `name`; namespace field, else the cluster name; the combined name must be a DNS label); `check_name_prefix` checks `[harness] name_prefix`; `check_ollama_host` checks `[harness] ollama_host` (ADR-0128 H14: an http(s) URL with a host, no path, not loopback). The default image and the project folder keep `name`. H12 follow-up: `egress` (bool, default false) switches on the egress NetworkPolicy (`agent deploy --egress`).

## Purpose
The spec types (`AgentSpec`, `GraphSpec`, `NodeSpec`, `EdgeSpec`, `ConditionSpec`, `StrategySpec`, `ModelSpec`, the tool, section and built-in specs, `ToolPackageSpec`, `SubgraphSpec` …), the plain types (`OciReference`, `GitSource` with `GitRef`/`GitSourceProblem` for git tool packages in `src/git.rs`, `SpecError`), the skill sources `SkillSourceSpec` (`skills`, ADR-0103; `GitSource::from_skill_source`; `BUILTIN_SKILL_TOOLS` are in `external_tools()` while `skills` is set), the constants (`STRING_TYPE`, `START`/`FINISH`, `SUBGRAPH_KIND`, `PLAN_KIND`, `PARALLEL_KIND`, `GOAP_KIND`, the `BUILTIN_*_TOOLS` lists, `SUPPORTED_SPEC_VERSION` …), strict parsing **without** strategy expansion (`AgentSpec::parse`: version check first, format errors with JSON pointers through `serde_path_to_error`), the JSON schema (`AgentSpec::json_schema()`, schemars) and the helpers that only read a spec: `external_tools`, `provider_uses`, `providers`, `uses_system_one`, `to_json`, `to_mermaid` (`src/mermaid.rs`), `escape_pointer_token`.

No strategy expansion (`ahornblatt-strategies`), no validation and no `from_json` (`ahornblatt-spec`, extension trait `AgentSpecExt`). Everything is re-exported by `ahornblatt-spec`, so consumers keep using `ahornblatt_spec::…`.

## Features / ADRs
E13, ADR-0022, ADR-0025, ADR-0080, ADR-0084, ADR-0103, ADR-0107, ADR-0108

## Allowed dependencies
- ahornblatt crates: ahornblatt-graph only (`START`/`FINISH` for the Mermaid diagram) – **no** other spec crate (`ahornblatt-spec`, `ahornblatt-strategies`; checked by `check-arch`)
- External: serde, serde_json, serde_path_to_error, schemars, thiserror

Other dependencies only after checking against [ADR-0016](../../../docs/adr/0016-layered-architecture.md).

## Invariants
- Pure data crate: types, parsing, schema and read-only helpers; no IO.
- `deny_unknown_fields` on all structs; no `flatten`/`untagged` (ADR-0025).
- Format errors come as `SpecError::Format { pointer, message }` with an English message; only invalid JSON stays `SpecError::Json` (ADR-0080).
- The `strategy` of a parsed spec stays unexpanded; `to_json` writes the spec with `strategy: None`.
- Inherent methods of `AgentSpec` that need the strategies or the validation rules cannot live here; they are the extension trait `AgentSpecExt` in `ahornblatt-spec`.

`AgentSpec::external_variables()` (`src/variables.rs`, ADR-0110 addendum): the environment variables the spec names itself – `${NAME}` placeholders in `mcp_servers.*.headers` and `agent_tools.*.headers`, the names of `builtin_tools.command.env`; `placeholder_names(value)` scans one value (`${basic:USER:PASSWORD}` names both variables); the header placeholders of `tools[].network` and `self_tools.network` count too (ADR-0135). A credential source may supply these besides ahornblatt's own variables.

`NetworkGrantSpec` (`src/network.rs`, ADR-0135): the network grant of `tools[].network` and `self_tools.network` (`allowed_hosts`, `methods`, `headers` per allowed host, `insecure_http`, `max_response_bytes`, `request_timeout_ms`); pure data, the rules live in `ahornblatt-spec` and `ahornblatt-tools`.

`NetworkGrantSpec.auth` (ADR-0141): `BTreeMap<host, AuthSpec>`, the workload identity per host with the semantics of the former `builtin_tools.fetch.auth` (`AuthSpec`/`SpiffeAuthSpec` are `Eq` now).

`ToolPackageSpec.config` (ADR-0141, `Option<serde_json::Value>`, written only when set): the configuration of the package entry; the schema is the package manifest's (checked when the package is resolved), spec validation checks object-ness and URL hosts.

`ToolPackageSpec.network` (ADR-0135 stage 2): `BTreeMap<tool name in the package, NetworkGrantSpec>`, the grants of package tools that declare network access (keyed like `as`); its header placeholders are in `external_variables()`.

## Working on this crate
- TDD: one test case per cycle, test + implementation + docs in one commit.
- `cargo test -p ahornblatt-spec-model`; before the commit `cargo fmt --all` and `cargo xtask check --affected`; before a push `cargo xtask check --full`.
- Update this file when purpose, API, dependencies, or invariants change.

Approvals (ADR-0119): `AgentSpec::approval_tools()` names the tools that need an approval before each call (`self_tools.tool` with `confirm`, `run_command` in shell mode with `approve_each_call`); the interpreter and generated code gate the same ones.

ADR-0128 H13 (stage 1): an `agent_tools` `url` of the form `harness:<name>` refers to another harness of the workspace. `AgentToolSpec::target()` gives the distinct variant `AgentToolTarget::{Local, Remote, Harness}`; `parse_harness_reference(url)` checks the name (DNS label); `HARNESS_REFERENCE_PREFIX`, `DEFAULT_MTLS_PORT` (8443, the port the deployment renders). `SpiffeAuthSpec::id_path` (`/ns/<namespace>/sa/<name>`) names the server in the trust domain of the agent's own SVID (the runtime fills it, see the host).

ADR-0128 H15 (F14.36): `Harness::observability` (`Observability { otel, otel_endpoint, otel_content, events }`, all off without it): `otel_endpoint` is checked by `check_otel_endpoint` (http(s) URL with a host, no blanks; default `DEFAULT_OTEL_ENDPOINT` = `http://lgtm.lgtm.svc:4318`), and `otel_endpoint`/`otel_content` without `otel: true` are refused at `/observability/otel_endpoint` and `/observability/otel_content`.

`Harness::description` (optional text, what the agent is for; the studio's light mode shows it as the agent's purpose; written by `create_agent`).

ADR-0128 H16 (F14.42): `Harness::egress_strict` (bool, default false; needs `egress`, else refused at `/egress_strict`) and the checks of the workspace's egress settings: `check_cluster_cidr` (`[harness] egress_cluster_cidr`, one range), `check_dns_selector` (`egress_dns_selector`, `key=value`), `check_dns_namespace` (`egress_dns_namespace`).

ADR-0144 D7: `Harness::identity` (bool, default false): the agent uses the identity service (`AHORNBLATT_IDENTITY_URL`, its SPIFFE ID and, with `egress`, the egress rule to the service); the switch of `agent deploy --identity`.

ADR-0147 (F09.20): `McpServerSpec.timeout` and `AgentToolSpec.timeout` (optional duration text, written only when set); `parse_timeout(text)` (`<n>s|m|h`, positive, at most `MAX_TIMEOUT` = 2 h) and `timeout_duration()` on both specs give the `Duration`.

ADR-0147 Q26: `ModelSpec.allowed`, `ModelSpec::pickable()` (own model first, then the valid entries), `split_model("provider/id")`.

ADR-0147 Q27 (F09.22): `McpServerSpec.tools` is a list or the text `"*"` (also the default when left out; stored as `["*"]`, written back as `"*"`; `ALL_TOOLS`, `all_tools()`); `"*"` inside a list is a format error; the namespace skips it.

ADR-0147 Q28 (F09.23): `external_variables()` includes the `${VAR}` placeholders of `mcp_servers.*.url` and `agent_tools.*.url`.

ADR-0148 (F14.73): `Harness::schedules` (`HarnessSchedule { name, cron, time_zone, input, grant, suspend }`), checked at `/schedules/<i>/<field>`: name a DNS label of at most 52 characters and unique, `cron` as a Kubernetes CronJob reads it (`src/cron.rs`), `time_zone` shaped like an IANA name (whether the zone exists is checked by `ahornblatt-agent-deploy`, the domain takes no time zone data), `input` not blank, `grant` an ID (`is_grant_id`).

ADR-0143 stage 1 (F13.17): `AgentSpec::definition` (`DefinitionSpec`, `AutonomySpec`, `ResultSpec` in `src/definition.rs`, `deny_unknown_fields`, optional `schema_version`; `RESULT_FIELDS`, `RESULT_STATUSES`, `AGENT_RESULT_TYPE`, `ACCEPTANCE_CRITERIA_FIELD`). Written only when set. Parsed and validated here; the prompt is rendered by `render.rs` (stage 2); enforcement of the result comes in later stages.

ADR-0143 stage 2 (F13.18): `render_definition(definition, input, limits) -> RenderedPrompt { system, task }` in `src/render.rs` (pure, no IO; `render_system` = sections 1 and 2, independent of the input; `render_task` = section 3 from the run input). Byte-equal prompts in the interpreter and generated code are the point: list order is kept, other task fields are sorted by name, empty fields and sections are left out, nothing depends on time. The result-contract lines appear only with `definition.result`.

ADR-0143 D9 (F13.21): `DefinitionSpec::sha256()` is the hex SHA-256 of the canonical JSON of the section; the hash is the small pure module `src/sha256.rs` (the domain layer may not depend on a hash crate, `check-arch`), tested with the FIPS vectors.

ADR-0149 (F09.24): `AgentSpec::approval` (`ApprovalSpec { tools }`, `src/approval.rs`): names or `*` patterns (`approval_matches`, `approval_listed`); `approval_tools()` joins the list with the special cases without duplicates. Validation (`check_approval`): `UnknownApprovalTool`, `EmptyApprovalTool` at `/approval/tools/<i>`; exact names are accepted when an MCP server has `"*"` or a package has no `tools`.

ADR-0142 stage 1 (F09.12): `WorkerEnvelope` (`src/worker.rs`: `models`, `builtin_tools`, `tool_packages`, `package_catalogs`, `network`, `credentials`, `agent_tools`, `allow`, `limits`, `concurrency`, `queue`, `max_spec_bytes`, `package_cache`, `sandbox`, `log_specs` (stage 2: the spec goes into the audit line; default off); `deny_unknown_fields`, everything left out is refused). `WorkerEnvelope::parse` is strict (format errors with pointers), `check()` returns all content problems as `EnvelopeProblem { pointer, message }`, `allows_model(provider, id)` matches `provider:id` patterns (`glob_matches`: `*` = any run of characters, only in the id). `VersionRange` (`src/version.rs`: `^1`, `~1.2`, `>=1.0.0, <2.0.0`, bare = caret) is the pure matcher for the catalog allow-lists. The admission check itself is `ahornblatt_spec::admit`; harness mode `worker` is stage 3, not here.

ADR-0142 stage 2 (F09.13): `json_sha256(&Value)` = hex SHA-256 of canonical JSON (the `serde_json::Map` keeps keys sorted), the `worker.spec_sha256` of a task spec; the worker service in `ahornblatt-server` uses it.

ADR-0142 stage 3 (F09.14): `Harness::mode` (`HarnessMode::Worker`, the only value of the file), `worker` (a `WorkerEnvelope`) and `pool` (`WorkerPool { envelopes }`). A worker harness has no root spec (`spec` stays empty; `spec` is required without `mode`, errors `/spec`, `/worker`, `/pool`), exactly one of `worker`/`pool`, no `data_size`, no `schedules`; the envelope's first `check()` problem is reported at `/worker<pointer>`; a pool lists at least one entry, each a DNS label, unique, not itself. `Harness::is_worker()`. `check_pool(&WorkerPool, members) -> PoolReport { errors, warnings }` is the pure cross-file rule (members found by the caller): every entry exists, is a worker harness with an envelope and no pool; envelopes with different `sandbox.runtime_class` are an error, different `credentials` a warning. `Harness` is no longer `Eq` (the envelope has floats).

ADR-0142 stage 4 (F09.15): `PackageCatalog.module_url` (optional `https://` template with `{tag}` and `{file}`; default is the release layout of the catalog host) and `PackageCache.max_module_bytes`, `fetch_timeout_s` (default 30), `compile_timeout_s` (default 60), checked by `WorkerEnvelope::check` (`/package_catalogs/<i>/module_url`, `/package_cache/<field>`); `PackageCache::max_bytes_value|max_packages_value|max_module_bytes_value` give the defaults; `quantity_bytes("512Mi")` is the pure quantity parser.

ADR-0142 stage 5 (F09.16): `AgentToolSpec.worker_spec` (a spec file of the caller's tree, with `url: "harness:<worker>"`) and `AgentToolSpec.envelope` (the pool member whose envelope applies); both written only when set.
