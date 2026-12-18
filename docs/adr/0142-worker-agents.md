# ADR-0142: Worker agents – specs per task in a fresh session

- **Status:** Accepted (owner, 2026-12-08: decisions D1-D8, the shared worker pool, the sandbox class and per-task signed tool packages)
- **Date:** 2026-12-08
- **Related:** ADR-0014 (WASM sandbox), ADR-0016 (layers), ADR-0040 (agents as tools), ADR-0041 (strategy templates), ADR-0054 (A2A server), ADR-0058/ADR-0069 (long-term memory), ADR-0071/ADR-0072/ADR-0078 (costs, budget, limits), ADR-0075 (self-made tools), ADR-0081 (files in messages), ADR-0096 (builder and CLI images), ADR-0107 (tool packages, lockfile, signatures), ADR-0109 (SPIFFE), ADR-0111 (transaction tokens), ADR-0116 (run lifecycle), ADR-0121 (k8-ops deploy), ADR-0123 (traces across agents), ADR-0128 (harness), ADR-0135 (network for WASM tools), ADR-0141 (packages in git, studio-wide trusted keys).

## Context
Agents that run for a long time in one conversation collect context: every tool result and every intermediate step stays in the history, the window fills, compression loses detail and old turns steer new tasks. For many jobs the better shape is the opposite: **one task, one fresh LLM session**, and the agent definition comes with the task instead of being baked into the workload. A caller (another agent, a cron job, a user through the studio) hands over a spec and an input, a generic interpreter runs it once and forgets everything.

Kubernetes-native agent platforms already separate the agent definition from generic compute that is borrowed per turn; they keep the conversation durable (snapshots, a database). ahornblatt wants the separation but not the durable conversation: the context is thrown away after each task.

What exists today:
- **The interpreter loads JSON at run time** (`AgentSpec::from_json`; the host builds a tree from a root in memory via `agent_tree::read_spec` and `AgentLoader::prepare_tree`). Strategies (`single_run`, `react`, `verified`, `chat`), graphs and the planner node are spec content (ADR-0018, ADR-0039, ADR-0041); a worker can run any of them.
- **One lifecycle per run** (ADR-0116), budgets and limits (ADR-0072, ADR-0078), costs (ADR-0071).
- **Server**: `/run`, `/run/stream`, `/a2a` (SendMessage, SendStreamingMessage, GetTask, CancelTask; tasks in memory, owner per task; ADR-0054), auth by server token, user tokens, SPIFFE callers file (ADR-0109), `on_behalf_of` (ADR-0111), trace parent (ADR-0123).
- **Harness** files with `mode` `generated` | `interpreted` (ADR-0128); `interpreted` = CLI image + `spec serve` + tree in a ConfigMap (ADR-0121); A2A between harnesses with automatic grants.
- **Ceilings**: the tool policy `[tool_packages]` (allowed hosts, signers, limits; ADR-0107/0135/0141), grants narrowed to package declarations, `self_tools` off by default (ADR-0075), egress derived from specs.
- **Stateless by default**: without `conversation`/`contextId` a run has no chat history.

Missing: a description of *what a worker may do at most* (an envelope), a check that a task spec stays inside it, a server mode that takes the spec per task, deployment for many replicas, and tool packages that are not known when the pod starts.

## Decision
A **worker** is a harness whose spec arrives with each task. It runs every task in a fresh session (fresh `AgentContext`, fresh tool shelf, own temp directory, no conversation) inside the bounds of an **envelope** the operator wrote. A task spec may only narrow the envelope.

### D1 - A harness mode, not a strategy
`mode: "worker"` in the harness file (ADR-0128) next to `generated` and `interpreted`. A strategy describes behaviour; a worker has none of its own – its behaviour is the task's spec. Interpreter only (codegen is impossible for a spec that arrives at run time). In the studio it appears as the agent type **Worker** next to simple, graph and planner (UI wording; technically a harness kind).

### D2 - Interface: A2A plus `/run`
- `POST /a2a` `SendMessage` (synchronous, the result in the task artifact) and `SendStreamingMessage` (events, deltas), the task as a **`data` part**.
- `POST /run` and `/run/stream` accept the same body, for curl, cron and scripts.
- No own queue protocol: A2A already has tasks, status, cancel and auth.

### D3 - The caller owns the spec
The caller sends a spec file it owns. For harness callers this is an A2A edge with `worker_spec` (stage 5): the caller's tree ships that local spec inline, `spec validate` and `harness generate` check it against the target's envelope, and the model sees an ordinary tool that takes the input. A built-in `run_on_worker { spec, input }` with which an LLM writes specs itself is a later stage, only on request (the envelope would still bind it).

### D4 - Pods: a Deployment with N replicas, optionally a shared pool
- Default: **one Deployment per worker harness**, `replicas` ≥ 1, a semaphore `concurrency` per pod; beyond `queue` waiting tasks a task is rejected as busy (A2A rejected state / HTTP 503 with `Retry-After`). HPA on CPU. Egress policy = model providers of the envelope's `models` + `network.allowed_hosts` + `agent_tools` targets + the package sources (D5).
- **Option: shared worker pool.** One pool Deployment of generic interpreter pods serves several envelopes. Model (decided): **the pool lists the envelopes it may serve by name; each task names its envelope** (`"envelope": "research-worker"`; may be left out when the pool serves exactly one). An unknown or unlisted name is refused before `admit`. Each envelope keeps its own lock, package cache entries, limits and concurrency share; the pool's NetworkPolicy and mounted secrets are the **union** of its envelopes.
- **Recommendation:** a dedicated Deployment per envelope stays the default; a pool is for many small envelopes **of the same trust level** (same credentials or none, similar host ceilings). Reason: inside the process `admit` and the grants still bind each task to its envelope, but the second layer (NetworkPolicy, secrets mounted in the pod, RuntimeClass) is per pod – a pool widens it to the union. `harness validate` warns when the envelopes of a pool differ in `credentials`, and refuses a pool whose envelopes ask for different sandbox classes. Rejected models: the envelope sent by the caller (the caller would write its own bounds) and an implicit "any envelope in the namespace" (no reviewable list).
- **Job per task** (`isolation: "job"`: strong isolation, start in seconds, needs a dispatcher with rights to create Jobs) stays a later option.

### Sandbox class (option)
An envelope (or a pool) may set `sandbox.runtime_class` (for example `gvisor` or `kata`); the rendered pod gets `runtimeClassName`. It is a **second isolation layer** around the process; WASM per tool call stays the first one. Optional, off by default. Prerequisite: a `RuntimeClass` of that name exists in the cluster and its nodes run the handler (runsc, kata-runtime); deploy checks that the RuntimeClass exists and fails with a clear message otherwise. Costs: gVisor slows syscalls and some network paths, Kata needs nested virtualisation or bare metal; neither changes the agent's behaviour.

