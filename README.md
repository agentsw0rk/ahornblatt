<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/ahornblatt-logo-dark.png">
    <img src="docs/assets/ahornblatt-logo-light.png" alt="ahornblatt" width="480">
  </picture><br>
 <b>Every leaf verified.</b>
</h1>

<p align="center">
  <b>Pure Rust. Any model. Zero trust.</b><br>
  <sub>Agents from a JSON spec – interpreted or compiled, from your laptop to a governed Kubernetes cluster.<br></sub>
</p>

<p align="center">
  <sub>ahornblatt was called grauwolf until 0.1.x.</sub>
</p>

<p align="center">
  🌐 <a href="https://ahornblatt.agentswork.de">ahornblatt.agentswork.de</a>
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache%202.0-blue.svg" alt="License"></a>
  <a href="https://www.rust-lang.org"><img src="https://img.shields.io/badge/rust-1.85%2B-orange.svg" alt="Rust"></a>
  <a href="https://doc.rust-lang.org/edition-guide/"><img src="https://img.shields.io/badge/rust%20edition-2024-orange.svg" alt="Rust edition 2024"></a>
  <a href="#versioning"><img src="https://img.shields.io/badge/status-1.0--pre--release-yellow.svg" alt="Status: 1.0-pre-release"></a>
</p>

<p align="center">
  <a href="docs/user-guide/README.md">📘 User guide</a> ·
  <a href="docs/developer-guide/README.md">🧑‍💻 Developer guide</a> ·
  <a href="docs/handbuch/README.md">🇩🇪 Handbuch</a> ·
  <a href="docs/entwickler/README.md">🇩🇪 Entwickler</a> ·
  <a href="docs/adr/README.md">🧾 ADRs</a> ·
  <a href="docs/features/README.md">🗂️ Feature catalog</a> ·
  <a href="examples/specs/">📄 Example specs</a> ·
  <a href="https://github.com/agentsw0rk/ahornblatt/issues">🐞 Issues</a>
</p>

## Overview

ahornblatt is a Rust framework for building AI agents. Agents are described as a JSON **spec** 
model, system prompt, types, tools and the flow as a graph of nodes and edges – and then either
**interpreted** directly or **generated** into a standalone, type-checked Rust crate. Both modes
behave the same; equivalence tests make sure of it. Tool code from specs is compiled to WASM and
runs in a sandbox. Under the hood ahornblatt is async (tokio), uses a typed graph builder and serde
throughout, and keeps its domain core free of I/O.

### Key features

<table>
  <tr>
    <td width="33%" valign="top">🧭 <b><a href="docs/user-guide/04-flows.md">Graph flows</a></b><br><sub>Nodes and typed edges, or ready-made <code>react</code>, <code>verified</code>, <code>chat</code> strategies</sub></td>
    <td width="33%" valign="top">🧠 <b><a href="docs/user-guide/06-subgraphs-and-planners.md">Planning</a></b><br><sub>LLM planner with critic, GOAP over typed facts, parallel branches with merges</sub></td>
    <td width="33%" valign="top">🛠️ <b><a href="docs/user-guide/03-tools.md">Sandboxed tools</a></b><br><sub>Rust tools as WASM, signed packages from OCI or git, a <a href="docs/user-guide/15-the-tool-catalog.md">tool catalog</a>, MCP, skills, built-ins</sub></td>
  </tr>
  <tr>
    <td width="33%" valign="top">📚 <b><a href="docs/user-guide/07-conversations-and-knowledge.md">Knowledge &amp; memory</a></b><br><sub>RAG over documents and web pages, long-term memory, pgvector</sub></td>
    <td width="33%" valign="top">🔀 <b><a href="docs/user-guide/04-flows.md">Decisions</a></b><br><sub>Route by a typed question: options, yes/no, scale – by the model or System One</sub></td>
    <td width="33%" valign="top">🤝 <b><a href="docs/user-guide/08-external-tools-and-agents.md">Multi-agent</a></b><br><sub>Sub-agents as steps, <code>for_each</code> fan-out, remote agents over A2A</sub></td>
  </tr>
  <tr>
    <td width="33%" valign="top">🧩 <b><a href="docs/user-guide/04-flows.md">Code in graphs</a></b><br><sub><code>code</code> nodes, conditions and transforms as sandboxed Rust</sub></td>
    <td width="33%" valign="top">🤖 <b><a href="docs/user-guide/02-models.md">Any model</a></b><br><sub>Ollama, OpenAI, Anthropic, Gemini, Bedrock and more – with fallbacks and multimodal input</sub></td>
    <td width="33%" valign="top">♻️ <b><a href="docs/user-guide/09-operations.md">Reliability</a></b><br><sub>Checkpoints, resume after a crash, budgets, retries, response cache</sub></td>
  </tr>
  <tr>
    <td width="33%" valign="top">🔭 <b><a href="docs/user-guide/09-operations.md">Observability</a></b><br><sub>Events as JSON lines, OpenTelemetry GenAI traces across agents, approvals</sub></td>
    <td width="33%" valign="top">🚀 <b><a href="docs/user-guide/08-external-tools-and-agents.md">Serving</a></b><br><sub>CLI, chat, HTTP with streaming, A2A server, MCP server</sub></td>
    <td width="33%" valign="top">🏗️ <b><a href="docs/user-guide/11-code-generation.md">Code generation</a></b><br><sub>Spec → typed Rust crate, HTTP service and offline Dockerfile</sub></td>
  </tr>
  <tr>
    <td width="33%" valign="top">🔐 <b><a href="docs/user-guide/13-setting-up-a-cluster.md">Zero-trust identity</a></b><br><sub>SPIFFE mTLS between agents, secrets from OpenBao, egress lists</sub></td>
    <td width="33%" valign="top">👤 <b><a href="docs/user-guide/14-acting-on-behalf-of-people.md">On behalf of people</a></b><br><sub>Entra sign-in, Txn-Tokens across the agent chain, the person as user, grants for scheduled runs</sub></td>
    <td width="33%" valign="top">📐 <b><a href="docs/user-guide/01-getting-started.md">Spec tooling</a></b><br><sub>JSON schema, strict validation, Mermaid diagrams, a builder agent</sub></td>
  </tr>
  <tr>
    <td width="33%" valign="top">🎨 <b><a href="docs/user-guide/16-ahornblatt-studio.md">ahornblatt studio</a></b><br><sub>Draw specs on a canvas and run them there: palette from the node catalog, validation at the node, live runs with approvals, drawing together with Claude Code over MCP</sub></td>
    <td width="33%" valign="top"></td>
    <td width="33%" valign="top"></td>
  </tr>
