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
  run time), ready-built tool packages pulled from OCI registries, or built from a git repository at a pinned commit (`GIT_TOKEN` for private ones), and pinned in `ahornblatt.lock` (`tool_packages`, `ahornblatt tools pull|inspect|lock`, for OCI references and `git+<url>@<rev>|tag:…|branch:…`; publish your own with `tools pack|push`, logins from `AHORNBLATT_REGISTRY_AUTH` or the Docker configuration; a tool policy in `ahornblatt.toml` restricts registries and git hosts and requires cosign-compatible signatures of OCI packages (`tools keygen`, `tools push --sign-key`) or SSH-signed git commits and tags; a **tool catalog** per registry – browsable in ahornblatt studio (view *Tool packages*: signatures, policy verdict, where used, add and update with the lockfile diff) and by `ahornblatt-tools catalog list|search|show|add|remove|sync`, kept current by `push`, judged per entry by the reader's tool policy, the index optionally signed – with package metadata as OCI annotations (description, licence, build date, source and revision) and sandbox limits per tool; `ahornblatt-tools new` scaffolds a tool repository with tests and a CI workflow), skills (instruction folders the agent loads on demand with `load_skill`, from local directories or git repositories pinned in `ahornblatt.lock`, copied into generated images; `skills`), tools the agent builds for itself, Rust tools with `#[ahornblatt::tool]` and
  `#[ahornblatt::toolset]`, built-in file and user tools, `think`, `fetch` (allow-listed hosts), a key-value store and a todo list, an opt-in `run_command` tool (allowlist of programs, cleared environment, timeout; shell mode only explicitly and with an approval per call), git tools (Jira and Confluence as the tool package `atlassian`), MCP
  servers (stdio, Streamable HTTP and the older HTTP+SSE transport, including resources), and other agents as tools – local or remote via
  A2A (`"url": "harness:<name>"` calls another harness of the workspace; address and SPIFFE identity are resolved when the project is generated; deploying or preparing a harness grants the calls of its `harness:` targets automatically and withdraws removed ones; entries are type-checked against the target's root spec, text-only); ahornblatt studio draws these calls as dashed edges between the harness frames of the Workspace tab, creates them by dragging one agent to another, draws failing ones red and runs them locally as sub-agents.
* **Knowledge and memory:** RAG over your own documents and web pages (`urls`, fetched at start with conditional requests; text, Markdown, HTML), a minimum similarity, and the best sections injected as context (`inject`) instead of or besides the search tool; conversations across runs (per user),
  long-term memory with automatic recall and remember, and history compression – down to facts;
  knowledge and memory can live in PostgreSQL with pgvector (shared by replicas, facts that expire).
* **Decisions:** route the flow by a typed question about a value – choose one of several options, answer yes/no with a threshold, or rate on a scale – answered by the model or by a System One decision service such as RKEV (`decide` and `on_decision`).
* **Workload identity for tools (ADR-0110):** `builtin_tools.fetch.auth` and `builtin_tools.git.auth` call internal hosts with mTLS (the server's SPIFFE ID is checked) or a JWT-SVID instead of a token, `mcp_servers.<name>.workload_api` and `builtin_tools.command.workload_api` hand the Workload API socket to a stdio server or to allowlisted programs; `ahornblatt-git` has a test git server (push, mTLS, SPIFFE ID mapping; `examples/test-git-server/`, user guide chapters 3 and 8).
* **Acting on behalf of people (ADR-0111, stages 1 and 3):** a person signed in with Entra ID calls an agent with her access token; the agent exchanges it at the identity service (`ahornblatt identity serve`, one per trust domain, Txn-Tokens signed by OpenBao Transit) for a Txn-Token, which A2A, MCP over HTTP and `fetch` pass on only over SPIFFE connections; every agent verifies it for mapped SPIFFE callers and runs with the person as its user (`on_behalf_of` in events and spans, approvals by the person only; `AHORNBLATT_IDENTITY_URL`; user guide chapter 14). In a cluster `ahornblatt-k8-ops identity install` runs the identity service with its SPIFFE identity and Transit key, `agent deploy --identity` connects agents and `identity allow` names the entry agents; people sign in on the command line with `ahornblatt login` (device code flow, tokens cached with mode 0600, `--print-token` for `curl`); `examples/delegation/` registers the applications in Entra Local and walks through the flow. **Grants (stage 3):** a person allows unattended runs once with `ahornblatt identity grant create` (a sign-in of its own with `offline_access`; the refresh token is kept in OpenBao KV by the identity service, redeemed and rotated on every run); a schedule (`ahornblatt-k8-ops schedule add`, a CronJob with its own SPIFFE ID running `ahornblatt call`) calls the entry agent with `Ahornblatt-Grant`, and the run acts for the person (`on_behalf_of.grant`), checked against the `grants` section of the identity policy (`identity allow --grants|--trigger`); admins list and revoke with `identity grants`.
* **Credentials from a secret broker:** variables can come from files or from OpenBao (or Vault) instead of the environment: the agent logs in with its SPIFFE identity (a JWT-SVID from the SPIRE Workload API through `SPIFFE_ENDPOINT_SOCKET`), reads KV v2 secrets, caches them and re-reads them on an interval (`[credentials]` in `ahornblatt.toml` or `AHORNBLATT_CREDENTIALS`, `ahornblatt credentials check`; manifests and a setup script in `examples/spire-openbao/`; user guide chapter 12).
* **Multi-agent flows:** chain agents as steps of a graph (`agent`: a sub-agent from `agent_tools`, with its own history but the budget, usage and approvals of the run) and run an agent or a subgraph once per element of a JSON list (`for_each`: `max_parallel` at a time, results in input order, `on_error: skip`, progress saved per element so a resumed run does only the rest); with `decide` for branches. Generated crates run the same flows. A spec and its local sub-agents form one agent tree for every command: cycles and sub-specs outside the root's directory are refused, a sub-agent that two agents name is loaded once and shared, one `ahornblatt.lock` and one tool policy cover the tree (`spec build` and `tools lock` included), and generated images carry the sub-agents' tools and packages so they run offline.
* **Code in graphs:** a `code` node, an `on_code` condition and a `transform` on an edge run Rust (`fn run`, `fn check`, `fn transform`) as sandboxed WASM like tools – pure functions of the value, typed from the spec types, `code_file` for long code; built by `spec build`, at run start and by `spec generate` (embedded, so generated crates behave like the interpreter), also as sources with `--tool-sources`.
* **Models:** Ollama, OpenAI and compatible services, Anthropic, Gemini, Amazon Bedrock; fallback models, `temperature` and `think` per model.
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
  in EVENTS. An **assistant** side panel ([ADR-0132](docs/adr/0132-studio-assistant.md)) builds specs, tool files and harnesses with an LLM (Anthropic, OpenAI or Ollama) through the same tools – live on the canvas, each edit undoable, saving and harness writes only after your approval – with conversations per workspace; its answers render as safe markdown and reasoning that local models leak into an answer is folded into a Reasoning block (the run transcript does the same). Build, deploy and cluster logs show their ANSI colours. GitHub workspaces follow in part 2b. In Enterprise setups the studio also runs as a pod in your cluster (one instance, behind your own login; the image comes from the studio's private image build and `ahornblatt-k8-ops studio deploy` installs it; [chapter 16](docs/user-guide/16-ahornblatt-studio.md#running-the-studio-in-the-cluster)).
* **Light mode in ahornblatt studio** (**Enterprise**, F14.47, [ADR-0140](docs/adr/0140-light-mode.md); built in stages, stages A to D are in): a second shell for people who are not developers – no canvas, no JSON, no Kubernetes terms. A **Light | Expert** switch (remembered per browser; the workspace default is `deployment.studio.mode` of the workspace configuration, chosen in the setup and when a workspace is created), *My agents* (one card per harness with a plain status: running, changes not published, not published, paused, needs attention), a chat with the assistant per agent, and *Open in Expert mode* deep links. Stage B adds a **History** panel (what happened, in words, kept 180 days) with **Undo** for a change that is not published yet, **Roll back** and numbered versions to go back to; Stage C adds cards in the chat (agent, question with buttons, test run with its cost, approval, progress, error with *Fix it*), the assistant tools to create, test, deploy and roll back an agent (always after your approval), a price table and the cost per run, and a deploy that publishes, builds and starts an agent as one job; Stage D adds pause and resume, a secure field for keys, a template gallery, suggestions and a responsive layout.
* **Serving:** CLI, chat, HTTP service with streaming and per-user tokens (opt-in chat API
  `/api/chat` and `/api/signature` with `--chat-api`, used e.g. by AgentWeaver), Agent2Agent (A2A)
  server, and MCP server – an agent becomes a tool for Claude Desktop or your IDE.
* **Network access for tools (ADR-0135):** a tool (spec, `tool_files`, self-made via `self_tools.network`) may call the hosts of its `network` grant through `HttpRequest` (tool ABI v2, one host import `ahornblatt::http_request`): allowed hosts, methods, per-host headers with `${VAR}`/`${basic:…}` the tool never sees (and that are masked in results, errors and events), plain http only for `insecure_http`, redirects checked per hop, private addresses refused, limits and a policy upper bound in `[tool_packages]` (`allowed_network_hosts`, …); `fetch` runs on the same guard (a redirect from https to http is now refused); tool packages declare the access they need in their manifest (`network`, tool ABI 2; covered by the package signature, shown by `tools inspect` and the catalog) and the spec grants it in `tool_packages[].network`, narrowed to the declaration; user guide chapters 3 and 15.
* **Egress list:** `spec egress` prints every destination an agent and its local sub-agents may reach, derived from the specs (model hosts, MCP servers, remote agents, `fetch` hosts, package tool grants, git, System One, knowledge URLs, OpenBao, …) with `phase` and `from_env`; `spec generate --dockerfile` writes it to `app/egress.json` ([ADR-0110](docs/adr/0110-workload-identity-for-tools-and-credentials.md)).
* **Code generation:** `spec generate` writes a crate with typed functions; with the `app`
  feature, `run_app` wires providers, MCP, knowledge, built-in tools, sub-agents and memory just
  like `ahornblatt spec run` (one `provision` call builds the agent once, `run_provisioned` runs it
  per user; ADR-0114); with `--service` the crate also gets a binary `agent` that serves the
  agent over HTTP (`/run`, `/run/stream`, A2A, MCP), configured from the environment; `--dockerfile` adds a `Dockerfile` that builds it offline in the
  builder image.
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
| 👤 `identity install · status · allow · deny · grants · uninstall`, `schedule add · list · remove · run-now` | the identity service for acting on behalf of people, grants and the schedules that use them ([ADR-0111](docs/adr/0111-delegation-with-transaction-tokens.md)) |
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
`mcp`, `builtin` (light built-in tools), `git` (git tools, libgit2), `fetch` (the `fetch` tool), `command` (the `run_command` tool),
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

ahornblatt is a 1.0 pre-release (crate version 0.3.4): APIs may change between commits until the first
release. The spec format carries its own version (`"spec_version": 1`); specs of other versions
are rejected instead of being misread.

### Release 0.3.4

What is new (commit subjects since Release 0.3.3; group and reword them):

- Drop the AgentWeaver import from ADR-0141: the studio replaced AgentWeaver
- Record the implementation notes of ADR-0141 stage 2 and mark F14.49 done
- Test that the package atlassian builds offline from a local git repository (ADR-0141 stage 2)
- Remove the host test file that moved to git_tools.rs (ADR-0141 stage 2)
- Document Jira and Confluence as the package atlassian in the guides, README and crate notes (ADR-0141 stage 2)
- Remove the built-in jira and confluence groups, the atlassian crate and feature; refuse them naming the package (ADR-0141 stage 2)
- Record the studio-wide trusted keys as a stage 3 decision of ADR-0141 (F14.50)
- Fail check --affected and --full early on untracked source files that a clean clone would not have
- Add the stage 1 source and test files of ADR-0141 that the earlier commits referenced but did not stage
- Move hosts_from_grant to stage 4 of ADR-0141 and record the stage 1 follow-ups
- Test end to end that a package tool reaches an auth.spiffe host with the agent SVID and loses its own Authorization header (ADR-0141 stage 1)
- Test that the interpreter and a generated crate hand a package tool the same args and config (ADR-0141 stage 1)
- Do not offer a workload identity field for self_tools.network in the studio (the validator refuses it)
- Record the stage 1 implementation notes of ADR-0141 and mark F14.48 done
- Edit the workload identity (auth.spiffe) per allowed host in the studio network grant form (ADR-0141 stage 1)
- Provision workload identities of network grants through the host so tools reach hosts with auth.spiffe (ADR-0141 stage 1)
- Add auth.spiffe per host to network grants: model, validation and narrowing to the package declaration (ADR-0141 stage 1)
- Hand the package config to tools next to their arguments in the interpreter and generated crates (ADR-0141 stage 1)
- Check tool_packages[].config against the schema of the package manifest when resolving (ADR-0141 stage 1)
- Add tool_packages[].config to the spec, checked for object shape and granted URL hosts (ADR-0141 stage 1)
- Add src/shared.rs shared code to tool packages with the same source checks (ADR-0141 stage 1)
- Test that a missing header variable of a package grant fails before the run (ADR-0141 stage 1)
- Add url_encode helper to the tool guest glue (ADR-0141 stage 1)
- Add the missing ADR-0136 line to the ADR index
- ADR-0141: workload identity (auth.spiffe) per host in network grants, resolving the fetch.auth open point (stage 1)
- Add ADR-0141: built-in tools as tool packages in a separate repository, with the stages as planned features F14.48-F14.52
- Remove unused studio frontend components and the stores and clients only they used
- Document the app-wide design tokens and the shared look of the expert mode (studio/web AGENTS.md, user guide 16)
- Restyle the expert command palette and start page, and the log event colour, in the light shell look
- Restyle the expert assistant panel like the light chat: user bubble, neon approval card and composer with gradient focus
- Restyle the inspector, spec form groups, bottom panel, problems and cluster views: token colours instead of the old sky, amber and red utilities
- Restyle the canvas: neon border on the selected node, grid background, rounded harness frames and mono caps labels
- Restyle the expert header, menu bar, activity bar, tab strip and status bar in the light shell look
- Make the redesign tokens app-wide and restyle the ui primitives (button, input, select, dialog, badge, tabs) in the new look
- Test that an agent card shows no purpose line when the purpose is empty
- Show the user bubble of the light chat compact and right-aligned with a cyan tint
- Give agents a real purpose: harness description written by create_agent, preferred by /light/agents
- Light shell redesign: user guide, studio/web AGENTS.md (token scope, palette) and ADR-0140 implementation note
- Light shell redesign R7: responsive layout with dimmed history drawer, History button label and the styled agent select
- Light shell redesign R6: command palette (Ctrl/Cmd+K and header search) with a pure filter, tests and an e2e scenario
- Light shell redesign R5: history timeline by day with kind icons, one-line actions, red/green diff and the roll back dialog
- Light shell redesign R4b: agent summary, test, paused and thinking cards
- Light shell redesign R4a: choice, approval, secure key, progress and error cards
- Light shell redesign R3: chat bubbles with orb, chat head badge, composer with gradient focus, banners, first-run hero
- Light shell redesign R2: agent cards with status badge, neon selection, quick actions, empty state and suggestion rows
- Light shell redesign R1: scoped design tokens, Space Grotesk, new header and frame with grid background
- Light chat: a settings answer without a model (read while the provider was down) never replaces a known model, so Send stays enabled (light e2e provider-fails)
- Light mode stage D: ADR-0140 implementation notes (including the request_secret deviation), F14.47 status, user guide, README and AGENTS.md
- Light shell: responsive layout with an agent select at 800 px and less and a history drawer that leaves the header button free
- Light shell: suggestions panel below the agent cards (key to set up opens the secure field, the rest goes to the assistant)
- Light suggestions: pure suggestions.rs and GET /workspaces/{id}/light/suggestions (missing keys, changes to put live, agents never started)
- Light shell: template gallery as the first screen of a new-agent chat and of a workspace without agents
- Light templates: the gallery data with questions and needs, sent as template with the first message and kept on the conversation so the light prompt guides the build
- Light chat: secure field card for request_secret (value straight into the run variable, never echoed) and a guard that does not send a message that looks like a key
- Assistant tool request_secret stores a key as a workspace run variable through the secure field (turn waits, value never in the chat) and a deploy copies the keys it uses to the cluster
- Pause and resume in light mode: assistant tools with approval and Pause/Resume buttons on the agent card, asked first
- Pause and resume of an agent: :pause and :resume scale its Deployment to zero or back, mark it, log the event and the light agent list reports paused
- Light chat: retries the default model while none is known and says the model is not reachable instead of pointing to the admin
- Assistant and run streams: skip the browser's own error event, which reached the error listener without data and threw (light e2e provider-fails)
- Light chat: send creates the conversation of a new chat itself, so a shell switch meanwhile no longer drops the first message (light e2e switch-modes)
- Light e2e provider-fails: break the provider once the message can be sent and wait for the failed turn in the chat, not any role=alert
- Credentials tests: unpooled mock servers and the refreshed secret mounted after the first read, so a refresh under load cannot race the assertion
- Export script: --to-dir also prunes Cargo.lock of the excluded crates, so the builder image builds the exported tree with --locked
- Studio update script: --with-builder builds the matching builder image in the own cluster without GitHub
- Builder image script: cluster --context-dir streams a local tree into Kaniko without GitHub
- Export script: --to-dir writes the public tree of HEAD into a directory without check, clone or push
- Release script: BUILDER_BUILD=cluster builds the builder image in the cluster from the public tag instead of copying it from ghcr.io
- Builder image build: the cluster Kaniko Job retries base image downloads, extraction and the push three times

Changed behaviour when you upgrade:

- (none)

### Release 0.3.3

What is new (commit subjects since Release 0.3.2; group and reword them):

- Generator: the agent Dockerfile resets the directory mtimes of the vendored sources so Kaniko builds reuse the pre-built dependencies
- Build: the Kaniko job retries base image downloads, extraction and the push three times
- Release script: step 8 mirrors the builder image into BUILDER_MIRROR_REPO so clusters with a slow link to ghcr.io pull it locally
- Start 0.3.3-dev

Changed behaviour when you upgrade:

- (none)

### Release 0.3.2

What is new (commit subjects since Release 0.3.1; group and reword them):

- Revert Release 0.3.2: start the release again from 0.3.2-dev (the check of the release commit failed on a flaky test)
- Studio: the conversation order test no longer depends on two conversations being created in different clock ticks
- Build: the cache diagnosis uses cargo's current fingerprint log target cargo::compiler::fingerprint
- studio-update: --version <release> deploys a published release studio image without building
- studio-update: warn and ask before deploying a -dev build that refuses released builder images
- Start 0.3.2-dev

Changed behaviour when you upgrade:

- (none)

### Release 0.3.1

What is new (commit subjects since Release 0.3.0; group and reword them):

- Build: opt-in Kaniko base image cache (claim, warmer, harness.kaniko_cache) for agent image builds
- Build: optional cache diagnosis (CARGO_LOG fingerprint log) for agent image builds
- Studio: show each Tool packages menu entry as one compact line, description as tooltip
- Start 0.3.1-dev

Changed behaviour when you upgrade:

- (none)

### Release 0.3.0

What is new (commit subjects since Release 0.2.0; group and reword them):

- Assistant: trace a failing generated crate to the builder image, not to the spec
- Studio: a development build refuses every released builder image and suggests none
- Release script: step 10 bumps main to the next -dev version after the studio image
- Docs: ADR-0136 addendum "Run variables" (supersedes the test-runs-read-OpenBao addendum), ADR-0140, user guide 16, studio AGENTS
- Studio: explicit button to write studio run variables as cluster secrets, copied by the backend
- Studio: the run panel and the light test card offer "Set for studio runs" when a run lacks a variable
- Studio: Run variables dialog in the Settings menu and studio-run state next to the cluster state in the network credentials
- Studio: a run that fails to load for a missing environment variable carries its name as missing_variable
- Studio: every studio run reads the workspace run variables and redacts them; studio runs no longer read OpenBao
- Studio: per-workspace run variables stored next to keys.json, with list, set and remove routes
- Studio: the light chat renders answers and the test card answer as markdown with folded reasoning
- Studio: the light chat scrolls on its own, the page, header, agent list and composer stay fixed; e2e scenario long-chat
- Studio: expert runs read the mapped secrets of the harness for that run only and redact them; a note when they cannot be read
- Studio: use the workspace's [harness] ollama_host for model discovery, runs and the assistant when the process has no OLLAMA_HOST
- Studio: the light chat reads the agent list once when a turn ends and then selects the new agent
- Studio: effect-block-body also refuses return of a call in a block body unless its name says it returns a cleanup
- Studio: switching between the light and the expert shell no longer drops a running turn (the light chat does not reset the store, init clears the agent scope)
- check --affected runs the light shell interaction e2e after the start smoke test; documented in the AGENTS.md files
- Studio: component tests with Testing Library and jsdom for the light chat, the cards, the history panel and the agent list
- Studio: ESLint rule effect-block-body (an effect callback has a block body or returns a function) and the two effects of EditorApp fixed
- Studio: the light chat reloads the agent list and the history when a turn ends, so a new agent card no longer says Looking up the agent for up to 15 s; e2e scenarios adapted
- Studio: the light chat effect that scrolls to the end no longer returns the Promise of scrollIntoView (React: destroy is not a function after every message)
- Studio: interaction e2e for the light shell (answer, failing provider, choice, approvals, history, mode switch) against a model stand-in; it reproduces the destroy is not a function crash
- Studio: the light agent name drops the .harness.json suffix and every problem case says its concrete reason (settings, spec, deploy, publish, cluster, setup)
- check --affected runs the frontend lint, tsc and unit tests as the step studio-web when studio/web changed
- Studio: the agent card selects the raw agents list and finds the agent outside the store selector (error 185 rule)
- Merge the guardrails (stable store selectors, host features, studio registry, write_script, push guard, start smoke, otel in the studio) and the light shell render fix into light mode stages B and C
- Docs: light mode stage C (cards, test runs, price table, deploy and rollback from the chat) in the user guide, ADR-0140, the ADR-0136 addendum, F14.47, the AGENTS.md files and the README
- Studio: the rollback tool of the light assistant asks first, then deploys the earlier version again and records it as a rollback
- Studio: the deploy tool of the light assistant asks first with the cost line, then releases the agent and the chat follows it with a progress card
- Studio: a release (POST harnesses/{path}:release) publishes, builds and deploys an agent as one job with a progress event per stage, refused in plain words until the admin finished the setup; the OpenAPI shows the 202 of :rollback on a deploy
- Studio: the cost per run of an agent is the mean of its recent test runs (kept with each test_run event) and shown on the agent list, unknown before the first test
- scripts/studio-smoke.sh: work on a private copy of the frontend outside the repository (npm ci only when the lock changed, Chromium installed there), STUDIO_WEB_DIR keeps in-place use
- Studio: build with otel like the other apps, so specs with tracing export their spans in studio runs; no host feature exclusions left
- Studio: a studio-wide price table filled from the providers' list prices (source and date 2026-12-04), editable under Settings, prices every run; a local model costs nothing and an unknown one stays unknown
- Studio: the light chat shows a test card (what was sent, the answer, time and an honest cost) when the assistant runs a test
- Studio: run_test, a light mode tool, runs the agent in the studio with its mapped secrets read from OpenBao in memory for that run only, redacts them everywhere, and always writes a test_run event
- Studio: start smoke test (npm run smoke, scripts/studio-smoke.sh) loads the expert and light shell in headless Chromium with screenshots and fails on page, console or React errors; run by check --affected when the studio UI or backend changed
- Studio: ask_choice, a light mode tool, shows a clarifying question as a choice card whose click is the next message
- scripts/push-guard.sh: report commits that weaken the checks (xtask, lint configuration, ignore/allow/disable, deleted tests, raised bounds) and exit 3; private, documented in RELEASING.md
- ahornblatt-test: write_script and set_mode (a script is started once to wait out ETXTBSY); check-arch forbids setting 0o7xx by hand in test code; call sites migrated, the oci spawn lock removed
- xtask: check-arch forbids RegistryConfig::from_env, RegistryAuth::from_env and AHORNBLATT_REGISTRY_AUTH in the studio outside registry_auth.rs; validate, catalog and package routes now use studio_registry
- Studio: How it works of an agent, three to five plain sentences written once per spec version (GET light/description) and shown on the agent card
- Studio: the light chat shows an agent card (purpose, brain, runs and cost, what it may do, Edit in chat, Open in Expert mode) when the assistant creates an agent, and New agent starts a chat for it
- Studio: create_agent, a light mode tool of the assistant, asks first and then makes a draft agent (spec and harness, one history entry) and binds the conversation to it
- xtask: check-arch requires every app with an explicit ahornblatt-host feature list to enable all of the host default features (tool-network), exclusions in a commented table
- Studio: the assistant passes a plain summary and a reason with save_spec and write_harness, which the history shows instead of the computed sentence (NewEvent::why is in use)
- Studio: assistant approvals carry a kind, a title, plain effects and a cost line, the light chat shows them as an approval card, and every decision is written to the history
- Studio: ESLint rule stable-store-selectors forbids selectors that build a value (React error 185), the seven existing ones fixed, "correct once, then a rule" in AGENTS.md
- Studio: the assistant takes mode light and an agent on a message, adds the plain-words rules and works on the agent's own spec
- Studio: select stable values in the light chat and the inspector so the light shell no longer loops (React error 185)
- Docs: light mode stage B - history, undo, roll back and versions in the user guide, ADR-0140 implementation notes, F14.47, the studio AGENTS.md files and the README
- Studio: a failed run of the editor is written to the history as test_run (owner decision 6: runs of the assistant and light mode are always recorded, an editor run only on failure), and the event log loses its blanket dead-code allowance
- Studio: the History panel has Undo for a change not published yet and Roll back (to before a change, or to an earlier version) behind a question, the refusal shown in the backend's words
- Studio: the light shell has a History panel - the entries of the selected agent or all, in words, with the marker (not published yet, in a version, running now, undone), the plain diff and older pages, a drawer under 1024 px
- Studio: every successful deploy is a numbered version (GET /versions, version in /light/agents), :deploy takes only the image of a listed version, and POST /events/{id}:rollback on a deploy redeploys that version and records rolled_back
- Studio: POST /events/{id}:rollback rolls back a draft change and everything after it in the agent, every file back to the state before the earliest of them, all or nothing
- Studio: POST /events/{id}:undo takes a not yet deployed change out through the studio's ops (a spec stays open and live), refuses when a later change builds on it, the file was edited elsewhere or has unsaved edits, and records change_undone
- Studio: the undo dependency check - a draft change can be undone on its own unless a later change of the same file builds on it, and the history says so per change (can_undo)
- Studio: the history marks every change as draft, in a version or undone and the deploy that runs; /light/agents counts the drafts since the last deploy
- Studio: GET /events (filters by agent and kind, paging, newest first, the agent in words) and GET /events/stream (live) over the workspace event log
- Studio: a stored or deleted secret is written to the event log by name only (key, variable, version), and the log is part of the check that the value is kept nowhere
- Studio: the end of a build, a deploy and a publication, and an undeploy or removal, are written to the event log (once each, with the reason when it failed)
- Studio: file writes, renames and deletes of the studio routes and the editing tools are written to the event log (agent_created for a new harness file, file_changed with copies for other files)
- Studio: autosaves of one spec within a minute by the same origin are one change in the event log (a replacing line that keeps the earliest before); assistant saves are never merged
- Studio: a saved change of a spec is written to the event log as spec_changed with a plain-language summary, a plain diff and before/after copies
- Studio: the workspace event log, an append-only events.jsonl per workspace with content-addressed before/after blobs, paging, replaced lines and the 180 days / 20,000 events retention
- Merge origin/main (studio registry credentials and tool-network fixes) into the light mode stage A work
- Studio: conversations can belong to an agent (harness) and the light chat shows the agent's conversation with plain answers; docs for light mode stage A
- Studio frontend: "Open in Expert mode" deep links (?mode=expert&agent=&tab=) open the agent's root spec at the named place, with the link in the light chat head
- Studio frontend: My agents in the light shell – a card per agent with name, purpose, traffic light and note, refreshed from the light agents route
- Studio: GET /light/agents lists the harnesses as agents with name, purpose, plain status, brain and what they may do, from the files, the history and the cluster
- Studio: the pure "What it may do" summary of an agent (read or write per tool group, network grants, other agents, file access, egress) for the light mode
- Enable tool-network in the studio, the CLI and the server builds so specs with network grants run there
- Studio: the pure status of an agent for the light mode (running, draft, not published, problem, paused) with its plain note
- Studio: publish, generate, lock and run use the registry credentials stored for the workspace, with a refusal text that names the registry step
- Studio: friendly names for models, built-in tools, packages and servers in one pure table for the light mode
- Studio frontend: the studio mode can be chosen in the setup Done step and when a workspace is created (light preselected)
- Studio frontend: app/page.tsx chooses between the expert shell and a new light shell with header and Light/Expert switch
- Studio frontend: the studio mode (workspace default, per-browser choice, ?mode= link) as a pure helper and a store
- Studio: the workspace configuration carries the studio mode (light or expert, absent means expert); ADR-0140 records the owner decisions for the MVP
- Studio: Network access group in the inspector for tools, tool files, package tools and self-made tools, with the credentials link and Use declaration; docs for ADR-0135 stage 3
- Studio: the Network group lists the hosts of tool network grants as their own group, and the local package build shows the warnings of each tool
- Assistant: the prompt describes tool ABI v2 (HttpRequest, network declaration, grant from the declaration without invented secrets); docs for the egress group and build warnings
- Studio: the local package build lists the warnings of each tool, and the egress view groups the hosts of tool network grants as their own group
- Test: wait out ETXTBSY before probing a just-written rustc stand-in, so a parallel fork does not read as no rustc
- Tool packages: end-to-end test of a package with network access, docs for ADR-0135 stage 2 (developer guide, ADR note, feature catalog, README)
- Studio: adding a package that declares network access inserts a grant (hosts, header template) and the confirmation lists hosts and credentials
- Tool packages: catalog entries, tools inspect and the studio Tool packages view show the declared network access
- Tool packages: grants for package tools in tool_packages[].network, narrowed to the declaration, refused without a grant, bounded by the policy, egress and generator
- Tool packages: the network declaration is covered by the signature (manifest and annotation), recorded in the lockfile, and lock shows its changes
- Tool packages: network declaration in the manifest (ABI 2), module import check on pack and build, warning for unused declarations
- Docs: developer guide (tool ABI v2, http guard), architecture, ADR-0135 implementation note and self_tools.network wording, feature catalog F13.16 and F13.11
- User guide: network access for tools, self_tools.network, policy keys, reference, tested example
- Egress: list the hosts of tool network grants and their insecure_http entries
- Equivalence: a tool with a network grant behaves the same in the interpreter and in a generated app
- Generator: tools_in and run_with_runtime for specs with network grants; ProvisionedAgent::tool_runtime
- spec validate and the studio validation show network grants that the tool policy does not allow
- Apply the tool policy network bound to the grants of every node when the tree is loaded
- tools_dir: a network field in a tool file is skipped; tools of the folder use self_tools.network
- Self-made tools get the network only through self_tools.network
- Test: a tool_files tool can carry a network grant and is validated and granted like an inline tool
- Host: tool_network resolves grants and builds the network sandbox; the loader uses it
- Host: expand_header_with resolves ${VAR} and ${basic:USER:PASSWORD}; fetch headers use it
- Toolbuild: HttpRequest helper for tools (ABI v2), template version abi-v2.0
- Add GuardedToolHttp: the ToolHttp port on the guard, configured from the grant
- Rebuild fetch on the shared guard; the identity becomes a hop hook (https to http redirects are now refused)
- Guard: follow redirects by hand, re-check every hop, refuse https to http, hop hook
- Guard::send: scheme rules, allow list, resolve and pin, methods, config headers, body cap, timeout
- Add ahornblatt-http-guard with host matching, address rules and the Resolver port; fetch uses it
- Sandbox ABI v2: mask grant secrets in responses, errors and tool output
- Sandbox ABI v2: bound each request by the time left and cancel it with the call
- Sandbox ABI v2: request and response protocol, size cap and request cap
- Sandbox ABI v2: import detection, grants per tool, async path for v2 modules
- Add NetworkGrant, guest request and response, ToolHttp port and Masker to ahornblatt-tools
- ADR-0140: light mode for ahornblatt studio with its phases
- Add network keys to the tool policy with check_network
- Validate network grant insecure_http entries and limits
- Validate network grant headers: allowed host, name, forbidden names, placeholders
- Validate network grants: hosts and methods
- Collect network grant header variables and understand basic placeholders in external_variables
- Add NetworkGrantSpec for tools and self_tools (ADR-0135 stage 1)
- ADR-0135 accepted: network access for WASM tools through one host import, with grants in the spec, a policy upper bound, https rules and three stages
- Show the open file and its tool package in the assistant chip and send it with the unsaved buffer when no spec is open
- Tell the assistant about the open editor file when no spec is open: its content (unsaved buffer first, cut at 64 KiB) and the tool package it belongs to
- Accept the open editor file (path, optional unsaved content) in the assistant request
- List the catalog packages in the + Tools menu of the studio canvas, with badges, search, in-use and update states, and Other package (by reference) for the rest
- Show the publish proposal of the assistant as an approval card without a diff, with the docs of the assistant and tool packages
- Tell the assistant how tool packages work: layout, manifest, the code contract of a tool, tests and the workflow up to the publish proposal, and test that it may write a manifest
- Add propose_publish_tool_package for the assistant: the user approves a card with package, version, registry reference and signature before the publish of the :publish route runs
- Add the assistant and MCP tools list_tool_packages, new_tool_package and build_tool_package, sharing the code of the tool package routes, with one build at a time and a time limit
- Add the Local packages section to the studio frontend: new tool package, build and test with errors per tool, publish, and make a package from tool files, with the user guide, README, web notes and feature catalog
- Add local tool packages to the studio: new, build and test with errors per tool, publish with signing and catalog entry, make a package from tool files, and commit tools/<name>/ to the project repository
- Add scaffold options, per-tool diagnosed builds, packing with a given checkout and CatalogStore::add_package to ahornblatt-toolpkg
- Move the tool package scaffold and the folder check from ahornblatt-tools-app into ahornblatt-toolpkg so the studio can share them
- Add the Tool packages management to the studio frontend: sync, remove from catalog, re-sign, policy editor and the Tool signing key setup step, with the user guide, ADR note and feature catalog
- Add the tool signing key setup check and create action, and sync, remove and re-sign of the tool catalog in the studio
- Show and edit the workspace tool policy: trusted keys and require_signatures, and let ahornblatt.toml carry a [harness] table
- Allow the restricted OpenBao token to read and write the tool signing key path of the studio
- Move catalog sync, remove and re-sign into CatalogStore so the studio and ahornblatt-tools share them
- Normalize the registry server of the cluster secret and of stored deployment settings so tool package references have no scheme
- Lay out the pods of the KUBERNETES overview as full-width rows with truncated names and side-by-side meters
- Validate the harness Resources fields as Kubernetes quantities and show the defaults as placeholders
- Show CPU, memory, restarts and last termination of agent pods in the KUBERNETES tab, with a memory banner
- Show requests, limits, usage, restarts and last termination of each pod container in the cluster agent list
- Let the studio read pod metrics: get/list on pods of metrics.k8s.io in its ClusterRole
- Document github-login as the optional git user of studio builds
- Cut Kaniko's usage text from the build log, keeping the error lines
- Refuse a build with git_unreadable when GitHub says the token cannot read the project repository
- Use x-access-token as the git user of the Kaniko build when no GitHub login is stored

Changed behaviour when you upgrade:

- (none)

### Release 0.2.0 (ahornblatt – the project is renamed, egress per harness, a lot more studio)

The project is renamed from grauwolf to **ahornblatt** (ADR-0139). Everything carries the new name and the
old names are not read anymore; there is no transition, so existing installations are set up again. The
spec format is unchanged apart from the harness file's new optional `egress_strict`.

The rename (ADR-0139):

- Programs `ahornblatt` (with the short alias `ab`), `ahornblatt-tools`, `ahornblatt-k8-ops` and
  `ahornblatt-studio`; crates `ahornblatt-*`; environment variables `AHORNBLATT_*`; `ahornblatt.toml`,
  `ahornblatt.lock` and `.ahornblatt`.
- Kubernetes: annotations and labels `ahornblatt.io/…`, objects and namespaces `ahornblatt-*` (for example
  `ahornblatt-studio`, `ahornblatt-builds`, `ahornblatt-callers`, `ahornblatt-egress`); OpenBao paths
  `kv/ahornblatt/…`.
- Images `ghcr.io/agentsw0rk/ahornblatt`, `ahornblatt-tools` and `ahornblatt-builder`; repositories
  `agentsw0rk/ahornblatt`; website https://ahornblatt.agentswork.de; a new maple-leaf logo and the
  slogan "Every leaf verified."

Core:

- Egress per harness (F14.42, ADR-0128 H16): `egress_strict` in the harness file; `egress_cluster_cidr`,
  `egress_dns_namespace` and `egress_dns_selector` under `[harness]` in `ahornblatt.toml`; `agent deploy
  --harness` reads them as defaults that the flags override.
- `ahornblatt-k8-ops studio deploy` keeps the tunnel source of the existing NetworkPolicy when no tunnel
  option is given.
- `agent allow/deny`, `agent remove` and `agent check` are library code in `ahornblatt-cluster-setup` (the
  CLI output is unchanged).
- `ahornblatt-tools new` scaffolds a package that also builds inside another Cargo workspace.
- The container images are built only on tags and by hand; they are public packages.

ahornblatt studio (Enterprise):

- Tool packages view (ADR-0138 stage 1): the catalog of the workspace registry with versions, tools,
  signatures and the tool policy's verdict, "Used in", add to a spec and update with the lockfile diff;
  *Sync catalog*, *Remove from catalog* and *Re-sign index* with a tool signing key kept in OpenBao
  (setup step *Tool signing key*), and the workspace tool policy (trusted keys, `require_signatures`)
  edited in place (ADR-0138 stage 2); stage 3: *New tool package* into `tools/<name>/` of the project
  repository, *Build & Test* with the compiler errors by tool, *Publish* (pack, sign with the OpenBao key,
  push, catalog entry) and *Make a package from these tools* for the `tool_files` of a spec.
- KUBERNETES tab as list and detail: one primary action per agent, banners, the pipeline per agent, tabs
  Overview, Callers (allow and deny callers, F14.38), Test call, Logs and Activity; cleanup actions
  (undeploy with data, remove agent, check credentials, F14.43).
- Deploy prepares a new agent itself; the step "Prepare" can be clicked; the builder image's version is
  checked before a build with a one-click fix.
- Network group with the egress targets (F14.42); forms for model parameters, fallback models, limits,
  moderation and `auth.spiffe` (F14.41); New spec offers templates (Simple, Chat, Tools / ReAct, Graph,
  Planner, GOAP); port types on the canvas come from the node's parameters; the side bar is collapsed by
  default (Ctrl/Cmd+B).

Changed behaviour when you upgrade:

- Everything named grauwolf is gone: install the new programs, rename `grauwolf.toml`/`grauwolf.lock` to
  `ahornblatt.toml`/`ahornblatt.lock` and `GRAUWOLF_*` variables to `AHORNBLATT_*`.
- Clusters set up with 0.1.x are set up again: remove the agents and the studio deployed under the old
  names, then run the setup and deploy with the 0.2.0 tools (namespaces, OpenBao roles and paths get the new
  names).
- Build agent images with `builder_image = "ghcr.io/agentsw0rk/ahornblatt-builder:0.2.0"` and use the 0.2.0
  CLI and studio; the studio refuses another builder version before the build.
- Harness files with `egress_strict` are rejected by older tools.

### Release 0.1.4 (moving the project repository, taking agents over, studio deploy behind a tunnel)

Makes changing the project repository of a workspace one step, separates taking an agent over from
removing it, and lets `studio deploy` follow the tunnel setup of the cluster. The spec format is unchanged.

Core:

- `ahornblatt-k8-ops studio deploy` takes `--tunnel-namespace` and `--tunnel-selector` (`key=value[,…]`):
  the NetworkPolicy `ahornblatt-studio-ingress` admits exactly those pods (one entry, both must match) and
  the deploy warns when no tunnel pod is found. Without the options the namespace `cloudflared` is used as before.
- Rights: every `ensure` is a server-side apply, so the studio's ClusterRole and `doctor` require
  `patch` on jobs and namespaces too (in-cluster builds failed with HTTP 403); a test keeps "may create
  implies may patch".
- `ahornblatt-git`: report the local work of a clone (uncommitted changes, unpushed commits), back it up to a
  backup branch or a git bundle, and check push access to a remote.
- Generated crates build the host again without the agent tree features (`spec_variables` is gated), and
  the drain delay test runs only with the `service` feature.

ahornblatt studio (Enterprise):

- Changing the project repository is one step: one confirmation, then local work in `build/` is backed up
  (a branch `ahornblatt/backup-<time>` in the old repository, else a bundle in the studio's history), `build/`
  is cloned from the new repository and every harness is generated and published again, with progress lines.
- Failed publications are visible in the status bar with the reason and a Retry; commits left over from a
  failed push are pushed again, and a changed GitHub token retries failed publications once.
- A workspace remembers its previous repositories; agents marked by one of them are taken over by deploy and
  prepare with a log line and show as "ours (previous repository)".
- The Kubernetes agent list separates *Take over* (only the owner mark changes, nothing is removed) from
  *Remove*, and offers one take-over banner per foreign repository of the workspace's agents.
- Private tooling for the owner: a release script and a script that brings the current main into the
  studio in the cluster.

Changed behaviour when you upgrade:

- Build agent images with the 0.1.4 builder image (`builder_image ...:0.1.4` in `ahornblatt.toml`) and use the
  0.1.4 CLI and studio.
- Re-run `ahornblatt-k8-ops studio deploy` (with your tunnel options) so the studio's ClusterRole gets
  `patch` on jobs; a deploy without the tunnel options resets the NetworkPolicy to the namespace `cloudflared`.
- The studio API's cluster agent owner state has the new value `previous_repository`; the action formerly
  called *Take over and undeploy* is *Remove*.

### Release 0.1.3 (A2A robustness, user tokens and ahornblatt studio in Kubernetes)

Hardens A2A calls and the rollout of agents, adds users with tokens in the cluster, observability in the
harness file and runs ahornblatt studio (Enterprise) in Kubernetes. The spec format is unchanged;
`builtin_tools.fetch.headers` is a new optional field and the harness file may carry `observability`.

A2A robustness (ADR-0133):

- A2A calls are retried at most twice, and only where the request did not run.
- An agent keeps serving 5 s after SIGTERM and drains the mTLS listener, in `spec serve` too; the pod gets
  `terminationGracePeriodSeconds` of 120 s to finish its requests.
- An agent pod is replaced without a gap (`RollingUpdate` with `maxSurge` 1 and `maxUnavailable` 0);
  `Recreate` is used only with a data volume.
- `/health` answers 503 until the mTLS listener is up, so a new pod is Ready only when mTLS callers reach it.

Credentials:

- Credential sources may supply any variable the spec names itself (ADR-0110 addendum), not only
  ahornblatt's own; a mapped variable that the spec tree does not name is refused at start, and
  `secret set --variable` warns when the name is not one of ahornblatt's.
- `builtin_tools.fetch.headers` adds headers to requests to matching hosts only, with placeholders from the
  environment; they replace the model's headers and are never sent after a redirect.

User tokens in the cluster (ADR-0136):

- The ConfigMap `ahornblatt-users` holds users with hashes only; it is mounted into the agent and named by
  `AHORNBLATT_USERS_FILE`. The service watches it: a user added or removed takes effect without a restart.
- `ahornblatt-k8-ops agent user add`, `list` and `remove` manage the users (the new token is shown once);
  `agent token rotate` rotates the server token of an agent.

Harness file and tests:

- `observability` (`otel`, `events`) in the harness file controls traces and events of `agent deploy`
  (ADR-0128 H15).
- Tests keep their files in `TestDir` (export test, CLI process and command tests, registry, git, lockfile
  and skills tests, tool build tests) instead of shared or leftover directories.
- ADR-0136 (user tokens) and ADR-0137 (ahornblatt studio in Kubernetes) are accepted; ADR-0134 (improving a
  harness from its own runs) and ADR-0135 (network access for WebAssembly tools) are proposed.

ahornblatt studio (Enterprise):

- Secrets per agent: a Secrets section in the harness inspector lists, sets and deletes secrets, maps them to
  variables (offered from the variables the spec names) and shows variables from OpenBao.
- Access section: show (copy once) and rotate the server token, list, add (token shown once) and remove
  users, and a test call of the agent through a port-forward of the Kubernetes API.
- Observability toggles (traces, events) in the harness inspector; KUBERNETES tab with traces and events
  chips and an events filter.
- The studio in Kubernetes (ADR-0137 stage 1): `ahornblatt-k8-ops studio deploy`, `undeploy` and
  `secret set` run it as one replica with tokens from a mounted Secret; `serve --cluster` (or
  `AHORNBLATT_STUDIO_CLUSTER`) selects the cluster mode, whose setup dialog shows the tokens read-only with the
  Secret's key status. The studio image is built privately from its Dockerfile.
- The assistant prefers model nodes for judgement, announces code as WebAssembly and explains a missing
  wasm32 target (tool build errors and diagnostics carry the hint).

Other changes:

- The feature catalog is up to date (harnesses with A2A, deployment setup, assistant, cluster overview) and
  lists the studio features F14.35 to F14.46 (F14.35 to F14.37 and stage 1 of F14.46 implemented, the rest
  planned).

Changed behaviour when you upgrade:

- Build agent images with the 0.1.3 builder image (`builder_image ...:0.1.3` in `ahornblatt.toml`) and use the
  0.1.3 CLI and studio.
- The first deploy restarts every agent once (new `ahornblatt-users` ConfigMap mount and environment).
- Harness files may now carry `observability`; older tools reject it.
- `GET .../secrets` of the studio API returns `{secrets, suggested_variables}`.
- Build the studio image as 0.1.3 so that its version matches the builder.

### Release 0.1.2 (A2A between harnesses)

Adds agent-to-agent calls between harnesses, the Ollama address of a workspace, and many improvements of
ahornblatt studio (Enterprise). The spec format is unchanged; `auth.spiffe.id_path` is a new optional field.

A2A between harnesses:

- A `harness:` reference in `agent_tools` names another harness of the workspace. It is resolved when the
  harness project is generated, checked against the target's root spec (step types and the text-only A2A
  rule) and refused outside a workspace.
- Deploying a harness admits it at the `harness:` targets of its spec tree with call grants; grants of
  removed references are withdrawn, and callers that already reference a target are admitted when the
  target is prepared. The studio streams the grants in the deploy and prepare log.
- Local runs (`spec run`, `chat`, `serve`, `mcp`, and runs in the studio) resolve `harness:`
  references as local sub-agents when the spec lies in a workspace and report them on stderr.
- ahornblatt studio (Enterprise) draws A2A calls as dashed edges between agent frames on the Workspace canvas:
  create them by dragging an agent's Output to another agent's Input, select and remove them; failing
  edges are red and the inspector lists the problems. Each agent node shows its own flow summary.

Configuration:

- `[harness] ollama_host` in `ahornblatt.toml` is the `OLLAMA_HOST` (pod env and egress) of a deployed agent
  whose spec uses Ollama; loopback addresses are refused. ahornblatt studio (Enterprise) sets it in the
  deployment setup and shows the derived value in the harness inspector.

ahornblatt studio (Enterprise):

- KUBERNETES overview polls silently, keeps its rows and shows the time of the last update; a Callers
  column lists who may call each agent.
- Logs show ANSI colours; copying a log drops the escape codes.
- Answers render as markdown (tables, code blocks, links in a new tab) in run transcripts and the
  assistant; reasoning that local models leak into the answer is folded into a collapsed Reasoning block.
- The last publication state of each harness, with its time, survives a studio restart.
- Deploy stays enabled with the last good image when the latest build failed or still runs.
- The deployment setup dialog keeps its tables inside the dialog.

Other changes:

- Frontend dependencies: `monaco-editor` 0.58.0 (with `dompurify` 3.4.17) and `tailwindcss` 4.3.5; unused
  `zod` dropped.
- `export-public.sh` no longer dies on SIGPIPE.
- The German handbooks are translated again from the English state of 2026-11-23.

Changed behaviour when you upgrade:

- Specs with `harness:` references need the 0.1.2 runtime: build the images with the 0.1.2 builder image
  (set `builder_image` in `ahornblatt.toml` accordingly) and use the 0.1.2 CLI. Agents built with an older
  builder reject `auth.spiffe.id_path` at start (`unknown field`).

### Release 0.1.1 (security update and deployment)

Contains a dependency update for published advisories and everything since 0.1.0. The spec format is
unchanged; the harness file, `ahornblatt.toml` and `ahornblatt-k8-ops` have new options.

Security:

- `wasmtime` 50.0.2 is outside the affected ranges of RUSTSEC-2026-0566 to RUSTSEC-2026-0573. ahornblatt's earlier
  build (without the `threads` and `gc` features) is in the affected ranges of RUSTSEC-2026-0567 and
  RUSTSEC-2026-0570.
- `url` 2.5.9 (RUSTSEC-2026-0592).
- Rebuild what embeds these libraries: pull or build the 0.1.1 images (`ahornblatt`, `ahornblatt-tools`,
  `ahornblatt-builder`), then regenerate and rebuild your agents with them. A generated `Dockerfile`
  accepts only the builder of the version that generated it, so use the 0.1.1 CLI together with
  the 0.1.1 builder image (and set `builder_image` in `ahornblatt.toml` accordingly). Agents built with
  the 0.1.0 builder keep the old libraries until they are rebuilt.

Deployment:

- Harness fields `replicas`, `resources`, `data_size`, `ingress`, `egress`, `cluster_name` and `namespace`;
  `[harness] builder_image` and `name_prefix` in `ahornblatt.toml`. An image or registry with a URL scheme
  (`https://…`) is refused.
- `ahornblatt-k8-ops`: `agent deploy --render`, `--tls-issuer`, `--ingress-class` and `--adopt`; `agent add` takes
  `--harness`, `--owner` and `--adopt` and makes the server token; `doctor --live` measures NetworkPolicy
  enforcement with a probe pod. Connection errors name their cause.

Changed behaviour when you upgrade:

- An agent without `resources` now gets requests of 50m CPU and 64Mi memory and a memory limit of 256Mi;
  the next deploy restarts it.
- Deploying a harness from a project repository marks the agent's namespace with its owner; a deploy from
  another project is refused without `--adopt`.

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

## License

ahornblatt is licensed under the [Apache License, Version 2.0](LICENSE); see also [NOTICE](NOTICE).

## Support

* Questions, bugs and feature requests: [GitHub issues](https://github.com/agentsw0rk/ahornblatt/issues)
* Guides: [user](docs/user-guide/README.md), [developer](docs/developer-guide/README.md); German: [Nutzer](docs/handbuch/README.md), [Entwickler](docs/entwickler/README.md)