### D5 - Tool packages: from the envelope's lock, and per task from signed packages
**At pod start:** the envelope has its own `ahornblatt.lock` (in the ConfigMap); its packages are resolved `--locked`, signatures required by the tool policy, compiled once and shared by all tasks. A task uses them by referencing the same entry (same locked digest).

**Per task (owner, 2026-12-08):** the envelope may allow whole **git catalogs**:

```json
"package_catalogs": [
  { "git": "https://github.com/agentsw0rk/ahornblatt-tool-packages",
    "signers": ["owner-tags"],
    "packages": { "atlassian": ">=1.0.0, <2.0.0", "github": "^1" } }
]
```

`signers` names keys of the studio-wide trusted keys (ADR-0141 technical decision 9), copied into the envelope when it is rendered; `packages` is an optional allow-list of package names with version ranges over the tag `<package>-vX.Y.Z` (missing = every package of the catalog). A task's spec may then reference a package by `git` + `path` + `tag` that is not preloaded. The worker:
1. checks `git` against the envelope's catalogs, `path` and the version against the allow-list – otherwise refused in `admit`;
2. resolves the tag and **verifies its SSH signature** against the catalog's signers; an unsigned tag, a lightweight tag or an unknown signer is refused (signatures are always required for per-task packages, whatever the workspace policy says);
3. fetches only the declaration (`<path>/ahornblatt-tools.json` at the tagged commit) and the module (below), nothing else – no sources, no dependencies, no other URL;
4. checks the module digest, compiles it and puts it into a **per-pod cache keyed by commit and module digest** (emptyDir with a size limit, least recently used eviction, `max_packages`, `max_module_bytes`); concurrent tasks wanting the same commit share one fetch;
5. applies the network as **declared network ∩ task grant ∩ envelope host ceiling** (for `hosts_from_grant` packages: grant ∩ ceiling); credentials only from the envelope's `credentials`.

Time and size limits: `fetch_timeout_s` (default 30 s) and `compile_timeout_s` (default 60 s) per package, counted against the task's wall clock; a failure fails the task with `package_unavailable`, not the pod. The pod's egress for packages is the catalog's git host and the module host only.

**How the WASM module gets there – decided: a prebuilt module published with the signed tag, no build in the worker.**
- The worker image is the CLI image (ADR-0096) **without** cargo and the `wasm32` target. The package repository's release step builds the module in CI (reproducibly, the same tool build as `ahornblatt-tools pack`) and publishes it as a release asset or OCI artifact; the **signed tag annotation** carries the digest (`ahornblatt-module: <path> sha256:<hex>`). The worker trusts the digest because the tag signature covers it and checks the downloaded bytes against it – one trust root (the SSH signer), no extra key. A cosign-signed OCI artifact (ADR-0107, `oci_keys`) is accepted as an equivalent second path.
- **Reason:** building in the pod would put a Rust toolchain (more than 1 GB) into every worker image and run a compiler and build scripts of third-party code next to the envelope's secrets, with minutes of CPU on a cold cache; a prebuilt module is a few hundred KB, verified by hash, and only ever runs inside the WASM sandbox. The cost moves to the package repository (a CI release job, the annotation written by a small tool), which exists once.
- A build-enabled worker image (the builder toolchain in the image) stays possible later for packages without published modules, only on request.

### D6 - Synchronous and streamed first
Synchronous and streamed tasks only; A2A tasks stay in the pod's memory as today, so with several replicas `GetTask` only works on the pod that ran the task. A durable task store or a queue with asynchronous `GetTask` across replicas (and KEDA on its length) is a later stage.

### D7 - Nothing is kept
`contextId` is **refused** with a clear error (`worker_tasks_have_no_context`), not silently ignored. History comes only from the caller via `context.messages`; attachments via `context.files` (ADR-0081). No chat store, no long-term memory, no kv store between tasks; the temp directory and all run state are deleted after the task. Checkpoints and resume are not offered (a failed task is sent again).

### D8 - Dangerous features off in stage 1
Code nodes and edge transforms, inline tool code, `tools_dir`, `self_tools`, the `command` group, MCP over stdio, approvals and user input/output (there is no human at a worker), local sub-agent files: forbidden in stage 1. Later they become allowable per envelope through `allow` flags, one ADR addendum each.

### Envelope format
Part of the harness file:

```json
{ "version": 1, "name": "research-worker", "mode": "worker",
  "worker": {
    "models": ["anthropic:claude-sonnet-*", "openai:gpt-5-mini"],
    "builtin_tools": ["think", "todo", "file"],
    "tool_packages": [
      { "git": "https://github.com/agentsw0rk/ahornblatt-tool-packages", "path": "fetch", "tag": "fetch-v1.0.0" } ],
    "package_catalogs": [
      { "git": "https://github.com/agentsw0rk/ahornblatt-tool-packages", "signers": ["owner-tags"],
        "packages": { "atlassian": "^1", "github": "^1" } } ],
    "network": { "allowed_hosts": ["*.atlassian.net", "api.github.com"] },
    "credentials": ["ATLASSIAN_EMAIL", "ATLASSIAN_API_TOKEN", "GITHUB_TOKEN"],
    "agent_tools": ["harness:reviewer"],
    "allow": { "code": false, "self_tools": false, "command": false, "mcp_stdio": false },
    "limits": { "max_cost": 0.50, "max_tokens": 200000, "max_steps": 200,
                "max_tool_calls": 50, "max_duration_s": 600 },
    "concurrency": 4, "queue": 16, "max_spec_bytes": 65536,
    "package_cache": { "max_bytes": "512Mi", "max_packages": 32 },
    "sandbox": { "runtime_class": "gvisor" } },
  "replicas": 2 }
```

A pool: `{ "version": 1, "name": "shared-workers", "mode": "worker", "pool": { "envelopes": ["research-worker", "summarizer"] }, "replicas": 3 }`, the envelopes as their own harness files whose `replicas` are ignored while they are served by a pool.

### Task format
A2A `data` part or `/run` body:

```json
{ "envelope": "research-worker",
  "spec": { "spec_version": 1, "name": "summarize-issue",
            "model": { "provider": "anthropic", "id": "claude-sonnet-4-5" },
            "tool_packages": [ { "git": "https://github.com/agentsw0rk/ahornblatt-tool-packages",
                                 "path": "atlassian", "tag": "atlassian-v1.2.0",
                                 "grant": { "allowed_hosts": ["acme.atlassian.net"] } } ],
            "strategy": { "kind": "react" } },
  "input": "Summarize PROJ-123 and its linked issues.",
  "context": { "messages": [], "files": [] },
  "limits": { "max_cost": 0.10 } }
```

Task limits are `min(task, envelope)`. The result is the task artifact (A2A) or the `/run` response; usage and cost are in the final status.