</table>

<details>
<summary><b>All features in detail</b></summary>

* **Graph strategies:** nodes and edges with typed conditions, or ready-made strategies
  (`single_run`, `react`, `verified`, `chat`); subgraphs with their own tools and models.
* **Planning:** LLM planner with optional critic, goal-oriented action planning (GOAP) over true/false, enumeration, integer, number and free-text facts with comparison operators, counters, goal priorities, sub-agents as executors, input templates and success checks, parallel
  branches with `concat`, `index` or `llm_select` merges.
* **Tools:** Rust tool code in a WASM sandbox (inline, from files, or loaded from a directory at
  run time), ready-built tool packages pulled from OCI registries, or built from a git repository at a pinned commit (`GIT_TOKEN` for private ones), and pinned in `ahornblatt.lock` (`tool_packages`, `ahornblatt tools pull|inspect|lock`, for OCI references and `git+<url>@<rev>|tag:…|branch:…`; publish your own with `tools pack|push`, logins from `AHORNBLATT_REGISTRY_AUTH` or the Docker configuration; a tool policy in `ahornblatt.toml` restricts registries and git hosts and requires cosign-compatible signatures of OCI packages (`tools keygen`, `tools push --sign-key`) or SSH-signed git commits and tags; a **tool catalog** per registry – browsable in ahornblatt studio (view *Tool packages*: signatures, policy verdict, where used, add and update with the lockfile diff; plus **git catalogs** – repositories of packages tagged `<package>-vX.Y.Z`, by default the public `ahornblatt-tool-packages`: newest tag per package, tag signature, add to a spec, update hints, a read-only copy in the workspace – and studio-wide trusted keys) and by `ahornblatt-tools catalog list|search|show|add|remove|sync`, kept current by `push`, judged per entry by the reader's tool policy, the index optionally signed – with package metadata as OCI annotations (description, licence, build date, source and revision) and sandbox limits per tool; `ahornblatt-tools new` scaffolds a tool repository with tests and a CI workflow), skills (instruction folders the agent loads on demand with `load_skill`, from local directories or git repositories pinned in `ahornblatt.lock`, copied into generated images; `skills`), tools the agent builds for itself, Rust tools with `#[ahornblatt::tool]` and
  `#[ahornblatt::toolset]`, built-in file and user tools, `think`, a key-value store and a todo list, an opt-in `run_command` tool (allowlist of programs, cleared environment, timeout; shell mode only explicitly and with an approval per call), git tools (Jira and Confluence as the tool package `atlassian`, web requests as the tool package `fetch` with the hosts from the spec's network grant, GitHub by REST – files, branches, one commit for several files, pull requests, issues – as the tool package `github`), MCP
  servers (stdio, Streamable HTTP and the older HTTP+SSE transport, including resources), and other agents as tools – local or remote via
  A2A (`"url": "harness:<name>"` calls another harness of the workspace; address and SPIFFE identity are resolved when the project is generated; deploying or preparing a harness grants the calls of its `harness:` targets automatically and withdraws removed ones; entries are type-checked against the target's root spec, text-only); ahornblatt studio draws these calls as dashed edges between the harness frames of the Workspace tab, creates them by dragging one agent to another, draws failing ones red and runs them locally as sub-agents.
* **Knowledge and memory:** RAG over your own documents and web pages (`urls`, fetched at start with conditional requests; text, Markdown, HTML), a minimum similarity, and the best sections injected as context (`inject`) instead of or besides the search tool; conversations across runs (per user),
  long-term memory with automatic recall and remember, and history compression – down to facts;
  knowledge and memory can live in PostgreSQL with pgvector (shared by replicas, facts that expire).
* **Decisions:** route the flow by a typed question about a value – choose one of several options, answer yes/no with a threshold, or rate on a scale – answered by the model or by a System One decision service such as RKEV (`decide` and `on_decision`).
* **Workload identity for tools (ADR-0110):** `auth.spiffe` in a network grant (the package `fetch`, formerly `builtin_tools.fetch.auth`) and `builtin_tools.git.auth` call internal hosts with mTLS (the server's SPIFFE ID is checked) or a JWT-SVID instead of a token, `mcp_servers.<name>.workload_api` and `builtin_tools.command.workload_api` hand the Workload API socket to a stdio server or to allowlisted programs; `ahornblatt-git` has a test git server (push, mTLS, SPIFFE ID mapping; `examples/test-git-server/`, user guide chapters 3 and 8).
* **Acting on behalf of people (ADR-0111, stages 1 and 3):** a person signed in with Entra ID calls an agent with her access token; the agent exchanges it at the identity service (`ahornblatt identity serve`, one per trust domain, Txn-Tokens signed by OpenBao Transit) for a Txn-Token, which A2A, MCP over HTTP and package tools with `auth` pass on only over SPIFFE connections; every agent verifies it for mapped SPIFFE callers and runs with the person as its user (`on_behalf_of` in events and spans, approvals by the person only; `AHORNBLATT_IDENTITY_URL`; user guide chapter 14). In a cluster `ahornblatt-k8-ops identity install` runs the identity service with its SPIFFE identity and Transit key, `agent deploy --identity` connects agents and `identity allow` names the entry agents; people sign in on the command line with `ahornblatt login` (device code flow, tokens cached with mode 0600, `--print-token` for `curl`); `examples/delegation/` registers the applications in Entra Local and walks through the flow. **Grants (stage 3):** a person allows unattended runs once with `ahornblatt identity grant create` (a sign-in of its own with `offline_access`; the refresh token is kept in OpenBao KV by the identity service, redeemed and rotated on every run); a schedule (`ahornblatt-k8-ops schedule add`, a CronJob with its own SPIFFE ID running `ahornblatt call`) calls the entry agent with `Ahornblatt-Grant`, and the run acts for the person (`on_behalf_of.grant`), checked against the `grants` section of the identity policy (`identity allow --grants|--trigger`); admins list and revoke with `identity grants`. **Schedules in the harness file (ADR-0148):** a harness lists `schedules` (cron, time zone, input, optional grant, suspend); `ahornblatt-k8-ops schedule apply --harness` and `agent deploy --harness --schedule-image` make the CronJobs match them, and without a grant a run calls the agent with the schedule's own SPIFFE ID, for no person and without an identity service; in ahornblatt studio (**Enterprise**) a schedule is a node of the workspace canvas with its own inspector, applied on save and on deploy and suspended while the agent is paused. ahornblatt studio signs a person in with Entra (device code, tokens in memory only) and runs the test call of a deployed agent as her. **Delegation probe (ADR-0144):** `ahornblatt delegation-probe serve` (no model; installed with `ahornblatt-k8-ops delegation-probe install`, from the CLI image) verifies the caller's SVID and `Txn-Token` and shows the result on `/whoami` and a loopback page with tamper counter-checks; `"identity": true` in a harness connects the agent to the identity service on Deploy (user guide chapter 14).
* **Credentials from a secret broker:** variables can come from files or from OpenBao (or Vault) instead of the environment: the agent logs in with its SPIFFE identity (a JWT-SVID from the SPIRE Workload API through `SPIFFE_ENDPOINT_SOCKET`), reads KV v2 secrets, caches them and re-reads them on an interval (`[credentials]` in `ahornblatt.toml` or `AHORNBLATT_CREDENTIALS`, `ahornblatt credentials check`; manifests and a setup script in `examples/spire-openbao/`; user guide chapter 12).
* **Multi-agent flows:** chain agents as steps of a graph (`agent`: a sub-agent from `agent_tools`, with its own history but the budget, usage and approvals of the run) and run an agent or a subgraph once per element of a JSON list (`for_each`: `max_parallel` at a time, results in input order, `on_error: skip`, progress saved per element so a resumed run does only the rest); with `decide` for branches. Generated crates run the same flows. A spec and its local sub-agents form one agent tree for every command: cycles and sub-specs outside the root's directory are refused, a sub-agent that two agents name is loaded once and shared, one `ahornblatt.lock` and one tool policy cover the tree (`spec build` and `tools lock` included), and generated images carry the sub-agents' tools and packages so they run offline.
* **Code in graphs:** a `code` node, an `on_code` condition and a `transform` on an edge run Rust (`fn run`, `fn check`, `fn transform`) as sandboxed WASM like tools – pure functions of the value, typed from the spec types, `code_file` for long code; built by `spec build`, at run start and by `spec generate` (embedded, so generated crates behave like the interpreter), also as sources with `--tool-sources`.
* **Models:** Ollama, OpenAI and compatible services, Anthropic, Gemini, Amazon Bedrock; fallback models, `temperature` and `think` per model, `model.allowed` (a caller picks the model per A2A message); MCP servers with `"tools": "*"` (all tools, listed again every run) and `${VAR}` in their `url`.
* **Multimodal input:** images, PDFs and audio as attachments, from the CLI, the chat and the HTTP
  service.
* **Reliability:** checkpoints before every node and inside `plan`/`parallel`, resume after a
  crash, files or SQL (SQLite, Postgres) as storage, limits per run (steps, tool calls, tokens,
  cost), retries on transient errors, and a response cache (`--llm-cache`) for repeated
  requests.
* **Observability:** events as JSON lines, OpenTelemetry with the GenAI conventions (one trace across agents
  that call each other over A2A and MCP, W3C `traceparent`; generated services with `AHORNBLATT_OTEL=1`), token usage
  and cost, interceptors, human approval before selected tools.
* **Spec tooling:** JSON schema of the DSL, strict validation with JSON-pointer errors, Mermaid
  diagrams, and a builder agent that writes and repairs specs from a plain-language description.
* **ahornblatt studio** (**Enterprise** – not part of the open source distribution): a visual editor for specs ([ADR-0126](docs/adr/0126-ahornblatt-studio.md),
  [chapter 16](docs/user-guide/16-ahornblatt-studio.md)): one binary `ahornblatt-studio serve` serves a
  Rust API (`/api/v1` with an OpenAPI description and a generated TypeScript client) and a Rete.js
  canvas that edits the spec JSON of local workspaces – separate projects with a start page, a switcher and the workspace in the URL – directly – on two levels: an overview of the
  agent with its tools, MCP servers, agent tools, knowledge, memory and skills on named, typed ports (connecting writes a resource into the spec, disconnecting parks it on the canvas, other specs of the workspace become sub-agents), and the flow with typed ports, where a
  strategy shows the flow ahornblatt derives and converts to an editable graph; the palette from the node catalog,
  edge conditions picked from the types, validation shown at the node, the Mermaid diagram, positions
  in a `<spec>.layout.json` beside the spec, and a layout with the Eclipse Layout Kernel (layers, orthogonal edges routed around the nodes, labels that cover nothing) for specs without one and for *Tidy up* (one step of undo). The workspace folder is shown as a file tree: tool code, skills and knowledge open in Monaco, files a spec refers to open from the inspector, and missing ones are created from templates that validate and build. A spec runs in the
  studio itself: a run panel with streamed text, folded tool calls, approvals as buttons, usage,
  Stop and chat follow-ups, the running node highlighted on the canvas, a budget per turn (steps,
  tokens, time) and at most two runs at once; planners show their actions as dashed links to the
  subgraphs they may run, numbered in the order of the plan ahornblatt's GOAP planner expects and lit in
  the order a run chose them; API keys are stored locally (never shown again) and
  the inspector lists the models of a provider and the tools of an MCP server. The frame is that of an
  IDE: an activity bar (explorer, palette, search over files, spec names and node ids), tabs for several
  open specs and files with an Overview / Flow / JSON switch (the JSON view in sync with the canvas),
  inspector tabs, a bottom panel with RUN, EVENTS, PROBLEMS and TOOLS, a status bar (validity, tool
  policy, lockfile, model backend reachable, the run) and a command palette (Ctrl+K) fed by one
  command registry. A guided **deployment setup** (kubeconfig, git repository, registry and builder image, OpenBao token, cluster check, agents and preparing the agents with `agent add`; saved as the workspace configuration) opens for a new workspace and on every open until it is complete ([ADR-0131](docs/adr/0131-deployment-setup-in-the-studio.md)). The harness inspector manages the agent's **secrets** in OpenBao (add, replace, delete, mapped to a variable; values are write-only and never shown) with the token of the setup. The studio is also an MCP editor: a coding agent such as Claude Code connects to
  `/mcp` (Streamable HTTP, a token per start, a ready `claude mcp add` command in the studio) and reads,
  draws, saves and runs specs with tools of its own while you watch – both edit one working copy in the
  backend with invertible operations and live sync, the agent's changes light up on the canvas and
  in EVENTS. An **assistant** side panel ([ADR-0132](docs/adr/0132-studio-assistant.md)) builds specs, tool files and harnesses with an LLM (Anthropic, OpenAI or Ollama) through the same tools – live on the canvas, each edit undoable, saving and harness writes only after your approval – with conversations per workspace; since ADR-0147 the assistant is an agent of its own (workspace `ahornblatt-assistant`, served over A2A; the studio keeps the tools, approvals and the *New template available* update), and the chat says how to start one when none is configured; other A2A clients, e.g. a desktop app, use it through the studio with a token of their own, approvals included; its answers render as safe markdown and reasoning that local models leak into an answer is folded into a Reasoning block (the run transcript does the same). Build, deploy and cluster logs show their ANSI colours. GitHub workspaces follow in part 2b. In Enterprise setups the studio also runs as a pod in your cluster (one instance, behind your own login; the image comes from the studio's private image build and `ahornblatt-k8-ops studio deploy` installs it; [chapter 16](docs/user-guide/16-ahornblatt-studio.md#running-the-studio-in-the-cluster)).
* **Your own assistant in ahornblatt studio** (**Enterprise**, F14.75, [ADR-0147](docs/adr/0147-the-studio-assistant-as-an-agent.md)): change the assistant in its workspace and deploy it onto the running one, with a way back to the release image.
* **Light mode in ahornblatt studio** (**Enterprise**, F14.47, [ADR-0140](docs/adr/0140-light-mode.md); built in stages, stages A to D are in): a second shell for people who are not developers – no canvas, no JSON, no Kubernetes terms. A **Light | Expert** switch (remembered per browser; the workspace default is `deployment.studio.mode` of the workspace configuration, chosen in the setup and when a workspace is created), *My agents* (one card per harness with a plain status: running, changes not published, not published, paused, needs attention), a chat with the assistant per agent, and *Open in Expert mode* deep links. Stage B adds a **History** panel (what happened, in words, kept 180 days) with **Undo** for a change that is not published yet, **Roll back** and numbered versions to go back to; Stage C adds cards in the chat (agent, question with buttons, test run with its cost, approval, progress, error with *Fix it*), the assistant tools to create, test, deploy and roll back an agent (always after your approval), a price table and the cost per run, and a deploy that publishes, builds and starts an agent as one job; Stage D adds pause and resume, a secure field for keys, a template gallery, suggestions and a responsive layout. Schedules (F14.74, [ADR-0148](docs/adr/0148-schedules-in-the-harness-and-the-studio.md) stage 3): the agent card lists, adds (presets), runs now and deletes an agent's schedules and the assistant has `list_schedules`, `set_schedule`, `run_schedule` and `delete_schedule`; every change and run is asked first and names what then runs on its own, with a grant for a person and without one for nobody.
* **Serving:** CLI, chat, HTTP service with streaming and per-user tokens (opt-in chat API
  `/api/chat` and `/api/signature` with `--chat-api`, used e.g. by AgentWeaver), Agent2Agent (A2A)
  server, and MCP server – an agent becomes a tool for Claude Desktop or your IDE.
* **Network access for tools (ADR-0135):** a tool (spec, `tool_files`, self-made via `self_tools.network`) may call the hosts of its `network` grant through `HttpRequest` (tool ABI v2, one host import `ahornblatt::http_request`): allowed hosts, methods, per-host headers with `${VAR}`/`${basic:…}` the tool never sees (and that are masked in results, errors and events), plain http only for `insecure_http`, redirects checked per hop, private addresses refused, limits and a policy upper bound in `[tool_packages]` (`allowed_network_hosts`, …); `fetch` runs on the same guard (a redirect from https to http is now refused); tool packages declare the access they need in their manifest (`network`, tool ABI 2; covered by the package signature, shown by `tools inspect` and the catalog) and the spec grants it in `tool_packages[].network`, narrowed to the declaration; user guide chapters 3 and 15.
* **Tool approvals over A2A (ADR-0149):** the spec section `approval.tools` (names and `*` patterns, MCP tools included) marks tools that need a person's agreement; a run with checkpoints and no approver pauses at them (`approval pending`), `spec run --continue-approval <run-id> --approve|--reject` continues it, and a served agent (`spec serve --runs-dir`, generated services with `AHORNBLATT_RUNS_DIR`) answers `TASK_STATE_INPUT_REQUIRED` with the pending call in a data part and continues on a data-part decision; interpreter and generated code behave the same (equivalence case `approval_calculator.json`); **ahornblatt studio** (Enterprise) decides them in the test call with Approve / Reject buttons, expert and light mode (F14.76), and `agent deploy` gives such an agent a checkpoint directory in its data volume; [user guide chapter 17](docs/user-guide/17-agent-definitions.md).
* **Agent definition form in ahornblatt studio (**Enterprise**, F13.24, ADR-0143 stage 7):** an inspector group *Definition* in the expert mode and a *Definition* section on the light card (role, goal, backstory, working principles, autonomy, result contract; a `definition_file` is shown read only); the light assistant reads and sets it with `get_definition` and `set_definition`, asked first. **Guided interview (F13.25):** `get_definition` also hands out a short guide, so the assistant can work the definition out in conversation (the form's own topics, a draft refined on request) and write it with one `set_definition` call, one approval.
* **Agent definition (ADR-0143):** the optional spec section `definition` (id, version, role, goal, backstory, working principles, autonomy rules, result contract), inline or from a reusable `<id>.agent.json` via `definition_file`, is parsed strictly and validated with pointers (blank texts, unknown result fields or statuses, the reserved type name `AgentResult`, an `acceptance_criteria` field that is no list of text); its prompt is built from four sections (framework rules, the definition, the task with acceptance criteria rendered from the input, and a running status of steps, tool calls, tokens and open todo items), with the definition and the task pinned as system messages that survive compression and resume, the same in the interpreter and generated code (stage 2); with `result`, a strategy ends with a checked `AgentResult` (stage 3): the node `report_result` asks for it, checks required fields, status, the met acceptance criteria and the tool calls cited as evidence against a ledger of the calls that really ran, and reports `result_checked` (a result that stays invalid fails the run); a run that hits its step limit or budget ends with a runtime-built `budget_exceeded` result (summary, progress, open issues) instead of a bare failure (stage 4), and `agent_starting` and the OTel agent span name the definition (id, version, sha256) and the result status (stage 4); a run that ends `blocked` with an escalation report is continued from its last checkpoint with a decision (`continue_with`, `continue_provisioned`; stage 5), and an A2A server with checkpoints (`spec serve --runs-dir`) shows such a task as `TASK_STATE_INPUT_REQUIRED`, continues it with a message that names its `taskId`, and maps `budget_exceeded` to `TASK_STATE_FAILED` with the result as artifact; [user guide chapter 17](docs/user-guide/17-agent-definitions.md), [spec reference](docs/user-guide/reference-spec.md#definition), tested examples in `docs/user-guide/examples/15-definition/` (the developer agent, a blocked run that is continued, a budget stop).
* **Egress list:** `spec egress` prints every destination an agent and its local sub-agents may reach, derived from the specs (model hosts, MCP servers, remote agents, hosts of tool grants, package tool grants, git, System One, knowledge URLs, OpenBao, …) with `phase` and `from_env`; `spec generate --dockerfile` writes it to `app/egress.json` ([ADR-0110](docs/adr/0110-workload-identity-for-tools-and-credentials.md)).
* **Code generation:** `spec generate` writes a crate with typed functions; with the `app`
  feature, `run_app` wires providers, MCP, knowledge, built-in tools, sub-agents and memory just
  like `ahornblatt spec run` (one `provision` call builds the agent once, `run_provisioned` runs it
  per user; ADR-0114); with `--service` the crate also gets a binary `agent` that serves the
  agent over HTTP (`/run`, `/run/stream`, A2A, MCP), configured from the environment; `--dockerfile` adds a `Dockerfile` that builds it offline in the
  builder image.
* **Worker agents (ADR-0142, stage 2):** `ahornblatt worker serve --envelope <file>` serves tasks that bring their own agent spec (A2A `data` part or `POST /run`); each task is checked against the operator's envelope before any model call (violations with JSON pointers), runs once in a fresh session with its own temporary directory, bounded by limits, concurrency, a queue and a wall clock, and leaves one audit line (user guide chapter 18).
* **Worker harness (ADR-0142, stage 3):** a harness file of `"mode": "worker"` with the envelope (or a pool of named envelopes) deploys `ahornblatt worker serve` with `ahornblatt-k8-ops agent deploy --harness`: replicas, the envelope in a ConfigMap, a size-limited work directory, an egress policy derived from the envelope and an optional sandbox class (`runtimeClassName`, RuntimeClass checked); `ahornblatt harness validate` checks the file and a pool's members (user guide chapter 18).
* **Per-task packages for workers (ADR-0142, stage 4):** a task may bring a tool package from a git catalog the envelope allows (`package_catalogs`): the worker verifies the SSH-signed tag, checks the prebuilt module against the digest in the tag message, caches it per pod and gives the tool to that task only, inside the envelope's network and credentials; `ahornblatt-tools release` and a CI template publish such packages (user guide chapter 18).
* **Callers of a worker (ADR-0142, stage 5):** an agent calls a worker through an `agent_tools` entry `{ "url": "harness:<worker>", "worker_spec": "task.json" }`: the spec file of the caller's own tree travels inline in every task, the model sees an ordinary tool, and `spec validate` and `harness generate` check the spec against the worker's envelope (a pool member by `envelope`) with JSON pointers (user guide chapter 18).
* **Workers in ahornblatt studio (ADR-0142, stage 6):** *+ Agent → New spec… → Worker* writes a worker harness (starter envelope, no spec); beside its file the studio shows the envelope's problems at their JSON pointers (the checks of `ahornblatt harness validate`), the members of a pool, a check of a task against the envelope before anything is sent, and a test call to the deployed worker; Deploy uses the CLI image and checks the sandbox class (user guide chapters 16 and 18).
* **Harnesses:** a `<name>.harness.json` names a root spec and how its agent tree is shipped;
  `ahornblatt harness generate` writes its project (crate, `Dockerfile`, `app/`) into
  `build/<name>/` – several harnesses, several projects – and `ahornblatt-k8-ops agent deploy
  --harness` takes its image, port and environment from the same file; ahornblatt studio frames a harness on the
  overview of its root spec, edits it in the inspector and lists all of them, with generating their projects, in its **Harnesses** side bar view, and the **Workspace** tab draws every harness as a frame around its root spec's overview on one canvas ([ADR-0128](docs/adr/0128-harness.md));
  `egress_strict` (with `egress`) leaves external host names out of the egress NetworkPolicy, and `[harness] egress_cluster_cidr`, `egress_dns_namespace` and `egress_dns_selector` describe the cluster for it (defaults of `agent deploy --harness`, flags override; studio: the *Network* group lists the targets the spec tree reaches, [ADR-0128](docs/adr/0128-harness.md) H16; older tools reject a harness file with `egress_strict`); `[harness] ollama_host` is the Ollama address a deployed agent gets as `OLLAMA_HOST` when its spec uses Ollama and the harness sets none itself (studio: Settings > Deployment setup, shown in the harness inspector; [ADR-0128](docs/adr/0128-harness.md) H14); `cluster_name`, `namespace` and `[harness] name_prefix` give an agent its own name in the cluster, and `agent add`/`agent deploy` and the studio's Deploy mark its namespace with the owner (`ahornblatt.io/owner`, the project repository and the harness path), refusing an agent of another owner unless `--adopt` or *Take over* ([ADR-0128](docs/adr/0128-harness.md) H12);
  `ahornblatt-k8-ops agent build --harness` builds the committed and pushed project into its image in
  the cluster with Kaniko, no Docker needed ([ADR-0129](docs/adr/0129-building-harness-images-in-the-cluster.md)).
  The studio pushes each harness's project to a GitHub **project repository** on every save, one folder per
  harness, with the publish state shown per harness and kept across restarts ([ADR-0130](docs/adr/0130-project-repository.md)).
  After a build the studio's **Deploy** button applies the harness's Kubernetes objects with the pushed image and follows the rollout in a KUBERNETES tab (Enterprise, [ADR-0128](docs/adr/0128-harness.md) H11); Deploy stays available with the last good image when the latest build failed or is running. The KUBERNETES tab lists every agent of the cluster with pods, logs, undeploy and a Callers column (who may call it, with the grant source), refreshed by silent polling.

</details>

### Available LLM providers

| | Provider | What you get | Credentials |
|---|---|---|---|
| 🦙 | **Ollama** | local models, including embeddings | `OLLAMA_HOST` |
| 🟢 | **OpenAI** | and any endpoint that speaks the Chat Completions API | `OPENAI_API_KEY`, `OPENAI_BASE_URL` |
| 🟠 | **Anthropic** | Claude, with prompt caching | `ANTHROPIC_API_KEY` |
| 🔷 | **Google Gemini** | native API, thought signatures, embeddings | `GEMINI_API_KEY` |
| ☁️ | **Amazon Bedrock** | Converse API for all chat models and inference profiles | `AWS_ACCESS_KEY_ID`/`AWS_SECRET_ACCESS_KEY`/`AWS_REGION` or `AWS_BEARER_TOKEN_BEDROCK` |
| 🔌 | **OpenAI-compatible by name** | OpenRouter, DeepSeek, Mistral, Groq, DashScope, xAI | `<NAME>_API_KEY` |

A spec can mix providers, e.g. a different model per subgraph. Decisions that name the
`system_one` decider read `RKEV_BASE_URL` and `RKEV_API_KEY`.

## Requirements

Start small – a binary and a local model are enough. Everything else comes in only when you use
the feature that needs it.

| | You want to … | You need |
|---|---|---|
| ▶️ | **run an agent** from a spec | the `ahornblatt` CLI ([install](#command-line)) and an LLM – a local [Ollama](https://ollama.com) is enough |
| 🦀 | **use ahornblatt as a library** or build the CLI yourself | Rust 1.85 or newer (edition 2024) |
| 🛠️ | **write tool code** in specs or build tool packages | Rust with `rustup target add wasm32-unknown-unknown` – or the `ahornblatt-tools` image, which has both |
| 🏗️ | **generate crates and images** | Rust 1.85+; Docker (or another builder) for `--dockerfile`, which builds `FROM` the ahornblatt builder image |
| ♻️ | **keep runs, conversations and checkpoints** beyond one process | files work out of the box; SQLite or PostgreSQL for a database |
| 📚 | **share knowledge and memory** between replicas | PostgreSQL with the pgvector extension |
| 🔭 | **trace agents** | an OpenTelemetry collector (OTLP), e.g. Grafana Tempo or the LGTM stack |
| 🔐 | **zero trust on Kubernetes**: SPIFFE identities, mTLS between agents, no secrets in env vars | Kubernetes 1.25+ with a NetworkPolicy-enforcing network plugin; **SPIRE** (server, agents, spire-controller-manager, SPIFFE CSI driver); **OpenBao** (or Vault); `ahornblatt-k8-ops`, which installs the OIDC discovery provider and configures OpenBao ([chapter 13](docs/user-guide/13-setting-up-a-cluster.md)) |
| 👤 | **act on behalf of people** | everything of the zero-trust row, plus **Entra ID** (or Entra Local for tests) with three app registrations; the cluster must reach the issuer's keys; OpenBao Transit is set up by `identity install` ([chapter 14](docs/user-guide/14-acting-on-behalf-of-people.md)) |

`ahornblatt-k8-ops doctor` checks the Kubernetes prerequisites and names the next step for each one
that is missing.

## Quickstart

Describe the agent as a spec and run it from the command line:

```json
{
  "spec_version": 1,
  "name": "assistant",
  "model": { "provider": "ollama", "id": "qwen3.5:9b" },
  "system_prompt": "You are a helpful assistant. Answer briefly.",
  "strategy": { "kind": "single_run" }
}
```

```sh
OLLAMA_HOST=localhost:11434 ahornblatt spec run assistant.json "What is the capital of France?"
```

Or use the same spec from Rust:

```rust
use std::sync::Arc;

use ahornblatt::prelude::*; // AgentSpec (+ AgentSpecExt), Interpreter, executor_from_env, …

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let spec = AgentSpec::from_json(
        r#"{
            "spec_version": 1,
            "name": "assistant",
            "model": { "provider": "ollama", "id": "qwen3.5:9b" },
            "system_prompt": "You are a helpful assistant. Answer briefly.",
            "strategy": { "kind": "single_run" }
        }"#,
    )?;
    let executor = executor_from_env(&spec.model.provider)?; // reads OLLAMA_HOST
    let agent = Interpreter::new(Arc::new(executor)).load(&spec)?;

    let answer = agent.run("What is the capital of France?").await?;
    println!("{answer}");
    Ok(())
}
```

Or turn the same spec into Rust code – an HTTP service – and a container image:

```sh
# a Rust crate with an `agent` binary (checked with cargo check)
ahornblatt spec generate assistant.json --out assistant --service --check
cargo build --release --features service --manifest-path assistant/Cargo.toml

# run it and ask it over HTTP
OLLAMA_HOST=http://localhost:11434 AHORNBLATT_ALLOW_ANONYMOUS=true assistant/target/release/agent &
curl -s localhost:8080/run -H 'content-type: application/json' \
  -d '{"input": "What is the capital of France?"}'          # → {"output": "Paris …"}

# a crate with a Dockerfile; the image builds offline FROM the ahornblatt builder image
ahornblatt spec generate assistant.json --dockerfile --out assistant-image
docker build --network none -t assistant assistant-image
docker run --rm -p 8080:8080 -e OLLAMA_HOST=http://host.docker.internal:11434 \
  -e AHORNBLATT_ALLOW_ANONYMOUS=true assistant
```

The Dockerfile builds `FROM ghcr.io/agentsw0rk/ahornblatt-builder:<version of the CLI>`; use
`--builder-image` for an image of your own. The `Dockerfile` fails the build when the builder is of another version than the CLI
that generated it (`--allow-builder-mismatch` to skip); `ahornblatt version --json` prints the CLI version and its builder image. Details – the service's variables, `app/`, tool code as
sources – are in [chapter 11 of the user guide](docs/user-guide/11-code-generation.md).

More to try:

```sh
ahornblatt spec validate examples/specs/calculator.json          # errors come with JSON pointers
ahornblatt spec chat examples/specs/echo.json                     # one conversation, line by line
ahornblatt spec run seer.json "What is in the picture?" --attach wolf.png
ahornblatt spec create "A calculator that adds numbers" --model ollama:qwen3.5:9b --out calc.json
ahornblatt spec serve examples/specs/echo.json --addr 127.0.0.1:8080   # HTTP, A2A and MCP
ahornblatt spec generate examples/specs/calculator.json --out calculator --check
```

## Using in your projects

Three programs, one for each job:

| Program | For | Install |
|---|---|---|
| 🍁 `ahornblatt` (short alias `ab`) | running, serving, generating agents – the full runtime | `cargo install --git https://github.com/agentsw0rk/ahornblatt ahornblatt-cli` |
| 🛠️ `ahornblatt-tools` | tool authors and CI: build, check, pack, sign and push WASM tools (about 8 MB) | `cargo install --git https://github.com/agentsw0rk/ahornblatt ahornblatt-tools-app` |
| ☸️ `ahornblatt-k8-ops` | operators: SPIRE, OpenBao, agents and the identity service on Kubernetes | `cargo install --git https://github.com/agentsw0rk/ahornblatt ahornblatt-k8-ops-app` |

On macOS, `scripts/build-macos.sh` builds them from a checkout (`--tools`, `--k8-ops`).

### Command line

```sh
cargo install --git https://github.com/agentsw0rk/ahornblatt ahornblatt-cli
```

On macOS, `scripts/build-macos.sh` builds the CLI from a checkout: it checks the Xcode command line
tools, installs the Rust toolchain and the WASM target with rustup, and writes `dist/ahornblatt`
(`--universal` for Apple Silicon and Intel in one binary, `--install` to copy it to `~/.local/bin`).

This installs the `ahornblatt` binary. From a checkout, `cargo run -p ahornblatt-cli -- <command>`
works as well.

#### `ahornblatt-tools`: building and publishing tools without the agent runtime

Tool authors and CI pipelines that only build, check, pack and push WASM tools can use the lean
program `ahornblatt-tools` (about 8 MB, builds in under a minute; no model providers, sandbox, MCP or
server). It has the commands of `ahornblatt tools …` – `build`, `pack`, `push`, `pull`, `inspect`,
`lock`, `keygen` – plus `new` (a tool repository with CI), `catalog` (the tool catalog of a registry, [chapter 15](docs/user-guide/15-the-tool-catalog.md)) and `validate <package folder>`, which checks `ahornblatt-tools.json` and the tool code
without building:

```sh
cargo install --git https://github.com/agentsw0rk/ahornblatt ahornblatt-tools-app
ahornblatt-tools validate docs/user-guide/examples/03-package
ahornblatt-tools push docs/user-guide/examples/03-package registry.example.com/team/text-and-math:1.0
```

On macOS `scripts/build-macos.sh --tools` builds it next to the CLI (`dist/ahornblatt-tools`); the image
`ghcr.io/agentsw0rk/ahornblatt-tools` (`docker/tools.Dockerfile`) carries the Rust toolchain with the WASM
target. See [chapter 3](docs/user-guide/03-tools.md) and the [CLI reference](docs/user-guide/reference-cli.md#ahornblatt-tools).

#### `ahornblatt-k8-ops`: SPIRE and OpenBao for agents on Kubernetes

The program `ahornblatt-k8-ops` ([ADR-0120](docs/adr/0120-ahornblatt-k8-ops.md)) sets up what
[credentials from OpenBao with SPIFFE](docs/user-guide/12-credentials-from-openbao.md) needs, with your
kubeconfig (`--context` picks one) and an OpenBao token. Every command can be run again and changes
only what differs.

| Commands | What they do |
|---|---|
| 🩺 `doctor` | checks prerequisites and setup, with the next step for every failed check; `doctor --live` also measures whether the cluster enforces NetworkPolicies (a probe pod, removed again) |
| 🔑 `oidc install`, `openbao setup`, `openbao token` | the SPIRE OIDC discovery provider, OpenBao's JWT auth and KV mount, and a least-privilege token instead of the root token |
| 🍁 `agent add · list · remove · check` | one namespace, SPIFFE ID, OpenBao role and policy per agent; `check` resolves every mapped variable |
| 🚀 `agent deploy · status · logs · undeploy` | runs the agent: Deployment, Service, optional Ingress, spec from a ConfigMap; `--otel`, `--events` (also as `observability` of the harness file, set in ahornblatt studio's inspector), `--egress` for a derived NetworkPolicy ([ADR-0121](docs/adr/0121-ahornblatt-k8-ops-agent-deploy.md)) |
| 🤝 `agent allow · deny · callers` | which agents may call an agent over mTLS ([ADR-0109](docs/adr/0109-workload-identity-with-spiffe.md)) |
| 🎫 `agent token rotate`, `agent user add · list · remove` | the agent's server token and its user tokens in the cluster: the ConfigMap `ahornblatt-users` holds hashes only, the new token is shown once, the service watches the file; ahornblatt studio shows and rotates the token, manages the users and runs a *Test call* of the agent through a port-forward of the Kubernetes API ([ADR-0136](docs/adr/0136-tokens-and-a-test-call-in-the-studio.md)) |
| 👤 `identity install · status · allow · deny · grants · uninstall`, `schedule add · apply · list · remove · run-now` | the identity service for acting on behalf of people, grants and the schedules that use them ([ADR-0111](docs/adr/0111-delegation-with-transaction-tokens.md)) |
| 🔒 `secret set · get · list · delete` | an agent's secrets in OpenBao; values only from stdin or a hidden prompt |
| 🌐 `trust-domain set · restore` | changes the trust domain of a running SPIRE and everything that holds it, with a plan and a backup |

```sh
cargo install --git https://github.com/agentsw0rk/ahornblatt ahornblatt-k8-ops-app
ahornblatt-k8-ops doctor
```

On macOS `scripts/build-macos.sh --k8-ops` builds it (`dist/ahornblatt-k8-ops`). See
[chapter 13](docs/user-guide/13-setting-up-a-cluster.md) and the [CLI reference](docs/user-guide/reference-cli.md#ahornblatt-k8-ops).

#### `ahornblatt-studio`: the visual editor

> **Enterprise** – ahornblatt studio is not part of the open source distribution; its code (`crates/apps/ahornblatt-studio`, `studio/`, `scripts/studio.sh`) is not in the public repository. The documentation stays public.

ahornblatt studio ([ADR-0126](docs/adr/0126-ahornblatt-studio.md)) draws and edits specs in the browser.
Build the frontend once, then serve it with the API; the workspaces live in `~/ahornblatt-studio/workspaces` (`--root` for another folder, `--workspace <dir>` for one folder only):

```sh
(cd studio/web && npm ci && npm run build)
cargo run -p ahornblatt-studio -- serve --web studio/web/out
# open http://127.0.0.1:8090
```

Or let `scripts/studio.sh` prepare, build and start everything (backend and the editor with hot reload; `--static` for the single-binary mode). See [chapter 16](docs/user-guide/16-ahornblatt-studio.md) and `studio/README.md` (Enterprise, not in the public repository; API, workspaces, layout file).

### Cargo

ahornblatt is not on crates.io yet; add the facade crate from Git:

```toml
[dependencies]
ahornblatt = { git = "https://github.com/agentsw0rk/ahornblatt" }
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

All features are on by default: `macros`, `ollama`, `openai`, `anthropic`, `gemini`, `bedrock`, `sandbox`,
`mcp`, `builtin` (light built-in tools), `git` (git tools, libgit2), `knowledge-urls` (the HTTP client of knowledge URLs), `command` (the `run_command` tool),
`sql`, `pgvector` (PostgreSQL with pgvector for knowledge and memory), `otel`, `a2a`. For a leaner build, turn off the defaults and pick what
you need:

```toml
ahornblatt = { git = "https://github.com/agentsw0rk/ahornblatt", default-features = false, features = ["ollama"] }
```

### Container images

| Image | Dockerfile | What for |
|---|---|---|
| 🍁 `ghcr.io/agentsw0rk/ahornblatt` | `docker/cli.Dockerfile` | the CLI – also runs `spec serve` and `identity serve` |
| 🛠️ `ghcr.io/agentsw0rk/ahornblatt-tools` | `docker/tools.Dockerfile` | `ahornblatt-tools` with the Rust toolchain and the WASM target, for CI |
| 🧱 `ghcr.io/agentsw0rk/ahornblatt-builder` | `docker/builder.Dockerfile` | the offline builder that generated `--dockerfile` crates build `FROM` |
| 📦 your agent | `docker/agent.Dockerfile` | a spec as a small service image (`--build-arg SPEC=… --target runtime`; distroless, port 8080, non-root) |

CI builds them all; tags `v*` publish the first three for amd64 and arm64 (one multi-arch tag;
public packages – pulling needs no login). See
[chapter 9](docs/user-guide/09-operations.md#container-images).

### Generated crates

`ahornblatt spec generate <spec> --out <dir>` writes a standalone crate with typed `graph()`,
`run(executor, input)` and structs for the spec's types. Enable its `app` feature to run it with
everything wired from the environment:

```toml
[dependencies]
calculator = { path = "calculator", features = ["app"] }
```

```rust
let answer = calculator::run_app(Path::new("."), "What is 2 + 3?".into()).await?;
```

Generated code runs like the interpreter (ADR-0119): `run_provisioned` takes `RunOptions` with a
budget, a conversation, attachments, an approver for tools that need approval (also the shell mode
of `run_command`), a frame sink and checkpoints (`resume_provisioned` continues a run); costs and
`limits.max_cost` come with the price table of `AHORNBLATT_PRICES`; a generated service keeps
conversations, takes attachments, asks through `/approvals` and streams text deltas on `/run/stream`.

With `--tool-sources`, `spec generate` writes the tool code as sources (`tools/<name>/`,
`tools/tools.json`) and needs no Rust toolchain; `ahornblatt tools build <dir>` compiles the modules
(also in the Docker build of `--dockerfile`; errors per tool, `--format json`), see
[chapter 11](docs/user-guide/11-code-generation.md#tool-code-as-sources---tool-sources-and-ahornblatt-tools-build).

Without `app`, the crate depends only on ahornblatt's domain crates and you pass in the executor,
external tools and memory yourself.

## Development

```sh
cargo fmt --all
cargo xtask check --affected   # before every commit: clippy and fast tests of what changed
cargo xtask check --full       # before every push: everything, incl. the slow tier and the feature matrix
```

`cargo xtask check --affected` runs fmt, clippy and the fast tests only for the packages you
changed and those that depend on them; `cargo xtask check --full` runs everything
([developer guide, chapter 2](docs/developer-guide/02-development-setup.md)).

Provider adapters are tested offline against recorded responses. A conformance suite checks them
against real models when the matching variable is set:

```sh
AHORNBLATT_OLLAMA_URL=http://localhost:11434 AHORNBLATT_OLLAMA_MODEL=qwen3.5:9b cargo test -p ahornblatt-ollama --test live
AHORNBLATT_OPENAI_API_KEY=… cargo test -p ahornblatt-openai --test live
AHORNBLATT_ANTHROPIC_API_KEY=… cargo test -p ahornblatt-anthropic --test live
AHORNBLATT_GEMINI_API_KEY=… cargo test -p ahornblatt-gemini --test live
AWS_BEARER_TOKEN_BEDROCK=… cargo test -p ahornblatt-bedrock --test live
```

The workspace is split into layers – `crates/domain` (no I/O), `crates/adapters`,
`crates/support` and `crates/apps` – see [docs/architecture.md](docs/architecture.md).

## Roadmap

Next up is ahornblatt studio ([ADR-0126](docs/adr/0126-ahornblatt-studio.md)), the AgentWeaver
frontend on a Rust backend that edits ahornblatt specs directly; it supersedes the export backend of
[ADR-0092](docs/adr/0092-agentweaver-export-backend.md). Part 1 (the canvas on a local workspace) and
part 2a (runs in the studio, API keys, discovery), the editor as an MCP server with live sync and
undo/redo of the user's own changes (each MCP change can be taken back from EVENTS) and the layout with ELK are done; part 2b
brings GitHub workspaces – see the feature catalog [E14](docs/features/E14-agentweaver.md). Decision nodes with a System One
service (RKEV) are already done.

## Versioning

ahornblatt is a 1.0 pre-release (crate version 0.3.5): APIs may change between commits until the first
release. The spec format carries its own version (`"spec_version": 1`); specs of other versions
are rejected instead of being misread.

The release notes are in [CHANGELOG.md](CHANGELOG.md).

## Contributing

Contributions are welcome – please open an issue first for larger changes. The project works
test-first (one test per cycle; test, code and docs in one commit), and every commit passes
formatting, clippy and the full test suite. Design decisions are recorded as
[ADRs](docs/adr/README.md); read the related ones before changing a design. Everything in the
repository is written in English (German versions of both guides are linked above).

How we work, the DCO sign-off and pull requests: [CONTRIBUTING.md](CONTRIBUTING.md). Maintainers and
decisions: [MAINTAINERS.md](MAINTAINERS.md), [GOVERNANCE.md](GOVERNANCE.md). The project follows the
[CNCF Code of Conduct](CODE_OF_CONDUCT.md); report security issues privately as described in
[SECURITY.md](SECURITY.md).

### Contributors

Thanks to all contributors who are helping to make ahornblatt better.

<a href="https://github.com/agentsw0rk/ahornblatt/graphs/contributors">
  <img alt="Contributors to agentsw0rk/ahornblatt" src="https://contrib.rocks/image?repo=agentsw0rk/ahornblatt" />
</a>

### Star history

<a href="https://www.star-history.com/#agentsw0rk/ahornblatt&Date">
 <picture>
   <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=agentsw0rk/ahornblatt&type=Date&theme=dark" />
   <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/svg?repos=agentsw0rk/ahornblatt&type=Date" />
   <img alt="Star history of agentsw0rk/ahornblatt over time" src="https://api.star-history.com/svg?repos=agentsw0rk/ahornblatt&type=Date" />
 </picture>
</a>

## License

ahornblatt is licensed under the [Apache License, Version 2.0](LICENSE); see also [NOTICE](NOTICE).

## Support

* Questions, bugs and feature requests: [GitHub issues](https://github.com/agentsw0rk/ahornblatt/issues)
* Guides: [user](docs/user-guide/README.md), [developer](docs/developer-guide/README.md); German: [Nutzer](docs/handbuch/README.md), [Entwickler](docs/entwickler/README.md)