### The admission check
A pure function `admit(&WorkerEnvelope, &AgentSpec) -> Result<AgentSpec, Vec<Violation>>` in `ahornblatt-spec` (types in `ahornblatt-spec-model`, no IO), each violation with a JSON pointer. A task with violations fails before any model call (failed state with the list). Rules per field of `AgentSpec`:

| Field | Rule |
|---|---|
| `spec_version`, `name`, `system_prompt`, `types`, `input`, `output` | allowed; `name` only for logs |
| `model` (incl. `fallbacks`), models in nodes (planner, critic, summary, moderation, embedding) | every `provider:id` matches an entry of `models` (glob on the id) |
| `tools` (inline code) | refused unless `allow.code` |
| `tool_packages` | an entry equal to an envelope entry (same locked digest), or a git reference inside `package_catalogs` (D5); grant ⊆ `network.allowed_hosts` |
| `skills` | git skills only from `package_catalogs` repositories with a signed tag; local directories refused |
| `mcp_servers` | HTTP only, host ⊆ `network.allowed_hosts`; stdio refused unless `allow.mcp_stdio` |
| `agent_tools` | `url` only an envelope target; local `spec` files refused (no base directory) |
| `builtin_tools` | groups ⊆ `builtin_tools`; `root` set by the worker (task temp directory), a given `root` refused; `command` only with `allow.command`; `user` refused |
| `knowledge` | refused in stage 1 (indexing per task costs time and money) |
| `long_term_memory` | refused (D7) |
| `tools_dir` | refused |
| `limits` | allowed, clamped to the envelope (`min`) |
| `self_tools` | refused unless `allow.self_tools` |
| `subgraphs`, `strategy`, `graph` | allowed; nodes of kind `code`, `on_code`, edge `transform` refused unless `allow.code`; approval and user nodes refused |
| `${VAR}` anywhere (headers, MCP, A2A, grants) | only names in `credentials`; others refused, so a task cannot read secrets it was not given |
| whole spec | serialized size ≤ `max_spec_bytes`; must pass `spec validate` as today |

**The guard test:** a test walks the JSON schema of `AgentSpec` (it derives `JsonSchema` with `deny_unknown_fields`) including the nested node, tool and server types, and **fails when a property has no entry in `admit`'s rule table**. A new spec field therefore cannot reach a worker unclassified; an unclassified field is refused.

### Callers, secrets, observability
- **Auth of callers:** unchanged server auth – SPIFFE callers file and automatic grants for harness callers, user tokens, `on_behalf_of` transaction tokens. Optional per envelope: `callers`, restricting which identities may send tasks. A per-caller rate limit is later.
- **Secrets:** the pod gets only the envelope's `credentials` as environment (Secret references, as for interpreted harnesses); a task names them and never carries values. Literal secrets inside a task spec are refused like in `spec validate`.
- **Observability:** task id = run id = A2A task id. JSONL events and OTel spans carry `worker.task_id`, `worker.envelope`, `worker.spec_sha256` (canonical JSON) and the caller (SPIFFE ID or user) and continue the caller's trace (ADR-0123). Usage and cost per task in the final status (A2A metadata) and `agent_completed`. One **audit line** per task: time, caller, envelope, spec hash, `admit` verdict (violations by pointer), per-task packages with commit, cost, outcome. The spec content is not logged by default (`log_specs: true` in the envelope for debugging).

## Consequences
- A caller can run any strategy, graph or plan on shared compute without a deployment per agent; each task starts clean, so context does not drift.
- `admit` becomes a security boundary of the same weight as the tool policy; every spec change needs a rule (enforced by the guard test).
- The worker image stays the CLI image; no image build per worker.
- Package repositories that want per-task use publish modules with digests in signed tags (a release tool and a CI template for package repositories).
- Per-task provisioning (package fetch, MCP connect) adds latency to the first task; the cache hides it afterwards.
- With several replicas only synchronous and streamed tasks are reliable until the later stage of D6.

## Alternatives considered
- **A new strategy kind `worker`:** rejected – a strategy is behaviour inside a spec; the worker is about where specs come from and what bounds them.
- **Job per task from the start:** strongest isolation, but seconds of start time per task, a dispatcher with rights to create Jobs and no shared package cache; later option.
- **LLM-written specs (`run_on_worker`) in stage 1:** rejected for now – the spec would come from model output influenced by untrusted input; with a caller-owned spec a reviewer sees what runs. Later, only on request.
- **Keeping the context in snapshots** (durable sessions, files restored per turn): rejected – it is exactly the long-running context this ADR avoids, and it needs a store and snapshot machinery.
- **Building per-task packages in the worker pod:** rejected, see D5.

## Stages
| Stage | Content | Commits (rough) |
|---|---|---|
| 0 | This ADR, features F09.12-F09.18 | 1 |
| 1 | Envelope types, `admit` with table tests per rule and the guard test (spec-model, spec) – **done 2026-12-14** | 8-10 |
| 2 | Host: load a spec tree from memory, per-task temp directory; `ahornblatt worker serve --envelope …` with A2A data part, `/run`, limits, concurrency, queue, max duration, envelope packages at start, audit line – **done 2026-12-15** (see the addendum) | 10-12 |
| 3 | Harness mode `worker`: parse, render (ConfigMap, replicas, egress), pool, sandbox class (RuntimeClass check), deploy/undeploy, k8-ops CLI; docs and a tested example – **done 2026-12-15** (see the addendum) | 8-10 |
| 4 | Per-task signed packages: `package_catalogs`, tag verification, module digest from the tag annotation, per-pod cache, limits; release tool and CI template for package repositories – **done 2026-12-15** (see the addendum) | 8-10 |
| 5 | Callers: `worker_spec` on `agent_tools`, checked against the target envelope, grants | 5-7 |
| 6 | Studio: agent type *Worker*, envelope inspector, test task with `admit` violations at their pointers, edges; smoke and light e2e | 8-10 |
| 7 | Later: durable tasks/queue and asynchronous `GetTask`, KEDA, Job per task, `run_on_worker`, signed specs, build-enabled worker image, dangerous features per envelope | – |

## Risks
- **Gaps in `admit`:** a field or node kind classified too loosely is code or network the envelope did not allow. Mitigation: refuse by default, the guard test, table tests per rule.
- **Prompt injection through task input** stays a property of the caller's spec; the envelope limits what an injected model can reach.
- **Cost abuse** by many callers: per-task limits exist, a per-caller budget and rate limit do not yet.
- **Pool union:** a pool's pods hold the secrets and egress of all its envelopes (mitigated by the same-trust-level recommendation and the validation warning).
- **Supply chain of per-task packages:** a compromised signer key publishes a malicious module; the WASM sandbox, the network intersection and the allow-list with version ranges bound it; key rotation goes through the studio-wide trusted keys.
- **In-memory tasks** are lost when a pod restarts; callers resend.

## Open points
- ~~Glob syntax for `models` and how it interacts with fallbacks~~ – decided in stage 1, see the addendum.
- Exact A2A field names for the data part and the busy rejection against A2A 1.0.
- Format of the tag annotation for module digests (one line per module) and the name of the release tool.
- Whether inline sub-specs in `agent_tools` (instead of local files) come in stage 5 or later.
- Whether `knowledge` with a prebuilt index from the envelope (no indexing per task) is worth allowing.

## Addendum 2026-12-14: stage 1 (F09.12) done

`WorkerEnvelope` and its parts live in `ahornblatt-spec-model` (`src/worker.rs`, strict `parse`, `check()` with pointers), `admit` and the guard test in `ahornblatt-spec` (`src/worker/`: `admit.rs`, `rules.rs` = the rule table, `schema.rs` = the schema walker, `guard.rs`). No IO, no signature check (stage 4), no harness mode (stage 3).

### Decisions
- **Glob syntax of `models` (open point settled):** `provider:id-glob`, split at the first `:`. The provider must match exactly (no `*` in it); in the id `*` matches any run of characters, also none; every other character matches itself (no `?`, no classes). The same patterns apply to `model`, **every** entry of `fallbacks`, `model.allowed` (`provider/id`), the models of subgraphs and the models of nodes (`set_model`, `llm_moderate` with its own model, `decide` with an `llm` model); one fallback that does not match fails the spec, with the pointer of that fallback. An `llm_moderate`/`decide` node without its own model uses the main model, which is checked anyway.
- **Hosts:** a grant host is inside the envelope when an envelope entry equals it, or `*.domain` covers it; a grant `*.d` needs an envelope entry `*.d` or a wider `*.base`. MCP servers must use `https://` and a literal host (no `${VAR}` in the host).
- **Version ranges** of catalog allow-lists: `^1`, `~1.2`, `1.2.3` (= caret), `>=1.0.0, <2.0.0`, `=`, `<`, `<=`, `>`, `*`; no pre-release tags (such a tag is refused). The tag is `<package>-vX.Y.Z`; `path` must end in the package name; only `tag` pins a catalog package (`rev` and `branch` are refused).
- **Root of file tools:** a given `builtin_tools.root` is refused; the returned spec keeps `root` unset and the worker sets it (stage 2). The normal validation runs on a copy with a placeholder root, so file tools do not fail it.
- **Clamping:** the returned spec carries `min(task, envelope)` for `max_steps`, `max_tool_calls`, `max_tokens`, `max_cost`, `max_prompt_tokens`; a ceiling the task lacks is set. `max_duration_s` of the envelope is not part of a spec and is applied by the host.
- **Size:** counted on what the caller wrote (a `strategy` counts, the graph it expands to does not).
- **`${VAR}`:** every string in the spec is scanned (prompts included, so a literal `${X}` in a prompt is refused unless `X` is a credential); `command.env` names must be credentials or `PATH`.
- **Node kinds** are an explicit allow-list in `rules.rs`; the guard test fails when the node or condition catalog gets a kind that is not decided. There are no approval or user node kinds in the catalog; the human-facing parts are the `user` tool group (always refused) and `approval` (refused).
- **Runtime:** a property without a table row is refused by `admit` at run time too (the walker follows the schema over the serialized spec).

### Stage 1 classification of fields added after 2026-12-08
| Field | Classification |
|---|---|
| `definition` (all parts: `schema_version`, `id`, `version`, `role`, `goal`, `backstory`, `working_principles`, `autonomy`, `result`) | allowed: it is prompt text and the result contract, grants nothing; the contract is a good fit for a worker (a caller wants a structured result) |
| `definition_file` | not a field of `AgentSpec` (the loader resolves it before parsing); a worker only sees the inline `definition`, so the file form cannot reach `admit` |
| `approval` (`approval.tools`) | refused: nobody can answer at a worker |
| `self_tools.confirm` | with `allow.self_tools` it must be `false` (no human confirms); `self_tools.save` refused (`tools_dir` does not exist) |
| `result` / `report_result` | `report_result` node kind allowed; the result contract is `definition.result` |
| schedules | a harness feature (`Harness::schedules`), not part of `AgentSpec`; not touched |
| `timeout` on `mcp_servers.*` and `agent_tools.*` | allowed (validated, at most 2 h; the task wall clock still bounds it) |
| `mcp_servers.*.transport`, `.resources`, `.tools` | allowed |
| `mcp_servers.*.auth`, `mcp_servers.*.workload_api`, `builtin_tools.git.auth`, `builtin_tools.command.workload_api`, every `network.auth` | refused: a task must not present or hand out the worker's workload identity to MCP servers, git hosts, programs or tool grants |
| `agent_tools.*.auth` with `harness:` references | allowed: the target is an envelope target, so the identity goes only where the operator allowed |
| `agent_tools` `harness:<name>` | the url must equal an envelope `agent_tools` entry (`harness:<name>` or a URL), like any URL |
| `model.allowed` | every entry must match `models` |
| `model.temperature`, `.think`, fallbacks' sampling fields | allowed |
| `tool_packages[].config`, `.network` (per tool), `.as`, `.tools` | `config`, `as`, `tools` allowed; `network` grants must stay inside `network.allowed_hosts` (the task example's `grant` is the field `network`) |
| `tools[].network`, `self_tools.network` | grants inside `network.allowed_hosts`; `auth` refused |
| `network.insecure_http`, `max_response_bytes`, `request_timeout_ms`, `methods`, `headers` | allowed (bounded by validation; header placeholders follow the `${VAR}` rule) |
| `builtin_tools.git`, `.command` sections | `git.repo_url` host inside the hosts, `git.use_token` needs `GIT_TOKEN` in `credentials`, `command.env` names inside `credentials`, `command.shell` and `i_understand_shell` refused (shell mode needs approval); `command.approve_each_call`, `timeout_secs`, `max_output_bytes` allowed |
| `knowledge` (with `store`, `urls`, `inject`, …), `long_term_memory` (with `vector_store`) | refused as a whole |
| `limits.max_prompt_tokens` | clamped like the other limits |
| `subgraphs.*.self_tools`, `subgraphs.*.model` | `self_tools` like the top-level one, `model` like the main model |
| `skills[].names`, `.path` | allowed; `dir` refused, `git` must be a catalog repository pinned by `tag` |
| `strategy` (`single_run`, `react`, `verified`, `chat`) | allowed: strategy templates contain no models, code or hosts |
| node kinds `store`, `load`, `decide`, `agent`, `parallel`, `plan`, `goap`, `for_each`, `compress_history`, and the rest of the catalog | allowed; `code` refused unless `allow.code`; an unknown kind refused |

Reviewer: the points that go beyond the table of the ADR are the refusal of `auth`/`workload_api` towards MCP/git/command/grants, the `https`-only rule for MCP servers, the scan of prompt text for `${VAR}`, and the refusal of shell mode.

## Addendum 2026-12-15: stage 2 (F09.13) done

`ahornblatt worker serve --envelope <file>` serves one envelope. The pipeline is `worker::Worker` in `ahornblatt-server` (`src/worker/`: `mod.rs` = pipeline, limits, slots, `http.rs` = `/run`, `/run/stream`, A2A, `audit.rs`, `masking.rs`); the CLI command is `crates/apps/ahornblatt-cli/src/commands/worker.rs`; the host got `AgentLoader::load_in_memory(spec, base_dir, sink)`.

### What a task goes through
1. Body read strictly (`{ envelope?, spec, input, context?{messages,files}, limits? }`, unknown fields refused); `contextId`/`context_id`/`conversation_id` refused with `worker_tasks_have_no_context` (D7); a named `envelope` must equal the worker's name (`unknown_envelope`).
2. Size (`max_spec_bytes`), parse, the task's `limits` lowered into the spec's (`min`), `admit` (violations with pointers; 422 / A2A `TASK_STATE_FAILED` with a data part `{ error: { code, message, violations } }`) – nothing has run.
3. A slot: `concurrency` run, `queue` wait, then busy (503 with `Retry-After: 1` / `TASK_STATE_REJECTED`).
4. A task directory under the worker's `--work-dir`, `builtin_tools.root` = `.` there, the tree loaded from memory (no file for the spec), a fresh `AgentContext` and tool shelf, history only from `context.messages` (a throwaway in-memory store), no memory, no checkpoints, `context.files` as attachments, `min(task, envelope).max_duration_s` as wall clock; directory and state are dropped with the future, also on timeout (504 `max_duration_exceeded`).
5. One audit line (also for refused and busy tasks).

### Decisions and deviations
- **The envelope file** is a bare `WorkerEnvelope` (name = file stem or `--name`) or the `worker` section of a harness-shaped file (`{ version, name, mode, worker, replicas }`); the harness mode itself is stage 3.
- **`log_specs`** is a new envelope field (default off).
- **Observability:** `agent_starting` has `worker: { task_id, envelope, spec_sha256 }` (from `RunContext.worker`, so sub-agents carry it), the spans get `worker.task_id`, `worker.envelope`, `worker.spec_sha256`; `spec_sha256` is `ahornblatt_spec::json_sha256` of the spec as received (canonical JSON). The audit line has the `admit` verdict as pointers only, the package references of the task spec (`git#path@tag`), cost and outcome; the commit of a package is not in it yet (the lock has it; per-task packages with commits are stage 4).
- **Masking:** the values of the envelope's `credentials` are read from the environment at start and replaced by `***` in results, error texts, SSE events, A2A parts and audit lines. It masks exact values (and their JSON-escaped form); a derived form (base64, a prefix) is not recognised – the tool network layer's own masking of headers stays as it is.
- **A2A:** `contextId` is `contextId = task id` in answers (a client sending it back is refused with the clear error); `CancelTask` knows finished tasks only (-32002) and answers -32001 for a running one (the wall clock is the stop); `GetTask` works on the pod that ran the task (D6). The busy answer is `TASK_STATE_REJECTED`.
- **Envelope tool packages:** resolved at start from `ahornblatt.lock` next to the envelope (`--locked`, tool policy `ahornblatt.toml` next to it or `AHORNBLATT_TOOL_POLICY`) by loading a synthetic spec that lists them – the worker does not start when that fails. Every task directory gets a copy of the two files so the task's own resolution is `--locked` against the same lock and hits the package cache. **Not done:** the WASM module is compiled again for every task that uses packages, not once and shared (the loader builds the sandbox runtime per load); sharing the compiled modules needs a package runtime that the loader can take from outside – left for the stage that adds the per-pod cache (stage 4). Catalog packages (`package_catalogs`) pass `admit` but fail at load under `--locked`: they are stage 4.
- **Not in stage 2:** per-caller restriction `callers` of the envelope, rate limits, the credential check `harness validate` (stage 3), `Retry-After` is a constant 1 s, a pod's `GetTask` across replicas (D6).

## Addendum 2026-12-15: stage 3 (F09.14) done

The harness mode `worker` parses in `ahornblatt-spec-model` (`mode`, `worker`, `pool`; pointers such as `/worker/concurrency`, `/pool/envelopes/1`; `check_pool` for the rules that need the named harnesses), renders in `ahornblatt-agent-deploy` (`worker`: the ConfigMap `ahornblatt-worker`, the mounts and the `--envelope` paths; `render_worker_harness`, `gather_worker_egress`, `check_runtime_class`), deploys with `ahornblatt-k8-ops agent deploy --harness` and is checked by `ahornblatt harness validate` (`ahornblatt_agent_tree::worker_source` is the one reader of what a worker harness serves). The server selects a pool member by the task's `envelope` (`WorkerPool`; unknown or missing names are refused before `admit`; one member needs no name).

### Decisions and deviations
- **Envelope mount path:** `/etc/ahornblatt-worker/<name>/envelope.json` (and `ahornblatt.lock`), one folder per envelope, ConfigMap `ahornblatt-worker`, instead of next to `ahornblatt.toml`: the credential sources are mounted at `/etc/ahornblatt` and `worker serve` copies the files beside an envelope into every task directory, which must never include them. The file is the harness-shaped document `{ version, name, mode, worker }` that the CLI already reads.
- **Harness without a spec:** `Harness.spec` stays a `String` (empty for a worker harness) to leave the code that reads ordinary harnesses unchanged; code that opens `spec` of a worker harness fails with the usual unreadable-file error (the studio, stage 6) and `render_harness` / `harness generate` refuse a worker harness with a clear message.
- **Pool:** `{"mode":"worker","pool":{"envelopes":[…]},"replicas":N}`; the named files are worker harnesses of the same workspace (their `replicas` and `image` are ignored). `harness validate` and `agent deploy` refuse a missing member, a non-worker member, a pool of pools and different `sandbox.runtime_class` values, and warn about differing `credentials`. One Deployment serves all members; its egress is the union.
- **Credentials:** no `secretKeyRef` environment. The values come from the agent's `ahornblatt.toml` mapping (OpenBao) like for every agent; deploy only warns for a credential that nothing maps. (The ADR text of D4 left this open.)
- **Resources of the pod:** a `1Gi` `emptyDir` for `/work`; the memory limit of the pod is the harness's `resources.memory` (default of every agent), so a worker that runs heavy tasks sets it.
- **RuntimeClass:** `deploy` reads `node.k8s.io/v1 RuntimeClass` (`kinds::RUNTIME_CLASS`) and stops before any write when it is missing; `--render` checks it as well (it reads the cluster anyway). The studio's ClusterRole has no `get runtimeclasses` yet: it is part of the studio stage.
- **`harness validate`:** a new command (`ahornblatt harness validate <file>`), for every harness; for a worker harness it also reads the pool's members.
- **Undeploy:** `plan_undeploy` includes the ConfigMap `ahornblatt-worker`; `apply` deletes it when an agent that was a worker is deployed as something else.

### Not done in stage 3
- **`callers` on the envelope:** there is no such field. The callers of a worker are those of the agent (`agent allow`, `harness:` references); a per-envelope restriction would need a second enforcement point in the server and a decision on how it relates to the callers ConfigMap, which `agent allow` owns. Left for the stage with `worker_spec` (stage 5).
- The tool policy `ahornblatt.toml` next to the envelope is not mounted, so envelope tool packages are resolved under the default policy; only the lock is carried.
- Grants for `harness:` entries of a worker's `agent_tools` (stage 5); the studio (stage 6); a real cluster (everything is tested against the fake API server and by rendering).

## Addendum 2026-12-15: stage 4 (F09.15) done

A task spec may name a package of an allowed catalog (`git` + `path` + `tag`). `admit` checks the pure part (catalog, name allow-list, tag version range); the worker repeats it and then resolves the package: `ahornblatt-toolpkg` `release` (`ReleaseResolver`), used by `ahornblatt-server` `worker/packages.rs`. No git binary is needed: libgit2 fetches the tagged commit, the SSH signature is verified in pure Rust (`ahornblatt-git` `verify_tag`).

### What happens per package
1. The tag must be an **annotated, SSH-signed** tag whose signer is one of the catalog's `signers`. A lightweight tag, an unsigned tag or an unknown signer is refused whatever the workspace policy says.
2. Only `<path>/ahornblatt-tools.json` of the tagged commit is read; no sources, no dependencies, no other URL.
3. The prebuilt module is downloaded from the module host, and its SHA-256 must equal the digest in the signed tag message (`ahornblatt-module: <path>/<module file> sha256:<hex>`). The signature is the one trust root; the module host needs no trust.
4. The module goes into the per-pod cache (`<work dir>/.package-cache/<envelope>`, keyed by commit and module digests; LRU, `package_cache.max_bytes`, `max_packages`, `max_module_bytes`); concurrent tasks that want the same tag share one fetch.
5. The tool's network is the declared one cut by the task's grant and by the envelope's `network.allowed_hosts` (a tool that keeps no host is refused); header placeholders must name envelope `credentials`.
6. Any failure fails the **task** with `package_unavailable` (HTTP 502, A2A `TASK_STATE_FAILED` with the code in the data part), never the pod. `fetch_timeout_s` (30) bounds each download, `compile_timeout_s` (60) the load of a task that has such packages; both count against the task's wall clock.

### Decisions and deviations
- **Annotation key** is `<path>/<module file>` (one line per module) instead of `<path>` alone, because a package may have several modules; the asset is named `<package>-<module file>`.
- **Module host (decided):** the default is the release layout of the catalog host, `<git url without .git>/releases/download/{tag}/{file}`; a catalog may set `module_url` (an `https` template with `{tag}` and `{file}`) for another host (an object store, Forgejo). The egress of the pod allows the catalog's git host and the module host; for GitHub catalogs also `release-assets.githubusercontent.com` and `objects.githubusercontent.com` (assets are redirected there; at most 3 redirects are followed, each must stay on an allowed https host).
- **Tag checked every time:** a cache hit skips the download, not the tag verification (the tag is fetched again), so a moved or revoked tag is noticed on the next task. The git fetch downloads the shallow pack of the tagged commit although only the declaration is read; the sources are never written anywhere.
- **Compile is not shared:** the loader compiles per load, so the module is compiled again for every task (the stage 2 limitation stays for compiled code); only the verified bytes are cached. `compile_timeout_s` wraps the whole load of a task with per-task packages.
- **Stage 2 gap closed:** catalog entries are resolved by the worker and removed from the spec before the loader (which runs `--locked`) sees it; the tools are handed over with `AgentLoader::with_extra_package_tools`.
- **Signers:** the names in `signers` are principals of a file `allowed_signers` next to the envelope (`<key name> <ssh public key>`); `worker serve` refuses to start without it when the envelope has catalogs, and `agent deploy` puts it into the ConfigMap. The automatic copy of the studio-wide trusted keys is part of the studio stage 6.
- **Events** are JSON lines on the audit sink (`worker_package`, and `worker_package_step` for fetch, verify, cache hit and eviction), not new `AgentEvent` variants; the audit line has `released` per package with git, path, tag, commit, signer and module digests. Secrets never appear in them (masking).
- **Not implemented:** the second path of D5 (OCI with cosign) for per-task packages; catalogs are git only.
- **Release tool:** `ahornblatt-tools release <dir> --path <path>` builds like `pack`, writes `release/assets/<package>-<module>` and `release/tag-message.txt`; `release --workflow` prints a CI workflow for package repositories (builds, creates the signed tag, publishes the assets). Nothing is published by the tool itself.

## Addendum 2026-12-15: stage 5 (F09.16) done

An agent calls a worker through an `agent_tools` entry with `worker_spec`; the spec file of the caller's tree is the task of every call, `spec validate` and `harness generate` check it against the target's envelope.

### Decisions
- **(a) Field shape.** `AgentToolSpec` gets two optional fields: `worker_spec` (path of a spec file, relative to the spec that holds the entry, below its folder) and `envelope` (the pool member whose envelope applies). The entry is `{ "url": "harness:<worker>", "worker_spec": "task.json", "description": "…", "envelope"?: "<member>" }`. Rules (`ahornblatt-spec`, pointers at the entry): `worker_spec` needs a `url` and no `spec` (`WorkerSpecNeedsWorkerUrl`; a `url` that is already an address is allowed – an image's copy of the spec holds the resolved address, and a worker outside the workspace can be called by address, with nothing to check at validate time), a non-blank path, and a `description` (the model's tool text, like a local sub-agent); `envelope` needs `worker_spec` and is a harness name. The file is read by `ahornblatt-agent-tree` (below the folder of the spec, self-contained – `tool_files` and `definition_file` are refused because the worker gets the document alone – and parseable as an `AgentSpec`).
  - **Strict parsing, schema, admit guard.** Both fields are plain optional properties with `deny_unknown_fields` as before. `admit` has a row for each in `worker/rules.rs`, **`Refuse`**, so the guard test stays green and the refusal is by default: a task spec cannot use `worker_spec` or `envelope` (a worker does not start workers; there is no file to send). A worker still calls envelope targets by `url` only. The refusal text names the rule.
  - **Assistant schema bound.** The studio's prompt/schema bound of 60000 characters is untouched: the two fields add two short property descriptions to the `agent_tools` schema that the assistant sees, the test `the_prompt_for_the_examples_workspace_stays_compact` stays as it was and passes. Nothing was trimmed elsewhere and the field was not hidden from the assistant's schema. The test first showed 60503 characters; the doc comments of the new fields were kept to one line each and the long ones of the two `timeout` fields and `ModelSpec.allowed` were shortened (same facts, the reference documents them in full), which gives a result below the unchanged bound.
- **Check against the envelope.** The target is the worker harness named by the `harness:` reference (`worker_source`: its envelope, or for a pool the named member; a pool with several members needs `envelope`, a one-member pool does not; a name that is no member is an error at `…/envelope`). `admit` runs over the file (read like the worker reads a task: `AgentSpec::from_json`), violations are reported as `<file>:/agent_tools/<id>/worker_spec<pointer>: outside the envelope '<name>': <message>`. A target that is not a worker harness is an error at `…/worker_spec`. The check runs in the read phase when harness links are present (`harness generate`, the studio's build, local runs) and, for `spec validate`, as `check_worker_specs(&tree, &links)` over the tree read without links, when the spec lies in a workspace. Outside a workspace nothing is known about the target, the file is still read.
- **Runtime.** `Child::Worker { name, url, spec, envelope }` in the agent tree; the loader turns it into the A2A client's `worker_tool`: the tool takes `{ request }`, and every call sends `SendMessage` (or `SendStreamingMessage` when the card streams) with the data part `{ spec, input, envelope? }` – the same body as `POST /run`. `input` is the request text; when the spec's `input` type is not `string`, the request must be the JSON of that type (an error naming the type otherwise). The retry, timeout, SPIFFE and trace rules of every A2A call apply unchanged. In a local run (`for_local_run` links) the file runs as a local sub-agent instead. `harness generate` copies the file into `app/` (`CompanionKind::WorkerSpec`), so a deployed caller needs no source tree; `check_harness_types` skips these entries (a worker has no root spec, text goes in and out).
- **(b) Grants.** Nothing new for an agent that calls a worker: its `harness:<worker>` entry is read like any other reference, so the automatic grants (`harness_references`: SPIFFE caller at the target, NetworkPolicy ingress) and the egress derivation (address of the target) work as they did. What was open for a **worker as caller** (stage 3): a worker harness has no root spec, so the grant code found no references. It now reads the `harness:<name>` targets of the envelope's `agent_tools` (a pool: the union of its members') through `references_of` in `ahornblatt-cluster-setup`, used by `grant_callees` (deploy of the caller) and `admit_callers` (deploy of the target). `agent allow` stays the manual path and the owner rule is unchanged.
- **(c) `callers` on the envelope: not added.** The callers of a worker remain those of the agent (`agent allow`, `harness:` references): one place decides who may reach the pod, in the NetworkPolicy and the callers ConfigMap, and the audit line names the caller of every task. A second list in the envelope would need a second enforcement point in the server that has to agree with the ConfigMap, which `agent allow` owns, and the envelope would stop being only a statement of what a task may do. A real need (several callers of one worker with different rights) is better met by separate worker harnesses (separate envelopes, separate `agent allow`). It can be added later as an optional list without changing what exists.
- **(d) Inline sub-specs** instead of files stay later: they would need the spec inside the caller's spec (size, strategy expansion, the guard rows twice) and give nothing the file does not; the file is also what the studio shows and `file_references` lists.

### Deviations and what is not covered
- The pool member check is at the caller's validation; a deployed pool may serve other members than the files in the workspace say (the worker checks every task anyway).
- `worker_spec` with a `harness:` target that is **not** a worker harness is refused (even though an ordinary agent could be sent a spec); there is no use for it.
- Types: a flow step (`agent` node, `for_each`) that uses a worker entry is not type-checked against the worker spec (A2A carries text; a typed input is given as JSON in `request`).
- Nothing was run against a real cluster: the worker and the caller run in tests (server tests with a model stand-in), the grants against the fake API server.

## Addendum 2026-12-15: stage 6 (F09.17) done, with two parts left open

The studio creates, shows, validates, deploys and tests worker harnesses. Backend in `ahornblatt-studio` (`worker_api`, `deploy_api`, `test_call`, `egress_api`), frontend in `studio/web` (worker panel beside the file editor, *Worker* in *+ Agent → New spec…*).

### Decisions
- **A worker is a file, not a canvas object.** A worker harness has no root spec, so it opens in the file editor with a panel (`WorkerPanel`) instead of the overview; the harness list shows it without publish badge and without problem. `GET /harnesses` lists it with `mode: "worker"` and without `spec`. Everything that needs a project refuses it with `400 worker_has_no_project` (`:generate`, `:build`, `:release`); the publisher skips it.
- **One validator.** `GET …/worker` and `POST …/worker:check` use `ahornblatt_host::project::check_harness` and `WorkerEnvelope::check` (`harness validate` and the pool cross-file rules); `Harness::parse` reports only the first envelope problem, so the studio lists all of them from `WorkerEnvelope::parse` and `check`, with pointers `/worker/...` and `/pool/envelopes/i`. `check` takes the envelope of the editor text, saved or not.
- **Local admit before the cluster.** `POST …/worker:admit` and the test call run the same pipeline as the worker (size bound, `AgentSpec::from_json`, `admit`) and refuse a violating task with `422 outside_envelope`, lines `pointer: message`, before the port-forward. A pool needs `envelope` (`unknown_envelope` lists the members).
- **Test call over `/run/stream`**, not A2A: the body is `{input, spec, envelope?}` (the worker's route denies unknown fields, so there is no `user_id`); a workspace spec file is read by the studio and sent inline. `TestCallBody` gets `spec`, `spec_path`, `envelope`; the trial module's request has an optional `worker` task.
- **Deploy without a build.** The image is the harness `image`, else `schedule_image` of `[harness]`, else `ghcr.io/agentsw0rk/ahornblatt:<version>` of a release studio; a development studio answers `409 no_image`. Deploy calls `worker_source`, `worker_deploy`, `check_runtime_class`, `render_worker_harness` and `gather_worker_egress` (new pure `worker_egress_view` gives the *Network* group of the inspector). The credential variables a worker may name for its secrets are the envelopes' `credentials`.
- **ClusterRole.** The studio role gets `get` on `node.k8s.io` `runtimeclasses` (`EXTRA_RIGHTS`, golden `studio.yaml`; ADR-0137 text). **An existing install needs `ahornblatt-k8-ops studio deploy` again**; until then a worker with a sandbox class cannot be deployed from the studio (the check fails with the cluster's refusal).
- **Light shell.** It lists no workers (`light/agents` filters them) and has no worker creation: its gallery is made of business templates and a worker is an operator's tool. Minimal by design.
- **Assistant.** The harness listing already printed `<name>, worker`; the prompt/schema bound of 60000 characters is untouched.

### Deviations and open
- **Edges (open).** A `worker_spec` entry of a caller still maps to a sub-agent reference in the reference listing (stage 5). The workspace canvas does not draw an edge to a worker; its message now says that the target is a worker instead of "not in the workspace". A `ReferenceRole::WorkerSpec` and a drawn edge are not built.
- **Trusted keys (open).** The studio-wide trusted keys named in `package_catalogs[].signers` are not copied into the envelope's `allowed_signers`; the file next to the harness file stays the way (stage 4). A deploy without it fails with the existing error naming the missing keys.
- The envelope is edited as JSON text with live checks, not as a form.
- A workspace spec file is sent inline by the studio; a pool's member list is read from the files of the workspace, a deployed pool may serve others.
- Not proven: nothing ran against a real cluster or a real worker pod. The deploy and the test call run against the fake API server and the router tests; the browser scenario (smoke `worker`) covers create, the live check and the local admit, not a deployed test call.

## Addendum 2026-12-16: worker gaps (studio edges, trusted keys, tool policy)

Three gaps left by stages 4 to 6 are closed in three parts.

### Part 1: worker edges in the studio (display and refactoring only)
- **Reference role.** `ReferenceRole::WorkerSpec` (`worker_spec` in the API) replaces the mapping of `worker_spec` to `SubAgent`. A `Reference` of this role carries `worker`, the harness named by `harness:<name>` in the same `agent_tools` entry. The file keeps the file role *spec*.
- **Canvas.** The Workspace canvas draws an entry with `worker_spec` whose target is a worker harness of the workspace as a dashed edge `worker <tool> · <task spec file>` from the caller's agent to a **worker node** (role and kind `worker`, one per harness file, in a column right of the frames, in no spec). A pick opens the harness file. A plain `harness:<worker>` entry without `worker_spec` stays undrawn with the problem text of stage 6. The inspector of the call names the task spec.
- **Where it is used.** There was no earlier rename/delete report for other reference roles (the studio never checked uses), so this part adds the first one, limited to worker edges: the answers of `POST …/files/{path}:rename` and `DELETE …/files/{path}` carry `used_by` (kind `task_spec` or `worker_harness`, caller spec, tool, harness, file) for every `worker_spec` entry whose task spec lies at or below the path, or whose target is a worker harness file at or below it. It is computed before the change; specs that go away themselves are not callers. The studio shows the lines in its message area. Nothing is rewritten and the change is never refused because of it.
- **Open.** The worker node has no stored place (it is laid out again each time); a worker harness that is only the target of a pool member is not drawn; a harness rename inside the file (the `name`) is not reported.

### Part 2: trusted keys into the worker's `allowed_signers` (studio deploy)
- **Where the keys are.** The studio-wide trusted keys of ADR-0141 decision 9 (`trusted-keys.json` in the studio's config folder, `TrustedKeys::ssh_keys`) are SSH public key lines without a principal (they are inherited by the tool policy as `* <key>`). A worker needs *names*, so a studio key is named by **the comment after the key**; a key without a comment, or with a comment that contains a blank, has no name and is never used for a worker.
- **Resolution** (`worker_signers.rs`, run by the studio's worker deploy for every member whose envelope lists `package_catalogs`, before `worker_deploy` renders anything): for each name in `package_catalogs[].signers` (union, in order) the keys named so in the file `allowed_signers` next to the harness file and in the studio keys are looked up. Only the listed names are copied (the file's other lines are not copied either); the text written into the ConfigMap is the lines of those names.
- **Precedence (decided): none, refuse on conflict.** A name found in both with different key sets is an error naming both fingerprints; the same key set on both sides is accepted (the file's line is used). Reason: a studio key silently replacing a file key would let anyone with studio access change which key verifies a worker's packages; the reverse would hide a rotation of the studio key. A name found in neither place is an error naming it. All problems of all members are reported together as `422 invalid_harness`, before any object is applied. A key (or file line) that does not parse as an SSH public key is a problem too.
- **Inspector.** `GET …/harnesses/{path}/worker` gives each member `signers` (`name`, `source` = `file` | `studio` | `both` | `missing` | `conflict`, fingerprints); the Worker panel lists them.
- **CLI unchanged.** `agent deploy --harness` and `worker serve` use the file next to the harness only (the CLI has no access to the studio's settings). The deploy in the studio and the command line can therefore differ for the same harness file; the resulting `allowed_signers` of the pod is visible in the ConfigMap `ahornblatt-worker`.
- **Open.** A key is matched by name only (no namespaces option of an allowed-signers line is merged from the studio side); studio keys with the same comment are all taken as keys of that name.

### Part 3: the tool policy in the worker pod
- **Finding.** An ordinary agent carries no tool policy into its pod: its packages are resolved and locked when the image is built, the pod's `ahornblatt.toml` holds only the `[credentials]` mapping. A worker resolves its envelope's `tool_packages` when it starts (`--locked`, through the loader that reads the `ahornblatt.toml` next to the envelope) and resolves task packages per task, so without a policy file in the pod nothing of `[tool_packages]` was applied there.
- **Carried (decided).** `agent deploy --harness` and the studio deploy put the `[tool_packages]` rules of the nearest `ahornblatt.toml` above each member's harness file into the ConfigMap folder of that member as `ahornblatt.toml` (`PodPolicy` in `ahornblatt-agent-tree`), with the key files it names inlined under the flat names `policy-oci-<n>.pub` and `policy-signers`. `[credentials]` and `[harness]` are not copied. The studio adds its studio-wide trusted keys (cosign keys and SSH keys as `* <key>`) to those lists; they are added, never subtracted. No rules in the workspace, nothing carried.
- **Applied where.** (1) The envelope's locked `tool_packages`: the loader applies the whole policy, a violation stops the start (the `ahornblatt.toml` was already carried to the loader; what was missing was the file in the pod). (2) `package_catalogs[].git`: `worker serve` checks each against `allowed_git_hosts` before it starts and names the envelope pointer. (3) Task specs: the same file is copied into every task directory, so `tool_packages` of a task spec meet the same loader rules. (4) Catalog tags stay always signed with `allowed_signers`; the policy only tightens (no policy key can switch signatures off).
- **Fix found on the way.** The synthetic spec `worker serve` loads to resolve the envelope's packages was named `envelope-packages`, which the spec's id rule rejects; it is `envelope_packages` now (an envelope with `tool_packages` could not start).
- **Open.** `allowed_registries` has no meaning for git catalogs; the network rules (`allowed_network_hosts`, insecure http, limits) are not applied to the network a per-task catalog tool uses at run time (that is cut by the package, the task grant and the envelope's `network.allowed_hosts`); a policy given by `AHORNBLATT_TOOL_POLICY` is not carried (only the `ahornblatt.toml` file); a key file in another folder than the policy file cannot be used for a local `worker serve`; the CLI deploy does not add studio keys; nothing was run against a real cluster.
