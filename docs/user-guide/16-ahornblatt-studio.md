# 16 – ahornblatt studio: drawing specs

> **Enterprise** – ahornblatt studio is not part of the open source distribution; its code is not in the public repository. This chapter documents it for users of the Enterprise edition.

ahornblatt studio is a visual editor for your specs. You draw the flow of an agent on a canvas – nodes
from the palette, edges between them – and the studio writes the spec JSON you know from the
previous chapters. Nothing is translated: the canvas edits the spec file directly, so what you see
is what `ahornblatt spec run` runs.

This chapter covers parts 1 and 2a of the studio: local workspaces – separate projects, each a
folder of specs –, drawing, and running a spec right in the studio with live events, approvals, API
keys and model lists, in an IDE-like frame with tabs, panels and a command palette – and drawing
together with a coding agent such as Claude Code, which edits the same specs through MCP while you
watch. GitHub workspaces come later; the header shows them, disabled.

## Starting the studio

The studio is one program, `ahornblatt-studio`, that serves the editor in your browser. Build the
editor once and start the studio:

```bash
cd studio/web && npm ci && npm run build && cd ../..
cargo run -p ahornblatt-studio -- serve --web studio/web/out
```

Open <http://127.0.0.1:8090>. The studio listens only on your own machine; it has no sign-in yet.
It keeps its workspaces in `~/ahornblatt-studio/workspaces` (`--root <dir>` for another folder);
`--workspace <dir>` works on that one folder only, `--addr` picks another address, `--config-dir`
another folder for your API keys (default `~/.config/ahornblatt/studio`), `--mcp-token` a fixed
token for coding agents (see [Drawing together with a coding agent](#drawing-together-with-a-coding-agent)),
`--a2a-token` the token of [other A2A clients](#other-a2a-clients-a-desktop-app),
`--assistant-token` and `--assistant-spiffe-id` the identity of the assistant (see
[The studio's own assistant over MCP](#the-studios-own-assistant-over-mcp)), `--mtls-addr` the mTLS port of `/mcp` in the cluster (see
[The assistant in the cluster](#the-assistant-in-the-cluster-how-the-studio-and-the-agent-trust-each-other)).

The script `scripts/studio.sh` does all of this in one go: it installs the frontend's packages,
builds backend and frontend and starts the studio on `~/ahornblatt-studio/workspaces`. The first time,
it creates the workspace "examples" with copies of the example specs (so the originals stay
untouched) – or, if you used the studio before, registers your old `~/ahornblatt-studio-workspace` as
"examples", leaving its files where they are:

```bash
scripts/studio.sh             # backend on :8090 and the editor with hot reload on http://127.0.0.1:3008
scripts/studio.sh --static    # static export, everything on http://127.0.0.1:8090
scripts/studio.sh --build-only
```

`--root <dir>` picks another root folder, `--workspace <dir>` a single folder, `--host 0.0.0.0` makes
it reachable from outside a container; `--help` lists all options. Ctrl+C stops everything.

## Workspaces

A workspace is a project of its own: a folder with specs, the files they refer to, a tool policy
(`ahornblatt.toml`) and a lockfile (`ahornblatt.lock`). Validation, file references and templates work
inside the open workspace; another workspace never sees its files.

Without an open workspace the studio shows its **start page**: every workspace with its name,
description, whether it is *own* or *registered*, the number of specs and the folder.

- **New workspace** asks for a name, a description and what it starts with: *Empty* (one first spec,
  `agent.json`, ready to run), *The user guide's examples* (a copy of them) or *A copy of another
  workspace*. The studio makes a folder for it in the root folder and opens it.
- **Register folder** makes an existing folder a workspace – a project of yours, or
  `docs/user-guide/examples` itself. Give the path (`/home/me/agents` or `~/agents`) and, if you
  like, a name. The files stay where they are, and the studio writes nothing into the folder; it
  notes the folder in `.registry.json` of the root folder.
- **Rename** (the pencil) changes name and description; the id in the address stays.
- **Delete** (the bin): for an own workspace you type its id to confirm, and its folder with every
  file in it is deleted. A registered folder is only removed from the list; its files stay.

The open workspace is part of the address, `http://127.0.0.1:8090/?w=examples`, so a reload or a
bookmark opens it again. An address with a workspace that no longer exists shows the start page with
a note.

In the header, next to *ahornblatt studio*, is the **switcher**: the name of the open workspace, a menu with the
recently opened ones and *All workspaces…* (the start page). The status bar shows whether
the workspace has a tool policy (`policy:`) and a lockfile (`lock:`). Switching asks first if a spec or
file tab has unsaved changes, and closes them.

With `--workspace <dir>` the studio has just that one workspace (named after the folder): the start
page lists it, and creating, registering, renaming and deleting are not offered.

## Two levels: overview and flow

A spec opens on its **overview**: one node for the agent – name, model with its fallbacks, the kind
of agent (next section), the start of the system prompt, limits – and one node for each of its
resources, connected to it:

| Resource node | Part of the spec |
|---|---|
| tool | one entry of `tools` |
| tool file, tool folder | one entry of `tool_files`, `tools_dir` |
| tool package | one entry of `tool_packages` |
| built-in: *group* | the tools of `builtin_tools` of one group (files, git, kv, todo, …) |
| MCP *name* | one entry of `mcp_servers` |
| agent *name* | one entry of `agent_tools` (a local spec or an A2A agent) |
| knowledge, long-term memory | `knowledge`, `long_term_memory` |
| skills | one entry of `skills` |
| self-built tools | `self_tools` |
| System One (RKEV) | derived from the flow, not a section of the spec: a `decide` node with `decider: system_one` (see below) |

Select a resource to edit its part of the spec as JSON on the right. Select the agent to edit name,
model and system prompt.

Decisions (`decide` nodes) are steps of the flow, so they are **not** on the overview: you find them in
the *Flow* tab.

### The kind of agent

The badge at the top of the agent node says what kind of agent the spec describes (shown in capitals, like the other badges):

| Shown | The spec has |
|---|---|
| **Agent** | a ready-made `strategy` (`single_run`, `react`, `chat`, `verified`) |
| **Graph-Agent** | a `graph` of its own without planner nodes |
| **Planner-Agent** | a `graph` of its own with a `plan` or `goap` node, in the main graph or in a subgraph |

A graph or planner agent also shows a one-line summary of its flow, for example
`Graph: 5 nodes, 1 decision`; `1 decision`, `2 subgraphs` and `1 planner` appear only when there are any. The nodes
of the subgraphs are counted, the implicit `start` and `finish` are not. Click the summary to open the
*Flow* tab. An agent with a strategy shows its strategy with *Show flow* and *Edit as graph* instead (see
[The flow](#the-flow)). The inspector shows the same when the agent or nothing is selected.

### System One as a resource

If a `decide` node of the main graph or of a subgraph has `decider: system_one` (see
[chapter 4](04-flows.md)), the overview shows one resource, **System One (RKEV)**, in its own colour
(pink), connected to the agent's **Resources** port – an external service, like an MCP server. It is
derived from the flow and is not a section of the spec, so it cannot be disconnected, parked or
deleted: it has no such actions, the hover says why, and it disappears when no `decide` node uses
System One any more. Its inspector lists the `decide` nodes that use it (a click opens the flow and
selects that node) and names the variables `RKEV_BASE_URL` (required) and `RKEV_API_KEY` (optional),
each shown as *set* or *not set* in the environment of the studio process – never the value.

### Ports

The agent node has one named port for each group of resources, on its left edge:

| Port | Takes |
|---|---|
| Tools | tools, tool files, the tool folder (`tools_dir`), built-in tool groups, tool packages (`tool_packages`), self-built tools |
| Agents | `agent_tools`: other agents, local specs or remote A2A agents |
| Resources | MCP servers (`mcp_servers`), `knowledge`, `long_term_memory` |
| Skills | `skills` |

Above them, **Input** shows the type of the spec's `input`; on the right, **Output** the type of
its `output`. Every resource has one output, **Agent**. Each port group has one colour for its socket and the
connections (tools green, agents orange, resources purple, skills rose); a resource node keeps the
colour of its kind (a tool package is lime, knowledge cyan, memory amber). A resource connects only
to the port of its group: dropping a skill on *Resources* connects nothing, and the studio says
which port it needs ("A skill does not connect to Resources: its port is Skills."). While you drag a connection, the port it fits is
highlighted. Decisions (`decide` nodes) are part of the flow and have no node on the overview.

### Connecting, disconnecting, deleting

The connections **are** the spec: what is connected to the agent is in the spec file.

- **Connect** a resource by dragging from its *Agent* output to its port of the agent (or click
  **Connect** in the inspector). It is written into the spec at its place – a tool into `tools`, an
  MCP server under its name into `mcp_servers` (`server_2` if the name is taken), and so on.
- **Disconnect** by clicking the connection and pressing Delete, with the context menu of the
  connection or the resource, or with **Disconnect** in the inspector. The resource leaves the spec
  but stays on the canvas, dashed and grey, marked *not connected*. Its configuration is kept
  (*parked*) in the layout file, so connecting it again writes back exactly what it was. A parked
  resource is not validated: it is not part of the spec. Select it to edit its configuration.
- **Delete** a resource (Delete on the selected node, the context menu, **Delete** in the inspector)
  to remove it from the spec and the canvas.

The palette of the overview places a new tool, MCP server, agent as tool, tool package, knowledge,
long-term memory, skills or built-in tool **unconnected** where you can see it – next to the agent
when that place is visible, else in a free spot of the visible canvas (or where you drop it) –,
with a template to fill in; connecting it writes it into the spec. A spec has only one `knowledge`,
`long_term_memory` and `tools_dir`: connecting a second one is refused until the first is
disconnected or deleted.

### Agents of the workspace

Below the resources the palette lists the other specs of the workspace. Drag one onto the overview
(or click it): it becomes an agent node, not connected yet, showing the referenced agent's name and
model. Connected to **Agents**, it becomes an entry of `agent_tools` that runs that spec as a
sub-agent – `{ "spec": "13-reviewer.json", "description": "…" }`, the path relative to the open
spec, as in [chapter 8](08-external-tools-and-agents.md); edit the description the model reads in
the inspector. Existing `agent_tools` entries with a local `spec` show the name and model of the
spec they run, so the overview shows who calls whom; remote A2A agents (`url`) keep a node kind of
their own (*a2a agent*).

### The flow

The **flow** is the second level: the tab *Flow* above the canvas, or a double click on the agent
node. It exists only for a spec with a `graph` of its own, which is shown there, ready to edit
(next sections). Each port of a flow node shows the type that passes there (`string`, `message`,
`tool_call`, `tool_results`, or a type of the spec; `start` the spec's input type, `finish` its
output type), and while you drag a connection the inputs it fits – the same type, or a type a
condition turns it into – are highlighted.

A spec with a `strategy` (`single_run`, `react`, `chat`, `verified`) has no *Flow* tab, and a double
click on the agent does not open a flow. The agent node (badge **Agent**) and the inspector show the strategy ("Strategy: single_run") and two actions:

- **Show flow** opens a dialog with the flow ahornblatt builds from the strategy, read only: the
  studio asks ahornblatt for it, so it is exactly what runs. The dialog says in a sentence what the
  strategy does and has the **Edit as graph** button too.
- **Edit as graph** writes that flow into the spec as an ordinary `graph` (with the types the
  strategy adds, such as `Verification`) – the spec then behaves the same and can be edited node by
  node. The spec is marked unsaved, and the *Flow* tab appears. All four strategies convert.

### Planners in the flow

The actions of a planner node (`goap`, `plan`, [chapter 6](06-subgraphs-and-planners.md)) are no
edges of the spec – the planner chooses them while it runs. The flow shows them anyway:

- **Dashed links** go from the planner node to the subgraph each action runs (or to a dashed box
  `agent <name>` for an action with `agent`), labelled with the action names. Dashed means "may
  run", not "always runs". Several actions with the same subgraph share one link with a label per
  action (`06-goap`: `write_rough_draft` and `revise` both run `write`). The links are drawing only:
  they cannot be selected, deleted or saved. The subgraphs a planner of the main graph runs stand
  side by side in a row below it, so the links read from top to bottom.
- **The planner node** shows the start state (`state: draft=none, facts_checked=false`) and the
  goals; the full text is in the hover.
- **The expected plan (GOAP only).** The studio asks ahornblatt's own GOAP planner which plan it makes
  for the start state and numbers the actions in that order: ① write_rough_draft, ② revise,
  ③ check_facts. Without a valid plan (no goal reachable, or invalid parameters) the node shows
  "⚠ no valid plan" and counts it as a warning; the hover says why. The node input is not known
  before a run, so an `input_fact` starts empty. An LLM planner (`plan`) has no expected plan: its
  one link to the step subgraph has no number.
- **Hovering an action** shows its preconditions, effects and cost (`pre: draft=final`, `effects:
  facts_checked=true`, `cost: 3`) and its description.
- **The inspector** of a planner node lists the actions in a table – number in the expected plan,
  name, what it runs, `pre`, `effects`, cost – with the expected plan or the reason there is none.

**In a run** the actions light up in the order the planner actually chose them: the link of the
action that runs glows, and each action that ran gets a ✓ with its run number (`✓1`, `✓2` …).
Replanned steps keep being numbered in run order; when the planner runs the same action again right
away (a retry after a failure), the repeat keeps its number – ①②②③ if `revise` ran twice. The nodes
inside an action subgraph report no events of their own, so the subgraph gets its `start` and
`finish` marks, not marks on its inner nodes.

## Deployment setup and the workspace configuration

A workspace is deployable when it knows its cluster, its project repository and its registry. The
**deployment setup** dialog collects them step by step: steps on the left with their state (done,
needs input, failed), the current step on the right, **Back** and **Next**. It opens by itself after
**New workspace** and **every time you open a workspace until its setup is complete**; **Not now** closes
it for this browser session of that workspace (it opens again the next time the workspace is opened or the
page is reloaded; there is no "never ask again"), and while the setup is incomplete the status bar shows a
**Setup incomplete** chip that opens it. The setup is complete when every step passed and you reached
the Done step; the studio then remembers it in the workspace configuration and the dialog stops opening
by itself. A workspace without a harness can be completed too (agents and prepare count as passed: "no
harness yet – nothing to prepare"); when you add a harness later, run Prepare again. Changing the
workspace's kubeconfig or context in the Kubernetes dialog makes the setup incomplete again, because
the cluster changed. **⚙ Settings →
Deployment setup…**, the **Harness** menu, the command *Deployment setup…* and the **Open setup**
link of a refused build or deploy open it at any time. **Close** (**Not now** while incomplete) keeps what you saved; reopening
shows the current state.

1. **Kubernetes** – (the optional *schedule image* is the CLI image of [schedules](#schedules)) pick a kubeconfig the studio already stores or paste a new one (it is sent once
   and never shown again), choose the context, **Save & check** (server, version, whether a build
   may run).
2. **Git** – the GitHub token and the project repository, the same sections as the *GitHub…*
   dialog; the step passes when the repository is set up.
3. **Registry and builder image** – registry server, user and token (sent once), where harness
   images go, the builder image and an optional name prefix. When the builder image's tag is
   another version than the studio generates for (`…/ahornblatt-builder:0.1.3` in a studio 0.1.4),
   an amber warning says so and **Use ahornblatt-builder:0.3.5** writes the right tag (registry and
   repository stay). A build is refused before it starts in that case: the generated Dockerfile
   would fail the same check only after the whole Kaniko run. Digests and tags that are no version
   (`latest`) are not checked. **Save & check** looks the builder
   image up through the registry API with the stored credentials and tells whether its manifest
   exists and, for an image index, whether it has the architecture of the cluster's nodes. While
   **Save & check** is greyed out, the reason is written below it. A stored token counts only for
   the server and user it was stored for (the server compared without regard to case): change
   either one and the studio asks for a token again and says so. A pasted URL in the server field
   loses its `https://` and trailing `/` when you leave the field; a path is refused. The builder
   image is written without a scheme (`ghcr.io/me/ahornblatt-builder:1.0`, not `https://…`).

4. **OpenBao token** – one token per kubeconfig context, because every cluster has its own OpenBao.
   Enter it once and **Save**; it is stored in the studio's configuration folder (mode 0600) and
   never shown again. **Check** asks OpenBao through the cluster's API server (valid, policies,
   lifetime), **Remove** deletes it. The restricted token made by `ahornblatt-k8-ops openbao token`
   is recommended (copy box); a root token works but is flagged. The token comes before the
   cluster check because the check's OpenBao items need it. If OpenBao cannot be reached the check
   shows the reason as a failed line, and you can still continue.
5. **Tool signing key** – whether the workspace can sign tool packages and the catalog index
   ([chapter 15](15-the-tool-catalog.md)). The key lives in OpenBao (KV v2, `kv/ahornblatt/tool-signing/<registry host>`,
   fields `private_key`, `public_key`, `fingerprint`; one key per workspace registry) and is read by the studio only
   for the moment of signing: it is never shown, logged or sent to the browser. The step shows **ok** (a key is there and
   its fingerprint is among the `oci_keys` of the workspace's tool policy), **missing (warning)** or **not trusted by the
   policy (add it)**. **Create signing key** makes a key pair like `ahornblatt-tools keygen`, stores it in OpenBao and adds
   the public key to the policy (it never replaces an existing key); **Add to trusted keys** adds the public key of a
   stored key to the policy. A missing key is a warning, not an error, and does not keep the setup from being complete:
   without a key packages and the index are pushed unsigned, which works only while the policy does not require signatures.
   The restricted token of `ahornblatt-k8-ops openbao token` may read and write exactly this path (run `openbao setup`
   again after updating so the policy has it). The step needs the OpenBao token (step 4) and says so when it is missing.
6. **Cluster check** – the checks of `ahornblatt-k8-ops doctor` against the workspace's cluster, grouped
   into *Prerequisites* (SPIRE agents, SPIFFE CSI driver, Pod Security Admission, rights on the service
   proxy), *Cluster setup* (trust domain, OIDC discovery provider, OpenBao JWT auth and KV mount) and
   *Agents*, each with ✓, ! or ✗, its message and its fix. A fix that names a `ahornblatt-k8-ops`
   command shows it in a box with **Copy**; the studio never runs it. A failed prerequisite blocks
   **Next** and says why; warnings do not. **Run again** repeats the check. While no OpenBao token is stored it starts with the hint
   "OpenBao checks need the token – step 4" and a link to that step.
   The row *NetworkPolicy enforcement* (shown when a deployed agent has its NetworkPolicy) warns that
   the API cannot tell whether the cluster enforces it, and has a button **Run live check**
   ("starts a test pod in namespace ahornblatt-netpol-check for a few seconds and removes it"). After a
   confirm it measures: a probe pod that is not an allowed caller tries the mTLS and http port of every
   deployed agent with the policy. While it runs the row shows a spinner; then it shows ✓ (enforced),
   ✗ (not enforced: the mTLS port is reachable from any pod) or ! (inconclusive: the probe reached
   neither port, perhaps no network or DNS), with a line per agent. The result stays until **Run
   again**, also when the check is repeated. It is the only cluster write of this step; the namespace
   and the Job are removed again, also after a failure. The same check is `ahornblatt-k8-ops doctor --live`
   (chapter 13).
7. **Agents** – a table of every harness of the workspace: cluster name, namespace, SPIFFE ID (short,
   the whole one on hover), OpenBao path, the owner state (*free*, *ours*, *unmarked*, *owned
   elsewhere* – the owner on hover), whether it is prepared, and a problem if the harness cannot be
   prepared. The cluster name and namespace of a row and the **name prefix** of the workspace
   (`[harness] name_prefix`) are edited in place; a preview line shows the agent name, namespace,
   SPIFFE ID, OpenBao path and role they give before you **Save**. Saving a row writes the harness
   file, saving the prefix writes `ahornblatt.toml`; the table is read again afterwards.
8. **Prepare** – **Prepare all** or **Prepare** on one row runs what `ahornblatt-k8-ops agent add
   --harness` does (namespace with labels and owner, service account, ClusterSPIFFEID, server token,
   configuration, OpenBao policy and role) and streams every step into a log, with a result per
   harness. An agent owned by somebody else is shown with **Take over…**, which asks first. A refusal
   (no OpenBao token, a prepare already running, no kubeconfig, cluster not reachable) is shown at
   the buttons. Without a stored token the step shows `OPENBAO_TOKEN=… ahornblatt-k8-ops agent add
   --harness <file>` per harness for a terminal instead of the buttons. Running it again changes
   nothing. A Deploy of a harness whose agent the cluster does not know yet prepares it itself (see *Adding an agent to a workspace* below); a Deploy refused as *not prepared* has an **Open deployment setup** button that opens the dialog at the OpenBao token step.
9. **Done** – every step done, open or failed and every harness prepared or not.
   **Build & push next** closes the dialog and shows the pipeline bar of the first harness; nothing
   is built or deployed by itself.
   When a prepared harness is the target of other harnesses' `harness:` references, Prepare also admits those callers (the log shows `[<harness>] call grant: granted: …`).

**The workspace configuration.** Everything the dialog saves is the `deployment` section of the
workspace's metadata (an own workspace's `.ahornblatt-studio/workspace.json`, a registered
workspace's entry in the root folder's `.registry.json` – a foreign folder is never written):

```json
{
  "deployment": {
    "kubeconfig_id": "k3s-https-10-0-0-5-6443",
    "context": "k3s",
    "project_repository": { "repository": "acme/agents", "branch": "main" },
    "registry": { "server": "ghcr.io", "username": "me" },
    "openbao": { "namespace": "openbao", "jwt_mount": "jwt", "kv_mount": "kv" },
    "setup": { "opened_at": "2026-11-21T10:00:00Z", "steps": { "kubernetes": { "passed_at": "2026-11-21T10:01:00Z" } } }
  }
}
```

It holds no secret. Kubeconfigs (several, by id) and registry tokens (by server and user) are
stored in the studio's configuration folder (`kubernetes.json`, mode 0600), the GitHub token as
before. The registry, builder image and name prefix are also written to `[harness]` of the
workspace's `ahornblatt.toml` (comments and the rest of the file stay), because the command line
needs them too. Switching workspaces switches the cluster, repository and registry with them. A
workspace without a configuration gets one from the studio's single kubeconfig and registry of
earlier versions the first time it is opened. The *Kubernetes…* and *GitHub…* dialogs edit the same
data.

## Harnesses and their projects

A **harness** says how an agent and its local sub-agents are shipped as one generated, deployable
project – a file `<name>.harness.json` beside the specs ([chapter 11](11-code-generation.md#a-project-per-harness-ahornblatt-harness-generate),
[ADR-0128](../adr/0128-harness.md)). There are two places to work with them: the **overview** of a
spec that is the root of a harness, and the **Workspace** tab; the **Harness** menu of the menu bar
lists them everywhere.

- On the **overview** of such a spec, a blue dashed frame titled *harness <name>* goes around the
  agent and everything that is built into its project – tools, MCP servers, knowledge, local
  sub-agents; remote (A2A) agents stay outside. The frame shows where the last publication stands
  (see below). **Click the title** (or the badge) to select the harness: the inspector then shows
  its properties in collapsible groups – **General** (name, root spec relative to the harness file),
  **Container** (image, port, the environment – values that are not secret), **Resources** (replicas, CPU,
  memory, data size, with the defaults in the hints), **Network** (ingress host, TLS issuer, ingress class,
  *Egress on*, *Strict* and the network targets of the spec – see below), **Observability** (*Traces (OpenTelemetry)* with the *Collector endpoint* – empty: `http://lgtm.lgtm.svc:4318` –,
  *Record content* – prompts and answers then go to the trace backend, which the group says – and *Events in the pod log*;
  the endpoint and content switches need traces on, the same as `observability` of the harness file, [chapter 13](13-setting-up-a-cluster.md#traces-in-tempo)) and **Cluster** (cluster name, namespace); empty optional fields are left out of the file.
  Which groups are open is remembered. Empty Image and Port fields show the default: 8080, and
  `<registry>/<name>:<version>` once `ahornblatt.toml` has `[harness] registry = "…"`. At the bottom a status line
  reads *generated 12:03 · built @sha256:… · deployed 1/1* (or the failure, and the publish state with its short
  commit); each part opens the BUILD or KUBERNETES tab. **There is no Save button:** the harness saves itself about a
  second after your last change and when you leave a field or select something else; a small indicator says
  *saving…*, *saved*, *unsaved* or *error*. A form with an error is not written – the message shows at its field
  (and marks its group); it comes from the studio's own check or from the format check of the backend. To
  keep the history of the project repository readable, publishing waits too (see
  *The project repository* below). Click the canvas background to select the spec again.
- The inspector of the spec has a **Harness** section: its harnesses (click one to select it, the
  publish state is next to it), or **New harness** with this spec as the root, if it has none.
- **Generate project** (step ① of the pipeline bar, the Harness menu or the harness frame's context menu) writes the saved harness's project into
  `build/<name>/` of the workspace – the service crate with its `Dockerfile` and `app/`, as
  `ahornblatt harness generate` does. A project is output only: generating again replaces the
  folder. The file tree shows `build/`; the spec list leaves it out.
- The **Harness** menu of the [menu bar](#the-menu-bar) (the command *Show harnesses* opens the
  Workspace tab) lists every harness of the workspace with its publish state. A harness file that
  is not valid, or whose root spec does not exist, shows the reason in red. A click selects the
  harness for the inspector: on the overview it opens the harness's root spec with the harness
  selected, on the Workspace tab it selects its frame. The menu has the workspace-wide entries
  **New harness…** and **Generate all** (command *Generate all harness projects*: every valid
  harness; one line per harness in the menu says where its project is, with warnings, or why it
  failed). **GitHub…** and **Kubernetes…** are in the **⚙ Settings** menu of the header.

### The workspace canvas

The **Workspace** tab (the command *Show workspace*)
shows the whole workspace on one canvas. A workspace that has harnesses opens on it. Each harness
is a blue frame around the overview of its root spec – the agent, its resources and its local
sub-agents, drawn and placed exactly as on that spec's overview, with the publish badge next to
the title. A spec that is the root of no harness and no local sub-agent of another spec stands
outside the frames with its agent only, marked *· no project*; its frame has **New harness**.

- **Click a node** to select it in its spec: the inspector edits it as on the spec's own tab (the
  spec opens in the background as a tab of its own, and Undo and Redo act on the spec you last
  selected or changed here). **Click a frame's title** to select its harness.
- **Double-click an agent** to open its spec – on the flow, or on the overview for a strategy.
- **Drag a node** to move it: the position is saved in that spec's layout file, so the spec's own
  overview shows it there too. **Drag a frame by its title** to move the whole frame; the place is
  saved in `.ahornblatt-studio/workspace.layout.json` (the shift of the frame's overview, by harness
  file, or `spec:<path>` for a spec without a harness). Frames without a place are laid out in a
  row.
- Changes of a spec – yours, a coding agent's, from the disk – show on the canvas at once.

You edit the agents of the frames here as on the overview of their spec; every edit is one undo
step of the spec it changes (Undo and Redo follow the spec you last touched):

- **Connect**: drag from a resource's *Agent* output to the matching port of the agent in the same
  frame; the resource is written into the spec. Only fitting ports light up, a socket that does not
  fit is refused with a message, and so is a resource dropped on the agent of another spec.
  Two agents are connected as an [A2A call](#a2a-edges-between-harnesses).
- **Add**: pick an entry of the [menu bar](#the-menu-bar) or click a resource in the **Palette** to add it, unconnected, next to the agent of the
  spec you last selected (click a node or a frame first), or drag it into a frame to drop it there.
  Dragging a spec of the workspace from the palette into a frame adds it as an agent tool (local
  sub-agent) of that frame's spec.
- **Park and delete**: right-click a resource for *Disconnect* (it stays on the canvas, dashed),
  *Connect* or *Delete*, a connection for *Disconnect*; **Delete** removes the selected resource.

#### A2A edges between harnesses

An `agent_tools` entry whose `url` is `harness:<name>` (ADR-0128 H13: it calls the agent of
another harness of the workspace) is drawn as a **dashed amber edge** labelled `A2A <tool name>`, from the agent of the
spec that has the entry to the agent of the target harness's frame; it is not drawn as a resource node. An entry whose harness is
not in the workspace (or whose spec cannot be loaded, or that names the spec's own harness) has no
edge: the caller's agent shows a red marker, and hovering it says why.

- **Create**: drag from the *Output* of one agent to the *Input* of the agent in another frame. The spec of the
  first frame gets `agent_tools.<harness name> = { "url": "harness:<name>", "description": … }` – the description
  is the target spec's description, else its name, and the tool name is the harness name, made unique against the
  tools already there (`name_2`) – as one undo step *add A2A agent <name>*. Refused with a message: a target frame
  without a harness (use **New harness** on its frame first), an agent to itself, a call of that harness the spec already has,
  a target whose harness has the caller's spec as its root, and a call whose types do not fit the target's
  root spec (the backend's check, `POST …/a2a/check`: the same message as in the validation, naming both types; a
  warning – a typed target input – does not refuse).
- **Check**: an existing edge whose types do not fit the target's root spec is drawn **red** (and the caller's agent
  shows the message), and the inspector lists the problems under *Types*; the rule is in
  [chapter 8](08-external-tools-and-agents.md#types-of-a-call-to-another-harness).
- **Select**: click the edge or its label; the inspector shows the tool name (editing it renames the entry), the
  description the calling model sees, the resolved target (agent name, namespace and the `https://<name>.<namespace>.svc:8443` address, from
  the cluster rows of the deployment setup when they are known, else computed with the default naming) and the call grant the caller's
  last deploy reported.
- **Remove**: **Delete** on the selected edge, the *Remove A2A call* button, or right-click the edge for
  *Remove A2A call* – one undo step.
- **Call grants in the cluster**: the same menu also has *Allow call in cluster* when both agents are deployed and the caller
  may not call the target yet, and *Deny call in cluster* when it may because somebody allowed it by hand. A call that
  the `harness:` reference grants automatically shows *Call granted automatically in cluster* instead of a deny: every deploy
  of the caller grants it again, so remove the A2A call to withdraw it. Both ask first, as in the cluster list (see
  *Callers by hand* in the Kubernetes section).

**New harness** (the Harness menu, the Harness section of a spec's inspector, command *New harness…*) asks
for the root spec – a spec of the workspace – and a name, suggested from the spec's name as a DNS
label, and writes `harnesses/<name>.harness.json` with `{ "version": 1, "name": …, "spec":
"../<spec>" }`; the new harness is opened at its root spec and selected. A name that is no DNS
label is refused, and an existing harness file is never replaced. A harness file written by hand in
the explorer shows in the Harness menu the next time the workspace is loaded.

**Building the image in a cluster** ([ADR-0129](../adr/0129-building-harness-images-in-the-cluster.md)).
**Kubernetes…** in the **⚙ Settings** menu of the header (or the command *Kubernetes settings…*)
opens a dialog for what a build needs; the studio keeps it on this machine with mode 0600 and never
shows a kubeconfig or token again:

- **Kubeconfig:** paste one and save; afterwards only *kubeconfig set* and a **Context** select
  show. **Check** connects and reports the server, the Kubernetes version and either *ready to
  build* or the rights that are missing (or why the cluster cannot be reached).
- **Registry:** server, user and token of the registry the image is pushed to. The token field is
  empty after saving and the dialog says *token set*; **Remove** deletes it.
- A line says whether the **GitHub token** is set; Kaniko clones private repositories with it. The token itself is set in the GitHub dialog (below), with the project repository.

**The project repository** ([ADR-0130](../adr/0130-project-repository.md)). A workspace has one
project repository on GitHub, and every harness has one folder in it (`<name>/`, the project of its
agent tree); `build/` of the workspace is a clone of it. Every save of a spec or harness file that
belongs to a harness generates its project again, commits its folder and pushes it, in the
background – a save never waits for it and never fails because of it. Publication waits until the harness (or a spec of its tree) has been left alone for 5 seconds, so the harness form's autosave, one save about a second after each pause in typing, makes one commit about six seconds after your last change, not one per save; **Generate project** publishes at once. Open **GitHub**
(**GitHub…** in the **⚙ Settings** menu, or the command *GitHub…*); it holds the token and the repository:

- **Token:** just the token (no user name), used by the whole studio – pushing the harness projects to the project
  repository and Kaniko clones. It needs write access to the repository's contents, and
  Administration write for **Create repository** with a fine-grained token, or the `repo` scope of a
  classic token. When you set it, the studio asks GitHub whose token it is (a token GitHub refuses is not stored); the field is empty afterwards and the dialog says *token of <user> (<name>)*, and your commits are made under that name; **Remove** deletes
  it. Without a token, the dialog says so where it is needed and points to this section.
- **Project repository:** enter the repository as `owner/name` or paste its GitHub URL (`https://github.com/owner/name`,
  `git@github.com:owner/name.git`, …; only GitHub is supported for now), enter the branch (`main` by
  default) and **Save**. The repository is kept as `owner/name` in the workspace's settings; there
  is no secret in it.
- **Create repository** makes the repository on GitHub, private, with that token; if it exists
  already, nothing happens. **Set up** clones it into `build/` of the workspace. Files that were
  already in `build/` are adopted and committed with the first push (the dialog says *adopted
  existing build/ files*). If the workspace is itself a git checkout, `/build/` is added to its
  `.gitignore` (*added /build/ to the workspace's .gitignore*), so the generated projects are
  versioned in the project repository only.
- **Remove** (asks first) forgets the setting; nothing is pushed any more, and the repository and
  `build/` stay as they are.
- **Changing the repository.** `build/` only holds generated output – your specs are the source of truth – so
  moving to another repository is one step. Type the other repository and **Save**; the studio asks
  once: *Generated projects will move from `owner/old` to `owner/new`. They are rebuilt from your
  specs. Continue?* After you confirm, a progress list shows each step: *moving*, the backup, *cloned*,
  *generating …* and *published … <commit>* for each harness, and at the end *N projects published to
  `owner/new`*. The studio refuses only while a publication or a build of the workspace is running (try
  again when it is done) or when the new repository does not exist or the token cannot write to it – then
  nothing is changed (**Create repository** creates the repository named in the field, before you save it).
  Work in `build/` that is not in the old repository (commits that were not pushed, files that were not
  committed) is never lost and never asked about: it is pushed to the branch `ahornblatt/backup-<date>-<time>`
  of the **old** repository (the progress list ends with *previous work saved in the old repository,
  branch …*); if that push fails, it is written as a git bundle file in the studio's history folder,
  `<config dir>/history/<workspace>/backups/<date>-<time>.bundle`, outside the workspace (*previous work
  saved as …*; restore it with `git fetch <file> refs/heads/*:refs/heads/*`). The recorded publications of the
  old repository are forgotten, and every harness is generated and published to the new one by
  itself.
- **A publication that failed** (no GitHub token, a token GitHub refuses, a rejected push) is not silent: the
  status bar shows *publishing <harness> failed: <reason>* with **Retry**, and the harness badge says *failed*. A
  commit that could not be pushed is pushed with the next attempt. When you set a new GitHub token, the studio
  retries the failed publications once by itself.

Each harness shows where its last publication stands – on its frame on the overview, in the Harness menu, in the
BUILD tab (and, short, in the inspector's status line) and next to it in the Harness section of the spec inspector:
*queued*, *publishing…*, *published* with the short commit (a link to it on GitHub), *unchanged*
(the project did not change, so there is no commit), *failed* (the reason on hover and in the
inspector) or *not set up*, each with how long ago it happened (*published a1b2c3d · 2 h ago*, the full date on hover). The last state is kept across restarts of the studio; where it kept none, the last commit of the harness's folder in the local project clone is shown as *last commit …*, and only a harness nothing is known of says *not published yet*. The states follow live. **Build & push** then builds from the project
repository: Kaniko clones it at the pushed commit and builds the folder of the harness.

**Build & push** (step ② of the pipeline bar, the Harness menu, the harness frame's context menu, or the command *Build & push harness image* for the selected harness)
builds the saved, valid harness: Kaniko in the namespace `ahornblatt-builds` clones the repository at
the commit of the project and pushes the image named by the harness (its `image`, else the default
from `[harness] registry`). The project folder `build/<name>/` must therefore be generated, committed
and pushed – otherwise the build is refused as *not buildable* with the reason (uncommitted changes,
not pushed, no git repository, a remote a cluster cannot clone). Other refusals: no image to push,
no kubeconfig (with a link to the dialog), and a build of the same harness that still runs. The
starting a build opens the **BUILD** tab of the bottom panel. It shows the source (repository, branch, short
commit, folder), the image and the Job, then Kaniko's log live in the full width of the panel, and at the end
*succeeded*, *failed*, *timed out* or *error* with the reason. The header of the tab also shows the harness's
project: the publish badge, the last commit, the error of a failed publication and the link to the GitHub
dialog. The inspector shows only the status line; *Show build log* (Harness menu, context menu, command) opens the tab.

**Keeping the builder image in the cluster.** Kaniko unpacks the builder image (several GB) for every build, which takes minutes. In the Kubernetes step of the setup, *Keep the builder image in the cluster (Kaniko cache)* (`[harness] kaniko_cache = true` in `ahornblatt.toml`, off by default; `kaniko_cache_size`, default `20Gi`, sets the size) makes the studio create a PersistentVolumeClaim `ahornblatt-kaniko-cache` in `ahornblatt-builds` and run a Kaniko warmer in each build Job that fetches the images of the project's Dockerfile into it once per version; Kaniko then reads them from the claim (`--cache-dir`). It needs a default storage class and the right to create PersistentVolumeClaims in `ahornblatt-builds`. The claim is `ReadWriteOnce`: builds run on the node that holds it. Delete the claim to free the space.

**A build that is slow because cargo recompiles dependencies.** The builder image ships the dependencies pre-built; if the log shows many `Compiling` lines for crates such as `aws-lc-sys`, `libgit2-sys` or `wasmtime`, run the command *Build & push with cache diagnosis* once. It builds as usual but cargo logs, for every unit, why it counts as dirty (`CARGO_LOG=cargo::compiler::fingerprint=info`, passed as a Kaniko build argument; the log is long, so the lines that matter are near the top). Send that log to whoever maintains the builder image. The API takes `{ "diagnose": true }` as the optional body of `POST …/harnesses/{path}:build`.

**The pipeline bar.** Above the BUILD tab, and in the detail of every agent on the KUBERNETES tab (as a row of four cells), a bar shows ① **Generate project** → ② **Build & push** → ③ **Deploy**
for the selected harness (on the BUILD tab; else the one whose build is shown), each with its state underneath: the time,
the short digest, `ready x/y` or the failure. A click starts the step and shows its tab. A step is disabled, with the
reason as tooltip, while the harness has unsaved changes or an error, while a step runs or the project is still
being published, for Deploy until a build succeeded (*build & push first*; once one has, Deploy stays enabled although the latest build failed or a new one runs, and deploys the newest successful build – the button's tooltip and the first line of the deploy log name the image), and, for an agent that is new in the cluster, while no OpenBao token is stored (*store the OpenBao token first* – Deploy prepares the agent with it; then **Deploy again**). For such an agent the bar has a step **⓪ Prepare** in front of Generate (*runs with Deploy*; the tooltip says *Deploy prepares the agent first, or click to prepare it now*; it runs and turns *done* during the deploy). **Click ⓪ Prepare** to prepare just this agent right away, as the setup's Prepare does for one row: the step shows *preparing…* with the last step line, then *prepared*, or *failed* with the reason (click again to retry). Without a stored OpenBao token the click opens the deployment setup at the OpenBao token step; an agent of another project asks the usual *Take over* confirmation first. **Deploy never
starts by itself**, not after a build and not after a save. The same three steps, **Show build log** and **Show
deployment** are in the Harness menu under each harness's name and in the context menu (right click) of a
harness frame's title on the Workspace tab and on the overview.

**The Kubernetes objects after a build.** Kaniko ends a successful push with
`Pushed <repository>@sha256:<digest>`; the studio reads the digest from it and shows
`image <repository>@sha256:…` in the BUILD tab and the inspector. It then writes the objects of the harness
into the project folder as `build/<name>/k8s/` – the image pinned by that digest, the harness's port, `env`,
`replicas`, `resources`, `data_size` and `ingress` – and publishes them like every change of the project
(a commit `Kubernetes objects for <image>@<short digest>`). The folder has one file per object in apply order,
named `<nn>-<kind>-<name>.yaml` (for example `03-deployment-bot.yaml`), and a generated `README.md` (do not edit:
what the folder is, the image and the build it comes from, how to apply it and the one-time preparation).
The BUILD tab and the inspector show "Kubernetes objects: build/<name>/k8s/ (n files)" with a button that opens the
README in the file editor. Secrets are never in these files: the server token and every variable only
*referenced* from OpenBao.

The studio reads the namespace, the agent's configuration and the callers from the cluster of your kubeconfig. If
the agent is **not prepared** there yet (no namespace made by `ahornblatt-k8-ops agent add <name>`) or the cluster
cannot be read, it renders with defaults – namespace = the harness name, the default configuration, an empty
`ahornblatt-callers` – and says so in the README and in the build log; build again after the preparation to render
from the real state. If a setting cannot be rendered, only the README is written, with the reason. If Kaniko's
log has no digest line, no objects are written and the log says why. None of this ever turns a successful build into
a failed one. *Generate project* removes `build/<name>/` including `k8s/`; the next build writes it again. In a
workspace without a project repository the folder is written but not committed – commit it before the next
build, which refuses a project with uncommitted changes.

**Deploy and the KUBERNETES tab.** After a successful build **Deploy** (step ③ of the pipeline bar, the menus and the command *Deploy harness*) applies the same objects as `build/<name>/k8s/` to the
cluster – rendered fresh from the cluster's facts, with exactly the image `<repository>@sha256:<digest>` of the
harness's latest successful build – and opens the **KUBERNETES** tab of the bottom panel. Deploy is enabled only
for a harness with a successful build that has a digest, and while no deploy of it runs. The tab shows the harness,
the image, the namespace and the state; every object with a mark (`+` created, `~` updated, `=` unchanged,
`−` deleted); a live rollout box (ready 1/1, each pod with its phase, restarts and waiting reason such as
`ImagePullBackOff`); and the full log, including the recent Events of the pods, that follows the end like the BUILD
log (*Jump to end*); all of this is the **Last deploy** in the **Activity** tab of the harness's agent (a refused deploy is a banner above the pipeline, with its actions). The tab label has a blue dot while a deploy
runs and a red one after a failed or timed-out last deploy. A deploy ends *succeeded* (the pod is ready and `/health` answers), *failed* (an object was refused, a pod
cannot start – `ImagePullBackOff`, `CrashLoopBackOff` – or `/health` is not ok) or *timed out* (five minutes).

**Call grants (ADR-0128 H13).** When the harness calls other harnesses (`"url": "harness:<name>"` in an `agent_tools` entry), Deploy also admits it at each target, as `ahornblatt-k8-ops agent allow` would, and the **Last deploy** lists one line per target above the log: `granted: …`, `unchanged: …`, `pending: <target> is not prepared yet`, `not granted: <target> belongs to <owner>` (a target of another project is never changed) or `withdrawn: …` (a grant made earlier whose reference is gone). A target that is not prepared yet admits the caller when it is prepared or deployed. A grant that fails is shown in the log and does not fail the deploy.

**The KUBERNETES tab is an overview of the cluster (list and detail).** The header row has **Refresh**, *only this workspace* (just the agents of this project), the cluster's address and when the list was read last. Below it, on the left, a narrow **list** of *every agent in the workspace's cluster* – every namespace that `agent add` made – **plus every harness of this workspace that is not deployed** (shown as *not deployed*): a status dot (green *running*, amber *pending* – not ready yet or its first deploy runs –, red *failing* when a pod crashes, an empty circle *not deployed*, a dashed one *foreign*), the name, the badge *foreign* (another project owns it) or *previous repo*, `ready x/y` and the age. The list has no buttons. **The selection follows the canvas:** the harness selected on the canvas selects its agent in the list, and a click on an entry selects its harness on the canvas (an agent without a harness of this workspace only selects the entry). Under 900 px of panel width the list becomes a select above the detail. The detail uses the whole width; its **Overview** has two columns on a wide panel. The list is read again every 20 seconds while the tab is shown, and with *Refresh*.

The **detail** of the selected agent has, from the top: its name with the **owner chip** (*ours*, *ours, via <repository>*, *owned by <repository>*, *unmarked*, the owner in the tooltip) and the harness path; **exactly one primary button** by state – **Prepare** (the agent is not prepared and Deploy cannot start yet), **Deploy** or **Redeploy**, **Take over** for an agent of another project – and the **…** menu; when nothing is possible the reason is shown as text instead of a disabled button (for example *build & push first*, *a deploy is running*, *This workspace has no harness for this agent.*); **banners** for what matters now (a take over is needed, *OpenBao token missing* with **Open deployment setup**, *builder version mismatch* with the one-click **Use ahornblatt-builder:x.y.z**, a refused deploy with its actions, a pod that is pending or crashing, *Memory limit 256Mi reached - raise resources.memory in the harness* when a container was OOMKilled in the last 24 hours or uses 95 percent of its memory limit, an agent of a previous repository); the **pipeline** ⓪ Prepare (only while needed) → ① Generate → ② Build & push → ③ Deploy of its harness, clickable as on the BUILD tab; and the tabs **Overview** (image, namespace, ready, the ingress link – `https` when it has TLS –, whether the egress NetworkPolicy exists, and the pods with phase, ready, **CPU** and **Memory** (usage / request / limit – `3m / 50m / no limit`, `40Mi / 64Mi / 256Mi` – with a small bar of the usage against the limit, or against the request when there is no limit; yellow from 80 percent, red from 95 percent), restarts and the **last termination** of a container such as `OOMKilled 1 h ago`, the waiting reason such as `CrashLoopBackOff` in red), **Callers**, **Test call**, **Logs** and **Activity**. The chips *traces* and *events* next to the name show what the Deployment has switched on – also for an agent deployed with the CLI. **Activity** holds the deploy log of the harness (the *Last deploy*: objects, rollout, call grants and the log) and opens by itself when a deploy starts; the agent's own pod log is in **Logs**. The **Logs** tab shows the last 500 lines of a pod (a select when there are several), *Follow* streams new lines, *Previous container* shows the log before a restart. A select above the log filters the JSON event lines of an agent deployed with events (`agent logs --events-only`): *all lines*, *events only* or *hide events*; events show as one line with the name and the key fields (path, tool, input or output, tokens), a click shows the whole event. The title of a chip names the collector and whether contents are recorded. The pipeline's Deploy selects the harness's agent and opens **Activity**. The **…** menu has **Check credentials**; the destructive entries (**Undeploy**, **Undeploy and delete data**, **Remove agent**) come last, in red. The actions have distinct meanings: **Undeploy** removes what Deploy made (Deployment, Service, Ingress, configuration file, egress policy) and keeps the identity, the OpenBao role and secrets, the namespace, the callers and the data volume, so Deploy brings the agent back (`ahornblatt-k8-ops agent undeploy`); its confirmation has the checkbox *Also delete the data volume (conversations, checkpoints, memory) - cannot be undone* – ticked, the button reads **Undeploy and delete data** and is red (`--purge-data`), and the result line names the deleted data volume. **Remove agent** is `ahornblatt-k8-ops agent remove`: the namespace with everything in it (also the data volume), the agent's entry in the callers of other agents, its OpenBao role and policy, and with the checkbox *Also delete the agent's secrets in OpenBao* the secrets too; the confirmation lists exactly what goes and what stays (the secrets, and the harness files in this workspace – Prepare makes the agent again). It needs the OpenBao token of the setup (step 4) and is disabled with the reason without one; the same button is in the setup table's Prepare step for a prepared agent. **Check credentials** runs the credentials check as a Job with the agent's own image and shows, per credential source, *ok, read from …* or *failed* with the reason (and a hint for a denied secret) in the detail, above the pipeline; it needs a deployed agent. **Take over** only changes the owner mark of an agent that belongs to another project to this workspace (nothing is removed; it needs a harness of this workspace that defines the agent, otherwise the button is disabled and says so). Undeploy and Remove agent on an agent of another project open the same confirmation with a warning that names the owner. When you change the project repository, the old one is remembered as a *previous repository* of the workspace: its agents show as *ours (previous repository)*, and Deploy and Prepare take them over by themselves (the log says `took over <agent> from <repository> (a previous repository of this workspace)`). Taking an agent over from a repository also makes that repository a previous one, so its other agents follow. For agents left behind by an older move a banner above the list asks once per repository whether to take over all agents your harnesses define. The tab label has a blue dot while a deploy runs and a red one when an agent of this workspace is not ready
or crashes.

**Cancelling.** `CancelTask` (`{ "id": "<task id>" }`) stops the turn like **Stop** in the web chat; what waits for an approval is refused. A task that has ended cannot be cancelled.

**Secrets.** Below *Environment* the Container group has **Secrets (OpenBao)**: the agent's secrets with their key, the variable they are mapped to, the version and the time of the last write – never a value. **Add secret** takes a key, a variable (suggested from the key, `jira-token` → `JIRA_TOKEN`; empty stores the secret without mapping it) and the value in a password field; the value is sent once, the field is cleared and the studio never shows, logs or stores it. **Replace value** writes a new version, **Delete** (after a confirmation) removes all versions and the mapping. It is `ahornblatt-k8-ops secret set --variable`, `list` and `delete` with the OpenBao token stored in the deployment setup (step 4); there is no way to read a value back in the studio (`secret get --reveal` stays in the command line). Variables mapped to secrets also appear in *Environment* as read-only rows *from OpenBao*, so you see the whole environment of the pod. The variable field offers the variables your spec names itself (`${MIRO_TOKEN}` in a header, the names of `command.env`) that no secret is mapped to yet; a variable must be one of ahornblatt's configuration variables or be named by the harness's spec (the studio refuses `<NAME> is used neither by ahornblatt nor by the spec of <harness>: the agent would refuse to start`), and not also a plain entry of *Environment*: the agent refuses to start when a variable from OpenBao is set in its environment as well, so the inspector warns and the studio refuses the save. Saving changes the agent's configuration, not the running pod: a new variable takes effect with the next **Deploy**, exactly as after `secret set --variable`. Without a stored token, with an agent that is not prepared, or with an agent of another project the section says why it is unavailable. Unlike the command line, deleting a secret in the studio also removes the variable mapped to it, so nothing points at a missing secret.

**Callers by hand (F14.38).** The **Callers** tab of an agent shows every entry with its caller, its SPIFFE ID (cut, the whole ID in the tooltip), its user and its
source: *automatic (harness …)* when a deploy granted it for a `harness:` reference (ADR-0128), *manual* when somebody made it
with `ahornblatt-k8-ops agent allow` or here. **Allow a caller** (one compact row below the table) picks one of the cluster's other agents (the caller is always an
agent of the cluster, never a free SPIFFE ID, as with `agent allow --from`) and optionally the user it acts as (`--as`, default the
caller's name); the confirmation says what the caller will be able to do. **Deny** (the small red icon button at the right of an entry) asks "X can no longer call Y;
running calls finish." and then takes the entry out of `ahornblatt-callers` and the caller's namespace out of the NetworkPolicy,
exactly as `agent deny` does. An **automatic** entry has no Deny (its button is disabled, the tooltip says why): the next deploy
of the caller would grant it again, so remove the `harness:` reference from the caller's spec and deploy it – that withdraws the
entry. Allowing an automatic entry by hand turns it into a manual one, which no deploy withdraws. The target must belong to this
project (a previous repository counts); for another owner the confirmation names the owner. The caller may be any agent.

**Access.** Below *Secrets* the **Access** section works with the agent's tokens, with the same OpenBao token and the same rules (an agent that is not prepared or belongs to another project is refused). The *server token* is shown masked with its version and time; **Copy** reads it from OpenBao only on that click and puts it on the clipboard (the studio shows, logs and stores nothing), **Rotate** asks first (callers with the old token break) and writes a new version; the agent uses it after its next restart or deploy (`ahornblatt-k8-ops agent token rotate`). **Users** lists the people who have a token of their own (the ConfigMap `ahornblatt-users`, names only): **Add user** makes a token, shows it **once** in a box with *Copy* (`Cache-Control: no-store`; the cluster keeps only its hash, the studio keeps nothing) and **Remove** (after a confirmation) takes the user away – `agent user add | list | remove` of the command line. A running agent of a release that watches its users file takes the change within seconds; an agent on an older image after its next restart or deploy.

**Test call.** The *Test call* box of the Access section (and the **Test call** tab of an agent on the KUBERNETES tab) runs the deployed agent once: type an input, optionally a user (the run then acts as that user, like `user_id` in the request), press **Run**. The answer appears as markdown while it streams, below it the agent's events as compact lines (a click unfolds one), **Stop** ends the call. The studio opens a port-forward through the Kubernetes API to the agent's newest ready pod and calls `/run/stream` with the agent's server token, which it reads from OpenBao for this call only – the token never reaches the browser and is not kept or logged. It needs the same OpenBao token, an agent of your project that is deployed and ready (`no ready pod` otherwise) and the right to port-forward in the agent's namespace (`pods/portforward` for the kubeconfig's user). If the agent answers `401`, its running token is not the one in OpenBao (it uses a rotated token only after a restart or deploy). **Agents with tool approvals (`approval.tools`).** If the harness's spec lists tools that need an approval (chapter 17, *Tools that need an approval*), the test call talks to the agent over A2A instead of `/run/stream`: the answer streams as text, and when the run reaches such a tool it **pauses** and the box shows a card *The agent waits for your approval* with each pending call – the tool name and its arguments as plain text – an optional *reason* and **Approve** / **Reject**. The decision continues the run (a rejection tells the model why, if you gave a reason); the result then appears in the same box and may pause again at the next call. The same box is on the light agent card. A deploy gives such an agent a checkpoint directory, so the pause is kept in the agent: with a data volume (`data_size`, chapter 13) it also survives a pod restart, without one it is lost with the pod. Limits: this studio decides only a task it started in this test call (after a studio restart or in another browser the card is gone; an A2A client can still decide the task, chapter 17), the *user* field is refused (A2A has no user; use the server token's run or *Run as you*), and the agent's event lines are not shown for such an agent. **Run as you:** after *Settings > Entra sign-in…* a checkbox *Run as <your name>* sends your Entra access token instead of the server token, so the agent exchanges it for a Txn-Token and the run is on your behalf (needs an agent deployed with identity; the sign-in is per studio and kept in memory only; see chapter 14, *Signing in in ahornblatt studio*). **When the call fails**, the box shows the error as `code: message` (for `agent_refused` with the agent's status and the first 500 characters of its answer, which usually explains a 401, 403 or 503), and an answer that is not the studio's own (an HTML page of a proxy) as `HTTP <status> from the studio's proxy (<text>)`. The studio answers these failures with `424`, not `502`, so a proxy such as Cloudflare passes the message through, and the studio writes one log line per failed call (see *Error lines and the request id*).

**Ollama.** A harness whose spec tree uses the Ollama provider needs `OLLAMA_HOST` in its pod, or the agent reaches `localhost:11434` inside the pod. Enter the address of your Ollama server (`http://ollama.ollama.svc:11434`, not localhost) once in *Settings > Deployment setup* (the Kubernetes step, field *ollama host*; it is `[harness] ollama_host` of the workspace's `ahornblatt.toml`, so `ahornblatt-k8-ops` uses it as well). The harness inspector then lists `OLLAMA_HOST` under *Environment* in muted type with the note *default from workspace* – Deploy and the `k8s/` objects set it. *Override* turns the row into an entry of the harness's own `env` (one undo step) with the default as its value to edit; removing that entry returns to the default. If the spec uses Ollama and there is no address at all, the inspector shows *the spec uses Ollama but OLLAMA_HOST is not set for the cluster: the agent would reach localhost inside its pod* with a link to the setup, and the build and deploy logs repeat it as a warning; Deploy is not blocked. The inspector reads the status when the harness is selected, so select it again after changing the spec's provider. *The studio itself uses it too (2026-12-04):* when its own process has no `OLLAMA_HOST` (and, in chat API mode, no `OLLAMA_BASE_URL`), *List models*, test runs, runs and the assistant reach Ollama at the workspace's address; an `OLLAMA_HOST` in the studio's environment wins.

**The name in the cluster and the owner.** Build and Deploy name the agent in the cluster as `agent add` does
([chapter 13](13-setting-up-a-cluster.md#the-agents-name-in-the-cluster-and-its-owner)): the harness's `cluster_name`,
else `[harness] name_prefix` of the workspace's `ahornblatt.toml` and the harness name; the *Cluster name* and *Namespace*
fields of the harness inspector set the first and the namespace. The image and `build/<name>/` keep the harness name.

**Network targets and egress options.** The *Network* group lists what the harness's spec tree reaches, as
`ahornblatt spec egress` derives it (read from the root spec and its local sub-agents, with the workspace's `OLLAMA_HOST`, the
trace collector and OpenBao), in five parts – **Model**, **Tools** (MCP servers, fetch hosts, Jira, git, knowledge), **Tool network grants** (the hosts
that the `network` grants of WASM tools allow – one row per host, with the tool's name in place of the purpose and the pointer of
the `allowed_hosts` entry as its source), **Agents**
(A2A callees) and **Platform** (the cluster's DNS, OpenBao, the collector). Each row shows the address, what it is for, where
the spec names it (hover or the grey line: the JSON pointer, with the spec file for a sub-agent, and the variable that
supplies the address) and what the policy does with it: *allowed*, *port only* (an external host name: all addresses outside
the cluster on that port, because a NetworkPolicy cannot match names), *blocked* (strict), *no rule* (egress is off) or
*not known* (an address that only exists at run time; no rule allows it). The text says: only these targets are reachable
when egress is on; everything else is blocked by a NetworkPolicy. *Egress on* is `egress` of the harness file and *Strict*
is `egress_strict`: with it external host names are blocked and only IP addresses and targets in the cluster stay; the group
warns, listing them, when strict would block targets the spec needs. A change **applies on the next deploy**. The cluster
ranges and the DNS pods the policy uses are shown below the list and set in the deployment setup (**Kubernetes** step: the
fields *cluster ranges*, *dns namespace* and *dns selector*, written to `[harness] egress_cluster_cidr`, `egress_dns_namespace`
and `egress_dns_selector` of `ahornblatt.toml`; empty: the k3s defaults; a typo shows before the save). The list is read from
`GET …/harnesses/{path}/egress` and does not need a cluster.

**Pod resources.** The usage comes from the cluster's metrics server (`metrics.k8s.io`, which k3s ships); the studio's ClusterRole may read it (get and list on `pods` of that group, nothing else). Without a metrics server, or when the studio's service account may not read it, the table shows requests and limits only, with the note *Metrics unavailable* – never an error. Units are millicores (`m`, above 1000m cores) and Mi/Gi. When memory is near its limit or a container was OOMKilled, raise *Memory* in the Resources group of the harness and deploy again.

**Resources, Ingress and egress.** The *CPU* and *Memory* fields take Kubernetes quantities (`500m`, `1`, `512Mi`, `1Gi`; anything else is shown as a problem and nothing is saved); the empty fields show the defaults as placeholders, a given value is request *and* limit, and a change applies with the next deploy. Without *CPU* and *Memory* the pod gets the defaults of an idle agent (requests 50m and
64Mi, memory limit 256Mi, no CPU limit; [chapter 13](13-setting-up-a-cluster.md#running-an-agent)). There is no Ingress
unless the harness has an *Ingress host*: the agent is then reachable inside the cluster only. The checkbox *Egress on
(NetworkPolicy)* (`egress: true`) adds the NetworkPolicy `ahornblatt-egress` to Deploy and to `build/<name>/k8s/`, derived from
the spec tree exactly as `agent deploy --egress` does ([limiting egress](13-setting-up-a-cluster.md#limiting-what-an-agent-may-reach-egress)),
with the studio machine's DNS resolver and the cluster's Services; if the policy cannot be derived (the root spec is missing
or unreadable, a bad `env`), Deploy fails before anything is written and says why, and the `k8s/` folder has only its README.
Deploy writes the annotation `ahornblatt.io/owner` on the agent's namespace – the workspace's project repository and the
harness file's path in the workspace – and refuses an agent that another owner deployed: the KUBERNETES tab shows
*owned_elsewhere* with that owner and a **Take over** button. It asks for confirmation (the owner mark is replaced; identity,
secrets and callers stay) and then deploys again. A workspace without a project repository has no owner: it may deploy to an
unmarked agent, never to a marked one.

Deploy is refused with a message: no cluster set up (the Kubernetes dialog opens), *no successful build with an image
digest yet: build & push first*, or **not prepared** – the agent is new in the cluster (no namespace with its labels, no
configuration or no server token mapping) and no OpenBao token is stored, so the studio cannot prepare it. The tab then
says *<name> is new in the cluster: store the OpenBao token in Settings -> Deployment setup (step OpenBao token)*, has the
button **Open deployment setup** (the dialog opens at that step) and shows `ahornblatt-k8-ops agent add <name>` to copy as
the alternative for a terminal. One deploy of a harness runs at a time.

**Adding an agent to a workspace.** Add the harness, generate, build and press **Deploy** – nothing else is needed. When
the agent is not prepared in the cluster and the OpenBao token is stored (setup step 4), Deploy first does what the setup's
**Prepare** does for this one harness (namespace with its labels and owner, OpenBao role and policy, configuration, server
token mapping, call grants) and shows its steps in the deploy log as `preparing <name>: …` lines, then goes on with the
deploy. A namespace of another project is refused as usual (*Take over*), an agent of a previous repository counts as
yours, and a failing prepare stops the deploy with its reason.

**The last run stays.** The pipeline bar and the BUILD and KUBERNETES tabs always show the last Generate project, Build &
push and Deploy of each harness, also after the studio was restarted or in a new browser session: the studio keeps them
in its own data folder (`history/<workspace id>/` next to `keys.json`, never in the workspace, so nothing reaches git or
the published project) with the log of the build and the events of the deploy (the last 5000 lines). Deploy works after a
restart with the image of the last successful build, even if a later build failed. A build or deploy that was running when
the studio stopped shows as **! interrupted**: the Kaniko Job or the rollout may have continued in the cluster, but the
studio does not follow it any more – build or deploy again to get a result. The history belongs to the harness file's
path (renaming the file starts a new one) and is deleted with the workspace.

### Schedules

A schedule makes a deployed agent run by itself at times of its own. The studio edits the
[`schedules` of the harness file](14-acting-on-behalf-of-people.md#schedules-in-the-harness-file),
which stays the only source of truth: nothing is a schedule that is not written there (or, made with
`ahornblatt-k8-ops schedule add`, listed as made by hand). The Expert mode shows them on the canvas;
the Light mode has them on the agent card and in the chat (below).

- **On the workspace canvas** every schedule is a node of its own inside the frame of its harness,
  with a line to the agent. It says when it runs and whether the cluster has it. It is not part of
  the spec: a schedule starts a run and is no step of one. Drag it where you want it; right-click
  for *Run now* and *Delete*.
- **Create one** with *Add schedule* in the **Schedules** section of the harness inspector (click a
  frame's title). A click on a schedule node, or on a row of that list, opens its form: name, when it
  runs (presets such as *every day* at a time, or a cron expression of your own), time zone, input,
  an optional grant ID and *Suspended*.
- **Save & apply** writes the harness file and changes the cluster at once, without a build; **Delete**
  does the same without the entry. A studio **Deploy** applies the schedules too, after the rollout
  (a failure there is a warning line of the deploy). When applying fails, the entry stays in the file,
  the schedule says *not applied* with the reason, and **Apply to the cluster** tries again.
- **What the list shows:** *applied* or *not applied*, the last run and the last success as the
  CronJob reports them, and the CronJobs of the agent that are no entry of the file (made by hand, or
  no longer listed). The next run is not shown.
- **Run now** starts one run of an applied schedule. It is off while the schedule is not applied or
  the agent is paused.
- **Without a grant a run acts for no person and costs model tokens unattended.** Whoever may edit the
  harness may make the agent run this way. A grant is entered as its ID (`grt_…`, from
  `ahornblatt identity grant create`); the studio does not create grants.
- **Pausing an agent suspends its schedules**, so that no run meets a stopped agent; **Resume** sets
  each one back to what the file says, also if it was changed in the cluster meanwhile.
- **Without a cluster** (no kubeconfig, or not reachable) you can still create and edit schedules:
  they are saved in the harness file, and the form says why they are not applied.

**The definition in both modes.** The expert inspector has a group **Definition** for the agent's spec and the light card a **Definition** section: role, goal, working context, principles, autonomy rules and the result contract as a form, see [chapter 17](17-agent-definitions.md#entering-it-in-ahornblatt-studio). The assistant reads and sets it with `get_definition` and `set_definition` (light mode; every change is asked first).

**Schedules in the Light mode.** The card of the selected agent has a **Schedules** section: each
schedule in words (*every day at 06:00 (Europe/Berlin)*), what it asks, its state in the cluster and
whom it runs for, with *Run now* and *Delete*, and **Add a schedule** (a preset such as every day,
Monday to Friday, every week, every hour or every 15 minutes, the time and time zone, *What should it
ask?*, a name and an optional grant ID). You can also ask the assistant (*every morning at 6, ask the
agent for a report of the open tickets*); it lists, sets, runs and deletes schedules with the tools
`list_schedules`, `set_schedule`, `run_schedule` and `delete_schedule`.

- **Every change and every run is asked first**, on the card and in the chat, and the question says
  what then runs by itself: *the agent is asked ... on its own, without a person watching*, and for
  whom: **without a grant the run acts for nobody** (tools that need a person's rights are refused);
  with a grant it acts *on behalf of the person who created the grant*. The chat's approval also shows
  the estimated cost of a run, where the studio knows one. A schedule saved as *suspended* says that it
  does not run until you turn it on.
- A change takes effect **at once** for a deployed agent, without a build. For an agent that is not
  deployed (or while the cluster is not reachable) the schedule is only saved in the agent's file and
  starts with the deploy; the question says so.
- **Run now** is offered only for a schedule the cluster has, on an agent that is not paused; the
  assistant refuses before it asks otherwise. A name is unique in the cluster, so a name another agent
  uses is refused before you are asked.
- The input is kept in the agent's file, which is versioned: never write a password or key into it.
  The assistant never invents or asks for a grant ID; it passes one only when you give it. The studio
  does not create grants.
- The changes show in the history like any change of the agent's file; the agent then reads
  *Changes not published* although the schedule is already in the cluster (a schedule needs no build).

**The image of the CronJobs.** Each run is a pod of the ahornblatt CLI image. It is the setting
*schedule image* of the deployment setup (step Kubernetes; `[harness] schedule_image`). Without it, a
released studio uses the published image of its own version (`ghcr.io/agentsw0rk/ahornblatt:<version>`);
a development build has none and asks for the setting. The studio gives the CronJobs no pull secret,
so the cluster's nodes have to be able to pull the image.

## The screen

The studio is laid out like a code editor (ADR-0126 decision 16):

- **Header:** the workspace switcher (the name of the open workspace; the menu lists the recently
  opened ones and *All workspaces…*), **Commands** (the command palette), **Validate**, **Save**,
  **Diagram**, **Run** (shows the RUN panel and puts the cursor into its input), **Agent** (connect a
  coding agent, see [below](#drawing-together-with-a-coding-agent)) and **⚙ Settings** with
  *GitHub…*, *Kubernetes…*, *API keys…* and *Run variables…* (each opens its dialog).
- **Menu bar** over the canvas, see [below](#the-menu-bar).
- **Activity bar** at the left edge with three views for the side bar next to it:
  - **Explorer** – the workspace folder as a file tree (see *The files of the workspace*). Specs are
    marked with a flow icon and their name; a click opens a spec on the canvas and any other file
    in the editor.
  - **Palette** – on the overview the resources and the other specs of the workspace, on the flow the
    node kinds. These come from ahornblatt's node catalog, so the palette always shows exactly the kinds
    your version of ahornblatt knows, each with a description and its types (`string → message`); below
    the catalog kinds are the kinds that need the rest of the spec: `subgraph`, `plan`, `goap`,
    `parallel`, `for_each`, `code`.
  - **Search** – file names, spec names and node ids of the whole workspace. A file opens in the
    editor, a spec on the canvas, a node on the flow of its spec, selected.

  The side bar is **collapsed by default**, so only the narrow activity bar shows and the canvas gets
  the full width. A click on an icon opens that view; a click on the active icon, the *Collapse the
  side bar* button in the side bar's header, the *Show the side bar* button at the bottom of the
  activity bar or **Ctrl+B / ⌘B** (command *Toggle the side bar*) collapses or opens it again.
  The studio remembers per browser whether you left it open. Opening a file from the canvas or
  creating one through a command does not force the side bar open.
### The menu bar

Over the canvas of the Workspace tab and of a spec's overview, a menu bar (as in the AgentModler)
adds what the palette adds, without dragging; a click on an entry does what a click on the
palette does (on the Workspace tab: in the spec you last selected – the entries say *Select a spec
first* until you have):

- **+ Agent** – *New spec…* (a dialog: first the kind of agent – **Simple** (`single_run`, the default),
  **Chat** (`chat`), **Tools / ReAct** (`react` with a task list tool), **Graph** (a flow `start` →
  one model node with a typed answer → `finish`, opens on the flow), **Planner** (a `plan` node with a
  critic) or **GOAP** (a `goap` node with two actions) – then the name, a path in the workspace such
  as `agents/support`, `.json` optional; it refuses a name whose file already exists). Every template
  validates and can be run right away. The model is the studio's default – the assistant's
  provider and model (*Settings → Assistant…*) – and `ollama/qwen3.5:9b` while none is set. The last kind, **Worker**,
  writes no spec but `harnesses/<name>.harness.json` (mode `worker`, a starter envelope; the name is a DNS label)
  and opens it in the file editor with the worker panel ([chapter 18](18-worker-agents.md#in-the-studio)). *A2A agent*, and
  every other spec of the workspace as a local sub-agent.
- **+ Tools** – *Tool*, *Tool file*, every built-in tool group (all its tools) and the **Tool packages** of the catalog: one entry per package with its newest version, a line of description and the badges (*signed* / *unsigned*, *blocked by policy* – such an entry is disabled, the reason is its tooltip). Over eight packages the group gets a search field. A click adds the package to the open spec exactly like *Add to spec* in the Tool packages view (the confirmation with the lockfile diff, one undo step); a package the spec already uses shows *in use (version x)* and offers *Update to &lt;newest&gt;* when there is a newer one. The catalog is read when the menu is first opened (the Tool packages view's list is reused). If it is empty or cannot be read, the group says so and links to the Tool packages view. *Other package (by reference)…* adds the empty template for a package outside the catalog.
- **+ Resources** – *MCP server*, *Knowledge (RAG)*, *Long-term memory* and *Skills*.
- **Harness** – *New harness…*, *Generate all* with the result lines of the last run, and every
  harness with its publish state; a click selects the harness for the inspector.

Over the flow the bar has **+ LLM** (LLM requests and model nodes: `llm_*`, `set_model`,
`compress_history`), **+ Tools** (`execute_tool`, `execute_multiple_tools`) and **+ Flow** (all other
kinds of the catalog and the structural ones), which add a node in the middle of the view. The
**Palette** stays in the side bar for dragging a resource or node to a place.

- **Editor area with tabs.** Every spec and file you open gets a tab, so several can be open at once
  – for example `08-coordinator.json` and `add.rs`. A tab with unsaved changes is marked **●**; the
  **×** closes it and asks first if it has unsaved changes. A spec keeps its state in its tab
  (unsaved edits, the view, the selection) while another tab is shown. Each spec tab has the switch
  **Overview / Flow / JSON**:
  - *Overview* and *Flow* are the two levels of the canvas (see above). *Flow* is there only for a
    spec with a graph of its own; a spec with a strategy keeps *Show flow* and *Edit as graph*.
    In the flow `start` and `finish` are always there; subgraphs appear as framed groups below the
    main flow. Drag the background to pan, use the mouse wheel to zoom. **Tidy up**, left of the
    switch, lays out the view anew (see [Layout and Tidy up](#layout-and-tidy-up)).
  - *JSON* is the spec source in Monaco, in sync with the canvas: an edit appears on the canvas a
    moment after you stop typing, and a change on the canvas or in the inspector appears in the text.
    Text that is not valid JSON is marked in the editor and listed in PROBLEMS; the canvas keeps the
    last valid spec until the text parses again. Ctrl+S (Cmd+S) saves.
- **Inspector** on the right, with three tabs for what you selected (with nothing selected, the spec):
  - **Properties** – the form: name, model, system prompt, input and output type and the whole spec
    as JSON for everything the canvas does not draw; for a node its ID and parameters, for an edge its
    condition, for a resource its part of the spec.
  - **Files** – the files the selection refers to, with **Open** or **Create from template**.
  - **JSON** – the selection's JSON, read only, with *Edit in the JSON view*.
- **Bottom panel** with five tabs, most with a count:
  - **RUN** – the run panel: input, transcript, approvals, usage, budget, Stop and chat, and the
    history of the spec's runs (next section). RUN, EVENTS and TOOLS always show the run of the
    spec whose tab is active.
  - **EVENTS** – one line per event of the run: the input (`›`), node starts (`▸ draft`) and
    finishes with their time (`✓ draft 1.1 s`), plan steps (`◆ planner → revise`), tool calls with
    result and time (`⇢ translator ✓ 1.1 s`), the model of each request, approvals, the output and
    the end of the turn and the run. A line of a node selects it on the flow. A change a coding agent
    made to the spec gets a line too (`✎ claude-code · add_node ask (llm_request)`).
  - **PROBLEMS** – the validation of the shown spec. A click on a problem selects its node or edge
    on the flow, or opens the JSON view at the problem's place.
  - **TOOLS** – the tool calls of the run, folded; unfolded they show arguments and result.
  - **BUILD** – the build and push of the selected harness (without a selected harness, the most recent build of the workspace) with its header and the full log. The log follows the end while the build runs; scroll up to stop it and press *Jump to end* to follow again. The tab shows a blue dot while a build runs and a red one when the last build failed or timed out.

  Drag the panel's top edge to resize it (the height is remembered in the browser); the chevron at
  the right – or a click on the active tab – collapses it to its tab row.
- **Status bar** at the bottom: *✓ valid* or the number of problems (a click opens PROBLEMS), the
  workspace's tool policy (`ahornblatt.toml`) and lockfile (`ahornblatt.lock`), whether the model backend
  of the spec's provider is reachable (for example *ollama reachable*, asked through the model
  discovery when the provider changes and then kept for a minute – a click asks again), the run of
  the shown spec and, while runs are going on, a list such as *2 running: 04-decide, 07-chat* – a
  click on a name switches to that spec's tab; while a coding agent is connected,
  *MCP: connected (claude-code)*.

### Command palette

**Ctrl+K** (⌘K on a Mac) or **Commands** in the header opens the command palette over the canvas.
Type a few letters – the list is filtered fuzzily, so `add mcp` finds *Add MCP server to Resources* –,
choose with ↑ and ↓, run with ↵. Commands with *…* show a second list to choose from (*Go to node…*
lists the nodes of the view you see, *Open file…* the files of the workspace); Backspace in an empty
second list goes back. Esc closes the palette; while it is open, the keyboard stays in it.

| Command | Shortcut | What it does |
|---|---|---|
| Add *resource* to *port* (e.g. *Add MCP server to Resources*) | | parks a new resource from its template on the overview, visible and selected |
| List tools of MCP server… | | selects a connected MCP server and lists its tools in the inspector |
| Go to node… | Ctrl+P / ⌘P | scrolls to a node of the overview or the flow and selects it |
| Run with last input | Ctrl+↵ / ⌘↵ | runs the shown spec again with the input of the last run (saving first) |
| Undo | Ctrl+Z / ⌘Z | takes back your last change of the shown spec (see [Undo and redo](#undo-and-redo)) |
| Redo | Ctrl+Shift+Z / ⇧⌘Z, Ctrl+Y | does it again |
| Tidy up | Shift+Alt+F / ⇧⌥F | lays out the shown flow or overview anew (see [Layout and Tidy up](#layout-and-tidy-up)) |
| Save | Ctrl+S / ⌘S | saves the shown spec or file |
| Validate | | validates the spec |
| Switch view: Overview / Flow / JSON | | the switch of the spec tab |
| Open file… / Open workspace… | | opens a file of the workspace / switches the workspace |
| Close the tab | | closes the shown tab (asking if it is unsaved) |
| Toggle the bottom panel, Show EVENTS / PROBLEMS / TOOLS / build log | | the bottom panel |
| Toggle the side bar | Ctrl+B / ⌘B | opens or collapses the side bar (collapsed by default) |
| Show Explorer / Palette / Search | | opens the side bar at that view |
| Toggle the inspector | | the inspector |

Ctrl+P and Ctrl+K also work while the cursor is in a text field; the other shortcuts belong to the
field there (Monaco saves with Ctrl+S itself).

## Running a spec

The **RUN** tab of the bottom panel runs the shown spec in the studio – the same interpreter as `ahornblatt spec
run`, inside the studio process. Type an input and press **Run** (or Enter); *Run with last input*
(Ctrl+↵) repeats the last one:

- **The saved file runs.** With unsaved changes the button says **Save & run** and saves first.
- **The transcript** shows your input, the answer (rendered as markdown; a structured JSON output stays as text; reasoning that a local model leaks into the answer, such as `<think>…</think>`, is folded above it as a collapsed *Reasoning* – display only; for Ollama models the clean way is the model setting `think` (`"think": false`, [chapter 2](02-models.md#temperature-and-thinking-temperature-think))), the tool calls (folded: click to see the
  arguments and the result, cut to 4000 characters) and notes such as a fallback model or
  `say_to_user`. EVENTS lists the run event by event, TOOLS its tool calls. Text appears piece by piece where the spec streams (`llm_request_streaming`); a
  strategy such as `single_run` answers in one piece when it is done.
- **The canvas follows the run:** the node that runs has a glowing frame, nodes that ran get a
  small check mark – in the flow, matched by node id and subgraph; on the overview the agent glows
  while the run lasts. When a run starts and when it ends, the flow is fitted into the view if a node
  (for example `finish`) lies outside it; in between the view stays where you put it, so panning during
  a run is never undone. Only the nodes on the path taken are marked: after a `decide` the branch
  that was not chosen stays dark. The implicit `start` gets its check mark when the graph begins
  and `finish` when the run has its output; a subgraph's own `start` and `finish` are marked the
  same way, and its node in the main flow lights up while it runs.
- **Usage and cost** stand in the panel's header (tokens in and out; the cost when a price table is
  set with `AHORNBLATT_PRICES`).
- **Approvals.** A tool that needs an approval – `run_command` in shell mode with
  `approve_each_call`, building a tool with `self_tools.confirm` – asks in the transcript with
  **Approve** and **Refuse**; the run waits for your answer.
- **Stop** ends the run at once; its tools and MCP servers end with it.
- **Chat.** A spec with the strategy `chat` keeps its conversation: after an answer the panel waits
  for your next message (**Send**) until you stop it; the marks on the canvas are cleared when each
  turn starts, so every turn shows its own path. Other specs answer once; the next input starts a new
  run.
- **A2A edges run locally.** A spec with an A2A edge (`"url": "harness:reviewer"` in `agent_tools`, drawn dashed on the Workspace tab) runs the target harness's root spec as a sub-agent inside the run: the cluster address is not reachable from your machine, and the call needs no mTLS. The transcript starts with a note `reviewer: harness:reviewer runs locally as a sub-agent (reviewer/review.json); deployed it is an A2A call to https://reviewer.reviewer.svc:8443`. The `auth` of the entry is ignored in the run (the note says so); a harness that leads back to the running spec is refused as a cycle. Generate and Deploy still use the cluster address.
- `ask_user` is not available in studio runs yet; the agent is told to answer without asking.

The run uses the workspace as its working directory: relative paths of the spec resolve inside it as
always, tool code is built into `<workspace>/.ahornblatt/tools`, the tool policy is the workspace's
`ahornblatt.toml` and the lockfile the one beside the spec. The tools are exactly those of the spec –
`run_command` only if the spec enables it.

### Budget and limits of a run

Every turn of a run has a budget; the panel's **budget** shows and changes it for the next run:

| Limit | Default | Studio maximum |
|---|---|---|
| steps (node starts, subgraphs included) | 100 | 1000 |
| tokens (input and output of the agent; the spec's lower `limits.max_tokens` wins) | 200000 | 2000000 |
| wall time in seconds (loading and waiting for approvals included) | 300 | 3600 |

A turn beyond its budget ends with an error naming it. At most **two runs** run at the same time; a
third is refused with "at most 2 runs at the same time" until one ends or you stop it (a chat run
waiting for your message does not count).

### Runs belong to their spec

Every spec has its own runs. **RUN**, **EVENTS** and **TOOLS** show the run of the spec whose tab is
active – the one going on, else the last one. A spec that has not run yet shows *No run yet – type an
input below and press Run*; after running `04-tool-loop` and opening `01-hello`, the panel is empty
until `01-hello` runs. The runs are kept by workspace and path, so closing a tab and opening the
spec again finds them again (until the studio page is reloaded; then the history below is read from
the studio's list of recent runs).

- **Runs go on in the background.** Switching tabs does not stop a run or its events. A spec with a
  run going on has a blue dot on its tab, and the status bar lists the running specs (*2 running:
  04-decide, 07-chat*); a click on a name shows that tab and the RUN panel. The limit of two runs at
  the same time is unchanged.
- **Problems on the tab.** A spec with validation errors shows their number as a small red figure
  on its tab; PROBLEMS lists them for the active spec.
- **History.** Under the header of RUN, a collapsed strip *History (3)* shows the shown run
  (`#3 · completed · 1.5 s`); opened, it lists the last runs of the spec in at most four rows above
  the transcript, never over it, and selecting one collapses it again. The list is newest first, e.g. `#3 · completed · 2.1 s · 'Review this draft…'` (number, status, time, start of
  the input). Selecting one shows its transcript, and its events and tools in EVENTS and TOOLS,
  read only; *Show the latest run* (or the next run) goes back. The studio keeps the last 10 runs
  per spec in the browser; the studio server itself lists only its last 20 runs of the whole
  workspace, so older ones may have gone from there.
- **The canvas follows the run shown** for the active spec: node marks and planner steps are those of
  the selected run.

## API keys

**⚙ Settings > API keys…** in the header opens the **API keys**: for OpenAI, Anthropic, Gemini, Bedrock (an API
key, `AWS_BEARER_TOKEN_BEDROCK`) and the OpenAI-compatible providers it shows *set*, *not set* or
*from env*. **Set** stores a key, **Remove** deletes it (a key from the environment stays). Keys are
stored for you on this machine in `~/.config/ahornblatt/studio/keys.json` (mode 0600, folder 0700;
`--config-dir <dir>` or `AHORNBLATT_STUDIO_CONFIG_DIR` for another folder) and never shown again – not
in the editor and not by the API. Runs and the model lists use them in front of the environment;
they never enter the environment of the studio process. Ollama needs no key.

## Run variables

**⚙ Settings > Run variables…** holds the values your studio runs read as their environment – for example the token
behind a header written as `Bearer ${DOCS_TOKEN}`. They belong to the open workspace and apply to every run you start
in the studio: the RUN panel, the tests of the light mode and the runs of the assistant, with or without a harness. The
dialog lists the names that are set (never the values) with **Replace** and **Remove**, and a row to set a new one:
the value goes into a password field, is sent once and is never shown again. The studio stores them in its data
folder next to `keys.json` (`run-variables/<workspace id>.json`, mode 0600), never in the workspace folder, so they
do not reach git. A value an agent echoes back is shown as `***`.

When a run cannot start because a `${NAME}` is not set, the error says so and the RUN panel and the test card of the
light chat show **Set for studio runs**: it opens the dialog with the name filled in. The credentials of a tool's
network access show two states per variable, *studio runs: set/missing* (with **Set**) and, for a spec that has a
harness, *cluster (OpenBao): set/missing* (with **Set secret**).

**Run variables are not cluster secrets.** An agent in the cluster reads its secrets from OpenBao (see *Secrets* in
the harness inspector); studio runs never read OpenBao. When you want the cluster to have the same values, press
**Use studio run variables as cluster secrets** in the harness's *Secrets* section or in the credentials: after a
confirmation that lists the names, the studio writes the variables the spec needs that are set as run variables and
not mapped in OpenBao yet. The values are copied by the studio's backend and never go to the browser. It is never done
automatically.

## Models and MCP tools

In the inspector of the spec, **model.provider** is a list and **model.id** a text field with
suggestions: focusing it, or **List models**, asks the provider – Ollama for the models it has
installed (`/api/tags` at `OLLAMA_HOST`), OpenAI and the OpenAI-compatible providers, Anthropic and
Gemini with their key; without a key, and for Bedrock, a short built-in list. You can still type
any id. When the provider cannot be reached the inspector says so, e.g. "Ollama not reachable at
http://localhost:11434".

An MCP server on the overview has **List tools** in its inspector: the studio connects to the
server as the entry stands (a stdio server is started for this and ends again, 20 seconds at most)
and lists every tool it offers. Tick the ones the agent should use; they go into the entry's
`tools`.

## The files of the workspace

The folder of the open workspace is the studio's file system: everything a spec refers to – tool code
(`code_file`, `tool_files`, `tools_dir`), the code of `code` nodes, `on_code` conditions and
transformations, skills, knowledge documents – lies in it next to the specs, and the studio shows
and edits it there.

- **The tree** shows every file and folder of the workspace except hidden ones (`.git`,
  `.ahornblatt`), `node_modules` and `target`, and without the layout files (`*.layout.json`), which
  belong to their spec. The studio's internal files are hidden as well: the generated harness
  projects (`build/`), the `harnesses/` folder, every `*.harness.json`, `ahornblatt.toml` and
  `ahornblatt.lock`. The eye icon next to *Reload* (or the command *Toggle internal files*) shows them,
  dimmed, and hides them again; the choice is remembered in the browser. Internal files still open
  from elsewhere (for example *Open README* of a build). Icons tell specs, tool code, skills and knowledge apart; files a spec refers to get the role of the reference (a knowledge source and the
  documents in it, a skill folder).
- **Worker harnesses** (`mode: "worker"`) are listed in the Harness menu and open in the file editor, not on the canvas: they have no spec, so *Generate*, *Build & push* and *Release* refuse them (`worker_has_no_project`) and nothing is published for them. The light shell lists no workers and has no worker creation. See [chapter 18](18-worker-agents.md#in-the-studio). A caller's `agent_tools` entry with `worker_spec` is drawn on the Workspace canvas as a dashed edge to a worker node and listed in the *Files* tab as the task spec for that worker; renaming or deleting the task spec file or the worker harness reports the entries that used it ([chapter 18](18-worker-agents.md#in-the-studio)).
- **New spec, new file, new folder** – the three buttons above the tree; the new entry goes into the
  selected folder (or beside the selected file). A name under *New spec* gets a simple agent (the *Simple*
  template of the dialog above). All three refuse a name that is already a
  file or folder (or that leaves the workspace) and show the reason under the input, so an existing
  file is never replaced.
- **Rename** and **Delete** appear when you point at an entry. A spec's layout file is renamed and
  deleted with it; a folder is deleted with everything in it after you confirm.
- **The editor** is Monaco, with syntax highlighting for Rust, Markdown and JSON (and plain text for
  the rest). Each file opens in a tab of its own beside the specs. Ctrl+S (Cmd+S) saves; ● in the tab and "unsaved" mark changes not saved yet. After a
  save the studio validates the open spec again, so a fixed tool file clears its problem at once.
- **From the inspector's Files tab:** a selected tool, tool file, skill, knowledge, a `code` node or an edge with
  code lists its files. **Open** opens a file in the editor (a folder in the tree). A file that does
  not exist is marked *missing* and offers **Create from template**; with nothing selected, the
  tab lists all files of the spec.
- **From PROBLEMS:** a problem about a missing file (for example
  `/tools/0/code_file: …/add.rs: No such file or directory`) offers the same **Create from
  template**.

The templates fit the place the file is for:

| Reference | Template |
|---|---|
| `code_file` of a tool (also in a tool file) | the body of `fn tool(args)`: one variable per declared argument, read with the right accessor (`as_str`, `as_f64`, `as_i64`, `as_bool`; required arguments with an error if missing), and an answer that shows them |
| `code_file` of a `code` node | the body of `fn run(input: In) -> Result<Out, String>` that returns a value of the output type |
| `code_file` of `on_code` | the body of `fn check(value: &In) -> bool`, returning `true` |
| `code_file` of a `transform` | the body of `fn transform(value: In) -> Out` |
| a skill folder (`skills[].dir`) | `<folder>/<name>/SKILL.md` with `name` and `description` (the first of `names`, else `new-skill`) |
| a knowledge source | a Markdown document (the source itself, or `notes.md` in a source folder) |

Each template validates and builds as it is, so the spec is valid right after; then replace the
`TODO` with what the code should do.

## Tool packages

The activity bar icon **Tool packages** (the package icon below Search) lists the tool packages of the workspace's registry – the registry of the [deployment setup](#deployment-setup-and-the-workspace-configuration). The list is the **tool catalog** of that registry ([chapter 15](15-the-tool-catalog.md), `<registry>/ahornblatt-catalog:latest`); other images of the registry (agents, harnesses, the builder image) are never shown. The catalog is read when you open the view and kept for a minute; the refresh button reads it again.

- **List:** per package its newest version, one line of description and badges – *signed*, *unsigned* (with a warning icon: unsigned packages are visible, but nobody vouches for them) and *blocked* when the workspace's tool policy (`ahornblatt.toml`, [chapter 3](03-tools.md)) does not allow the newest version. The search box looks in names, descriptions and tool names; the filters keep the signed packages and those the policy allows. The verdict is worked out from the policy each time the catalog is read, never stored.
- **Detail:** a click opens the package as a tab. It has a version selector, the verdict of the policy with its reason, the signature, the tools with the arguments of their JSON schema, the limits and capabilities of each tool, the metadata (source, revision, licence, authors, tool ABI, build date, size, pinned reference) and **Used in**: the specs of the workspace that import the package, with the version the lockfile pins for them.
- **Add to spec** adds the package to the open spec's `tool_packages` (**Add only this tool** imports one tool with `tools`); **Update to <version>** in *Used in* switches a spec to another version. Before anything changes a confirmation shows the **lockfile diff** – the studio asks the backend to pull the package through the tool policy and to say what `ahornblatt.lock` would get (`+` added, `~` from → to, `-` removed). A package the policy refuses (`require_signatures`, `allowed_registries`) cannot be added and the reason is shown. On *Confirm* the lockfile is written at once and the spec's `tool_packages` change as one undo step; the spec is unsaved until you save it, so save it to keep both together.
- **Network access:** a package whose tools declare network access ([chapter 15](15-the-tool-catalog.md#tools-that-call-the-network)) has a *network* badge in the list and a *Network* row (hosts, credentials, methods) in the detail of each such tool. *Add to spec* then inserts a **grant** into the `tool_packages` entry – the declared hosts and methods and, when the package's manifest gives a header template, the header placeholders such as `Authorization: Bearer ${MIRO_TOKEN}` – and the confirmation lists the hosts and credentials the package wants and tells you to set the credential variables in the **Secrets** section of the harness. Without a header template the grant has no headers: add the ones that use the credentials yourself (a package whose credentials no header uses is refused with a message that says so).
- **Drag:** a package of the list dropped on the canvas of a spec, or a tool of the detail dropped on the **tab** of a spec, adds it without the confirmation (the detail replaces the canvas, so the tab is the target); a dragged tool imports only that tool. A package that wants network access is the exception: the confirmation opens, so the grant is never added unseen.
- **Empty and error states:** without a registry the view offers the registry step of the setup; a registry that cannot be reached or refuses the credentials is explained with *Registry settings* and *Try again*; an empty catalog says how to fill it (`ahornblatt-tools push` adds a package to the catalog, or **Sync catalog** reads the registry).

### Managing the catalog (stage 2)

The header of the catalog in the view and the *Policy* section below the list manage the catalog with the registry's stored credentials (the registry token of the deployment setup, with write access; without a stored token the buttons are disabled and say why, and a registry that refuses the write answers *the stored token has no write access*).

- **Sync catalog** rebuilds the index from the registry like `ahornblatt-tools catalog sync`: every tag of every repository the registry lists that holds a tool package becomes an entry, images that are no tool packages are skipped. It creates the index when there is none, so an empty catalog becomes a list after the first sync. A line says what happened: `Synced: 2 added, 0 updated, 1 removed (5 entries from 3 repositories)`, then whether the index was signed by the tool signing key or written unsigned and why (no key in OpenBao, no OpenBao token). The button is also in the empty state.
- **Remove from catalog** is in the **…** menu next to the version in the detail tab. The confirmation says that the image stays in the registry (the studio never deletes images) and that specs whose lockfile pins the version keep working, and names the specs that use it (*Used in*). A later Sync adds the version again.
- **Index signature:** the header shows `index signed by <fingerprint>: valid`, `unsigned`, `invalid` or *signed, not checked* (no trusted key). **Re-sign index** signs the index as it is with the tool signing key (it is not rewritten); it is disabled with the reason while there is no key.
- **Policy** shows and edits the workspace tool policy in `ahornblatt.toml` ([chapter 3](03-tools.md)): the checkbox **Require signatures**, the **trusted keys** (`oci_keys`; each with its fingerprint, **Remove** after a confirmation) and a box to **paste a public key** (PEM) and *Trust this key*. The studio writes the key to `keys/<fingerprint>.pub` next to `ahornblatt.toml` and names it in `oci_keys`; comments and the other tables of the file stay. An invalid key is refused, and so is a policy that would be invalid – you cannot require signatures without a trusted key, nor remove the last key while signatures are required. The allowed registries, git hosts and git signers are shown only.

### Making your own packages (stage 3)

The section **Local packages** at the top of the Tool packages view lists the packages you make in this workspace. They are plain folders **tools/&lt;name&gt;/** of the workspace: you edit them in the editor like any file, the assistant sees them, and they are **committed to the project repository** with your specs (the repository `build/` is a clone of – every change of a package is one commit `tools: <name> added|updated|removed`, pushed after the quiet time, and the build output `target/`, `dist/`, `Cargo.lock` and key files never are). Without a project repository the packages stay in the workspace.

- **New tool package** asks for the name (a-z, 0-9, `-`, `_`), a description, the licence and the authors, scaffolds `tools/<name>/` like `ahornblatt-tools new` – `ahornblatt-tools.json`, an example tool in `src/hello.rs`, its test crate and a README, but no GitHub Actions workflow – and opens the manifest and the example tool in the editor. A name that exists already is refused and nothing is written.
- **Build & Test** validates the manifest (limits, no capabilities under tool ABI v1), checks the tool code, builds every tool to WASM with the same isolated build the runs use and then runs `cargo test --offline` of the package's test crate. The output shows below the list: one line per tool, and **per tool the compiler's errors** with their place in `src/<tool>.rs` (click one to open the file). **Warnings** of a tool that do not stop the build – for example *declares `network` but its module does
not import ahornblatt::http_request* – show in amber under the errors and as `warning:` lines in the output. One tool that does not compile does not hide the others. The tests run natively in the studio's container with an own target folder (`.ahornblatt/tool-tests`); if they cannot run – switched off, no cargo there, or the test crate's dependencies are not available offline – the line says **tests skipped** and why, and the build and the validation stand alone. The answer appears when the build is done; it is not streamed while it runs. The list shows the result as *built*, *build failed* or *not built* (since the studio started).
- **Publish…** asks for the version (prefilled from the manifest; another one is written into `ahornblatt-tools.json` so manifest, tag and catalog agree) and a confirmation. The package is mirrored into the project repository first, packed (the metadata of the manifest, the repository's address and commit as source and revision), **signed with the tool signing key of OpenBao** when there is one, pushed to `<registry>/tools/<name>:<version>` with the registry credentials of the deployment setup, and added to the catalog, whose index is signed again. Afterwards the package appears in the catalog list. Rules: **without a signing key the package is pushed unsigned only if the workspace's tool policy does not require signatures** – otherwise publishing is refused and points to the setup step *Tool signing key*; **a version that exists in the registry with other content is refused** (bump the version), the same content is not pushed twice; a read-only registry token is refused with that reason. The private key is read into memory for the signing and never shown.
- **Make a package from these tools** (the button appears while a spec with `tool_files` or a `tools_dir` is open; [chapter 3](03-tools.md)) copies the tools of those files into a new package `tools/<spec name>-tools/`: a manifest entry per tool with its description and arguments, the code in `src/<tool>.rs`. **The original files are not changed.** After you built and published the package, the row offers **Switch <spec>**: a second confirmation with the lockfile diff replaces those `tool_files` (and the `tools_dir`) of the spec by a `tool_packages` entry, as one undo step; other tool files stay. You keep or delete the old files yourself.

### Git catalogs and studio-wide keys

Below the registry's catalogs the view has the section **Git catalogs**: repositories with one folder per package (`<package>/ahornblatt-tools.json`) and the tags `<package>-vX.Y.Z`. A new workspace starts with the public package repository `https://github.com/agentsw0rk/ahornblatt-tool-packages`; you can add other repositories, **Remove** one (also the default) and go **Back to the default**. The list shows each package at its newest tag with description, tools, the network each tool declares, whether it can be configured, and the signature of the tag (*tag signed*, *tag not signed* with a warning, or *not checked* while no git signer is trusted). A private repository on GitHub is read with the studio's GitHub token (Settings > GitHub…), which is offered to the GitHub host only.

- **Add to spec** adds the package to the open spec: `git`, `path`, `tag`, `tools`, a grant for every tool that declares hosts (with one declared credential the header `Authorization: Bearer ${CREDENTIAL}`; set the variable in the Secrets of the harness) and an empty `config` filled from the package's schema. The same confirmation with the lockfile diff as for registry packages follows, and one undo step.
- **Version X available:** a git entry whose catalog has a newer tag shows this hint in the view and in the inspector of the spec. **Update** changes only the `tag` (one undo step); `ahornblatt.lock` follows the next time the spec is resolved.
- **Copy to workspace** copies each package at its newest tag read-only to `.ahornblatt-studio/tool-packages/<repository>/`, so the explorer, the search and the assistant can read the code. The studio never writes there; changes go to the package repository by pull request. The folder is added to the workspace's `.gitignore`.
- **Trusted keys:** Settings > Trusted keys… keeps **studio-wide** public keys – SSH keys for the tags of git packages (the owner's key that signs the package repository) and cosign keys for registry packages. Every workspace's tool policy inherits them: a workspace may add keys, but an inherited key stays (the policy shows each key as *studio* or *workspace*). Only public keys are accepted; a private key is refused. Tags are signed where they are made (`git tag -s`).

## Drawing a flow

1. Drag `llm_request` from the palette onto the canvas (or click it).
2. Drag from the output of `start` (the dot on its right edge) to the input of the new node (the
   dot on its left edge), then from its output to `finish`.
3. The edge to `finish` gets the condition `on_assistant_message` by itself: the studio picks the
   condition that turns the source's type (`message`) into the target's (`string`). An edge to
   `execute_tool` gets `on_tool_call`, one to `execute_multiple_tools` `on_multiple_tool_calls`,
   edges leaving a `decide` node `on_decision`.
4. Select a node to change its ID or its parameters (as JSON; the parameter schema is shown below).
   Select an edge to change its condition, the condition's parameters or a transformation.
5. To delete an edge, click it and press Delete, or right-click it and choose *Delete edge*; nodes
   the same way.
6. Save with **Save** or Ctrl+S (Cmd+S).

The result is the same spec you would write by hand, for example the tool loop of
[chapter 4](04-flows.md).

## Spec fields in the inspector

The fields below have forms in the inspector, so you do not edit them as JSON. Each is a collapsible
group that opens by itself when it holds a value or a message. An empty field removes the key from
the spec (no default value is written); a value that breaks the documented range (the reference
names it) is refused with the reason under the field and the spec stays as it was. The validator's
messages show under the field they belong to (by their JSON pointer). A form edit is one undo step
per field, like the other fields of the inspector, and the JSON view and the canvas follow it.

| Group | Where | Fields |
|---|---|---|
| **Model parameters** | the agent (below *model.id*); the model of an `llm_moderate` node | `temperature` (0 to 2, empty = the provider's default); `think` (unset, true, false; offered for `ollama`); **fallbacks**, the ordered list of models asked one after another when a request fails: provider, id, `temperature` and `think` per entry, with add, remove and move up or down |
| **Limits** | the agent | `max_steps` (whole number from 1, default 50), `max_tool_calls` (from 0), `max_prompt_tokens` (from 1), `max_tokens` (from 1), `max_cost` (more than 0); empty = unlimited, for steps 50 |
| **Moderation** | the agent with the `single_run` strategy: `moderate`; a node `llm_moderate`: its model (**Moderation model**, *(inherit)* uses the agent's model) | the checkbox sets `strategy.params.moderate`, off removes the key |
| **Network access** | a `tools` entry with code, a tool file, every tool of a `tool_packages` entry that declares network access, and `self_tools` | the grant, see below |
| **Workload identity (SPIFFE)** | an MCP server or remote agent resource with a `url` (not a `command` server, a local agent or a `harness:` call) | `auth.spiffe`: `mode` (mtls, jwt), the server identity – one of `id`, `ids`, `trust_domain`, `id_path` (choosing another kind removes the old one) – and `audience` (shown with jwt) |

### Network access of tools

The **Network access** group (ADR-0135 stage 3, F13.16) edits the network grant of a tool: `tools[].network` for a tool with
code, the `network` of a tool file (written into that file at once, not part of the undo history), one group per tool of a
`tool_packages` entry that declares network access (`tool_packages[].network.<tool>`), and `self_tools.network`, which is
off unless you switch it on ([chapter 10](10-self-made-tools.md)). It writes through the same edit path as the other forms,
so it is one undo step per field and the JSON view and the validation follow.

- **Allow network** switches the grant on (a grant without hosts stays invalid until you add one) or removes it.
- **Allowed hosts**: exact host, IP address or `*.domain`; a URL, port or path, or a wildcard that is not `*.domain`, is
  refused with the reason. Removing a host also removes its headers and plain-http entries.
- **Headers per host**: name and value template per host (`Authorization: Bearer ${MIRO_TOKEN}`). The buttons **Bearer token**
  (one variable name) and **Basic auth** (two variable names) fill the value with `Bearer ${VAR}` or
  `${basic:EMAIL_VAR:TOKEN_VAR}`. Headers the HTTP client sets itself (`Host`, `Content-Length`, `Proxy-*` …) are refused. A secret
  value is never typed here: only the variable's name.
- **Methods**: one checkbox per method; all six checked writes no `methods` key.
- **Plain http**: `host` or `host:port` per line, only for hosts allowed above; the group shows a warning while the list is
  not empty.
- **Response size** and **Request time** show the defaults (1048576 bytes, 30000 ms) as placeholders; empty removes the key.
- The validator's messages show under the field they belong to. When the workspace tool policy
  (`allowed_network_hosts`) refuses a host, its message shows on the group as *Workspace policy: …*.
- **Package tools** show *The package declares: hosts …, credentials …* next to the grant, with **Use declaration**, which
  fills the grant with the declared hosts, methods, plain-http hosts and header template (the same grant *Add to spec* inserts).
- **Credentials**: every variable the headers use is listed with its status from the secrets of the harness whose root spec
  this is: *set in OpenBao* or *missing* (a warning on the group while one is missing). **Set secret** (or **Replace**) takes the
  value in a password field and stores it like the harness's *Secrets* section does (key derived from the variable name, mapped
  to the variable; the value is sent once and never shown again). Without a harness or without an OpenBao token the status is
  *unknown* and the reason is shown; the variable then comes from the environment of the run.

`tool_access` (ADR-0127, F14.28) has no form: the spec format has no such section yet, so the
studio offers nothing to edit.

## Validation at the node

The studio validates the spec after every change, with the same rules as `ahornblatt spec validate`.
A node with an error gets a red border and a count, a node with a warning a yellow one, an edge
with an error turns red. PROBLEMS in the bottom panel shows every problem with its JSON pointer; a
click selects the node or edge on the flow, or opens the JSON view at the pointer; the status bar
counts them. On the overview a problem marks the resource it belongs to (an MCP server, a tool …) or, for the model, the prompt or the strategy, the agent node.

**Diagram** shows the flow as Mermaid text, as `ahornblatt spec graph` prints it, to copy into a
document.

## Drawing together with a coding agent

The studio is also an MCP server: a coding agent – Claude Code, or any other MCP client – reads and
changes the specs of the open workspace, and you see every change on the canvas the moment it is
made. You draw, the agent draws, nobody reloads anything.

### Connecting Claude Code

Click **Agent** in the header (or run *Connect a coding agent…* from the command palette). The
dialog shows

- the ready command for Claude Code, e.g.

  ```bash
  claude mcp add --transport http ahornblatt-studio http://127.0.0.1:8090/mcp --header "Authorization: Bearer <token>"
  ```

  with **Copy** – run it in the project where you use Claude Code;
- the URL of the endpoint (`/mcp` on the studio's address) and the **token**, hidden until you
  click **Show**, with **Copy**;
- a note for other MCP clients: Streamable HTTP at that URL with the header
  `Authorization: Bearer <token>`.

The token is made anew at every start of the studio, and only the studio shows it; a request without
it gets `401`. Started with `--mcp-token <token>` (or `AHORNBLATT_STUDIO_MCP_TOKEN`), the studio keeps
that token, so you do not have to add the server again after a restart.

While an agent is connected, the status bar says **MCP: connected (claude-code)**.

### The studio's own assistant over MCP

The assistant of the studio is moving into an agent of its own that uses these same tools over `/mcp`
(ADR-0147). The first step is in place: `/mcp` knows the **assistant's identity** and offers it,
and only it, the tools that belong to the assistant's chat: proposing a tool package for publishing and,
in light mode, `create_agent`, `ask_choice`, `request_secret`, `run_test`, `deploy` and `rollback`. A
coding agent with the MCP token sees exactly the tools described below, nothing else.

The assistant's calls carry the id of the chat turn they belong to in `params._meta`
(`ahornblatt.io/turn`). The studio asks for approvals, shows the secure field of `request_secret` and
puts the cards in **that turn's chat**; the call waits until you decide, and stopping the turn ends it with
the refusal. A call without a turn, or for a turn that is unknown or has ended, is refused.

How the assistant proves who it is:

- **Without a cluster:** `--assistant-token <token>` (or `AHORNBLATT_STUDIO_ASSISTANT_TOKEN`) as the bearer
  token of the local assistant process, accepted only from a connection on the same machine. Without it
  the studio makes a random token per start and prints it once at the start (only when it listens on a
  loopback address).
- **In the cluster:** `--assistant-spiffe-id <id>` (or `AHORNBLATT_STUDIO_ASSISTANT_SPIFFE_ID`), the SPIFFE
  ID of the assistant agent, as authenticated by the mTLS connection. Whoever holds this ID may
  start the assistant's requests, so nobody else may run workloads in the agent's namespace. Even then
  every change still waits for your card.

### Running the assistant as an agent (local)

The chat is answered by the **assistant agent** (ADR-0147): an ordinary ahornblatt agent that answers over A2A and calls the studio's tools over `/mcp`. On its first start with a root folder the studio makes the workspace **ahornblatt-assistant** with the agent's spec (`assistant.json`: the studio's instruction as its prompt, the studio's assistant model as its model with the other models of that provider as `model.allowed`, all the studio's tools as an MCP server with a 30 minute `timeout`) and a harness. The workspace is yours from then on: the studio never overwrites it (it keeps the template version it was made from), and the assistant's own tools may only read it – changes go through expert mode.

```bash
# 1. the studio; the token is shown once at the start, or name it yourself
AHORNBLATT_STUDIO_ASSISTANT_TOKEN=local-secret \
  ahornblatt-studio serve --assistant-url http://127.0.0.1:8080
# 2. the agent, from the workspace the studio made (the model key as for any agent)
cd ~/ahornblatt-studio/workspaces/ahornblatt-assistant
AHORNBLATT_STUDIO_URL=http://127.0.0.1:8090/mcp \
  AHORNBLATT_ASSISTANT_TOKEN=local-secret AHORNBLATT_SERVER_TOKEN=local-secret \
  ahornblatt spec serve assistant.json --addr 127.0.0.1:8080
```

One token serves both directions: the agent sends it to `/mcp` (header of the MCP entry) and the studio sends it to the agent's A2A port. The studio must be running first (the agent lists its tools at start); the studio's address is not written into the spec: `mcp_servers.studio.url` is `${AHORNBLATT_STUDIO_URL}`, the studio's `/mcp` address (the studio prints it at its start; in the cluster the deploy sets it), and the agent lists the studio's tools afresh on every turn, so a new studio tool needs no new agent. The model (`model`) is the studio's assistant default when the workspace was made; edit it in the workspace. The URL can also be set in *Settings → Assistant… → Agent URL*; `--assistant-url` / `AHORNBLATT_STUDIO_ASSISTANT_URL` wins and shows read-only there. Without a URL the chat says that no assistant agent is configured, shows this command and points to expert mode, which works without it. The studio keeps the model keys and the provider and model choice: preview runs need them, and the choice you make in the chat is sent to the agent.

Each message goes to the agent with its history and the turn's context (palette, schema, workspace, the open spec) in the text and, as `ahornblatt.io/…` metadata, the turn id, workspace, mode, spec, harness and the model you chose. The agent's text streams into the chat; approvals, the secure field and cards come over the MCP path of the turn, and the turn stays running while the agent works. If the agent cannot be reached the chat says *the assistant at <url> is not reachable* and points to expert mode.

The model you choose in the chat travels as `ahornblatt.io/model`; the agent runs it when it is the spec's model or one of `model.allowed` (chapter 2), otherwise the turn fails naming the allowed models. A workspace made before this change keeps its old spec (fixed model and tool list, the studio address in the file). When the studio's template is newer than the one the workspace was made from, the chat shows **New template available** with a diff of `assistant.json` and the harness and a button *Use the new template*, which asks first; the workspace stays yours until you confirm. The agent's tool calls show as activity lines in the chat.

### The assistant in the cluster: how the studio and the agent trust each other

In the cluster there is no shared token; the studio and the assistant agent authenticate each other with their SPIFFE identities (mutual TLS), in both directions. This needs the studio's workload identity (`SPIFFE_ENDPOINT_SOCKET`, see chapter 14) and two settings that say who the assistant is and where it is:

- `--assistant-spiffe-id <id>` (`AHORNBLATT_STUDIO_ASSISTANT_SPIFFE_ID`): the assistant agent's SPIFFE ID, `spiffe://<trust domain>/ns/<namespace>/sa/<service account>`.
- `--assistant-url <url>` (`AHORNBLATT_STUDIO_ASSISTANT_URL`): the agent's A2A address on its **mTLS port**, `https://<service>.<namespace>.svc:8443`.

**Agent to studio.** With a workload identity and an assistant ID the studio serves `/mcp` – and nothing else – a second time on the **mTLS port** `--mtls-addr` (`AHORNBLATT_STUDIO_MTLS_ADDR`, default `0.0.0.0:8443`). The certificate of the connection is the caller: the assistant's ID is the assistant (its tools, the approvals in the chat of its turn), every other certificate is refused with `403` – even one that sends the MCP token. A plain http connection to that port does not get through. The UI, the API and the coding agents' port are unchanged. The agent's MCP entry carries the studio's side of it: the address `AHORNBLATT_STUDIO_URL` is `https://<studio service>.<namespace>.svc:8443/mcp`, and the entry has `auth.spiffe` with the studio's SPIFFE ID, so the agent talks to nothing else.

**Studio to agent.** When the assistant URL is `https://` and the studio has a workload identity, the studio calls the agent with its certificate and checks that the agent's ID is the configured assistant ID; no token is sent. With `http://` (locally) nothing changes: the token as before.

**One template, two variants.** `auth.spiffe` and an `Authorization` header exclude each other in a spec, so the MCP entry has one or the other, chosen when the studio makes the workspace **ahornblatt-assistant**: a studio with a workload identity writes `"auth": { "spiffe": { "id": "<the studio's own SPIFFE ID>" } }`, any other studio writes the token header of the local variant. The address stays the variable `${AHORNBLATT_STUDIO_URL}` in both. A workspace that exists is never rewritten: if you move the studio to another namespace, change the `id` in `assistant.json` by hand.

**The agent accepts only the studio.** The agent's mTLS port admits the callers of its `ahornblatt-callers` ConfigMap (`callers.json`, mounted for `AHORNBLATT_SPIFFE_USERS`) and nobody else; for the assistant it must hold exactly the studio:

```json
{ "spiffe://<trust domain>/ns/<studio namespace>/sa/ahornblatt-studio": "studio" }
```

Its NetworkPolicy `ahornblatt-mtls-callers` admits the studio's namespace on the mTLS port. Why it matters: the turn id travels in the message metadata, and any caller of the agent could invent one. `ahornblatt-k8-ops agent allow <agent> --from <agent>` takes an agent as the caller, not the studio, so until the deploy of the assistant does this itself (a later part of ADR-0147) write the entry and the policy by hand. Keep the agent's plain port closed: its `AHORNBLATT_SERVER_TOKEN` must stay a secret nobody uses.

### Deploying your own assistant

You do not need this to chat. To change the assistant itself (prompt, model, tools), work in the workspace
`ahornblatt-assistant` in expert mode: it needs your own private project repository and the deployment setup, like
any workspace you build. Then *Build & push* and *Deploy* the harness `assistant.harness.json`.

Deploy does **not** make a new agent there. The studio asks first and names both images; after you confirm it changes
only the container image of the running Deployment `ahornblatt-assistant` in its own namespace and marks it
(`ahornblatt.io/assistant-image-source: workspace`). Callers, network policies, secrets, environment and service
account stay as they are. Know before you confirm:

- The assistant's pod holds your model keys: the new image gets them.
- Egress rules and model keys are not adapted to your spec. A spec with another provider needs its key
  (`studio secret set`) and its egress set up separately; the confirmation warns when the key is missing.
- The built spec must call the studio with the workload identity: `mcp_servers.studio` with url
  `${AHORNBLATT_STUDIO_URL}` and `auth.spiffe` naming this studio (the template of a studio in the cluster has it).
  A workspace made without an identity has a token header instead: change it, then build again.
- The cluster must be able to pull the image. The assistant's pod has the pull secret of `studio deploy
  --pull-secret`; an image it cannot pull shows in the deploy log, and the previous assistant keeps serving.
- Only you, with this Deploy in the web UI, can do it: not the assistant, not another client (MCP, A2A), not light
  mode, not *go back* in the history. A studio outside the cluster cannot.

Back to the release image: `ahornblatt-k8-ops studio deploy … --replace-assistant` (the private repository's
`scripts/studio-update.sh --replace-assistant` does the same).

### Other A2A clients (a desktop app)

Another A2A client, such as a desktop app, can use the studio's assistant (ADR-0147). It talks to the **studio**, not to the assistant agent: the studio is the A2A server, the agent behind it is unchanged. The endpoint exists only when the studio has a token for such clients:

```bash
AHORNBLATT_STUDIO_A2A_TOKEN=<a long random token> ahornblatt-studio serve --assistant-url http://127.0.0.1:8080
```

(`--a2a-token` does the same.) In the cluster, store it in the studio's Secret and restart the studio, which reads it at its start; `studio deploy` hands it to the studio pod only, never to the assistant:

```bash
printf '%s' "$A2A_TOKEN" | ahornblatt-k8-ops studio secret set a2a-token
kubectl -n ahornblatt-studio rollout restart deploy/ahornblatt-studio
```

A studio deployed before this existed needs one more `studio deploy`. It is the client's own token: the studio refuses to start when it equals the MCP token or the assistant token. The client sends it as `Authorization: Bearer <token>` with `A2A-Version: 1.0` to `POST /a2a`; the agent card is `GET /.well-known/agent-card.json`. Without a token both addresses answer *not found*.

**A message** names the workspace in its metadata; a *task* is one turn of a conversation:

```json
{ "jsonrpc": "2.0", "id": 1, "method": "SendMessage", "params": { "message": {
    "messageId": "m1", "role": "ROLE_USER",
    "parts": [ { "text": "Build me an agent that reviews pull requests" } ],
    "metadata": { "ahornblatt.io/workspace": "my-workspace" } } } }
```

| Metadata | Meaning |
|---|---|
| `ahornblatt.io/workspace` | required: the id of the workspace |
| `ahornblatt.io/mode` | `expert` (default) or `light` |
| `ahornblatt.io/spec` or `ahornblatt.io/open-file` | the spec or other file the assistant works on |
| `ahornblatt.io/harness` | the agent (harness file) the message is about |
| `ahornblatt.io/model` | `provider:model` for this turn |

The values are checked like those of the web chat. A message without `contextId` starts a new conversation; the answer's `contextId` continues it. The conversations are those of the web chat, which shows them with every message. `SendMessage` answers when the turn is over with the task (`TASK_STATE_COMPLETED`, the answer as artifact `answer`; `TASK_STATE_FAILED` with the reason in `status.message`). `GetTask` (`{ "id": "<task id>" }`) reads a task again; the studio keeps the last 1000 in memory, until it restarts.

`SendStreamingMessage` takes the same message and answers with server-sent events: the task in `TASK_STATE_WORKING`, then `artifactUpdate`s – the text of the answer as artifact `answer` (append it; an update with `append: false` replaces it) and the cards of the web chat as data parts in artifact `cards` – and at the end a `statusUpdate`. A card is `{ "data": { "ahornblatt.io/card": { "kind": "edit" | "file" | "saved" | "notice" | "agent_card" | "test_result" | "progress" | "choice" | "validation", … } } }`; the finished task holds them as well. A `choice` card (a question with answers) does not wait: the turn ends and the answer is the next message in the same context.

**Approvals.** When a tool waits for your approval, the task is `TASK_STATE_INPUT_REQUIRED` and the stream (or the `SendMessage` answer) ends there. `status.message` has a text part with the question and one data part per pending approval:

```json
{ "data": { "ahornblatt.io/approval": {
    "id": "…", "tool": "write_file", "kind": "file", "title": "Replace a file",
    "effects": ["The existing file is replaced with the new text.", "…"],
    "before": "old text", "after": "new text", "path": "notes.txt" } } }
```

(`effect_line`, `cost`, `label`, `replaces` and `not_shown` appear where they apply.) The client decides with `SendMessage` or `SendStreamingMessage`, carrying the task's `taskId` and exactly one data part; the answer continues the same task until it waits again or ends:

```json
{ "message": { "messageId": "m2", "role": "ROLE_USER", "taskId": "<task id>",
    "parts": [ { "data": { "ahornblatt.io/decision": { "id": "<approval id>", "approved": true } } } ] } }
```

Text is never taken as consent. An unknown task or approval, and an approval that is decided already (in the web chat, for example: the task goes on, read it with `GetTask`), are errors.

**Secrets.** No secret value travels over A2A. When the assistant needs one (`request_secret`) on a turn of a client, the tool tells it that this client cannot enter secrets and that you store the value in the studio's web UI.

The token protects `/a2a` only. The studio has no sign-in of its own: whoever reaches its port can use its API as well. Keep it on your machine, or behind the same sign-in that protects the web UI.

### What the agent can do

The agent works on the workspace you have open in the browser, and on the spec of the active tab
unless it names another one. Its tools:

| Tool | What it does |
|---|---|
| `list_specs`, `read_spec` | the specs of the workspace; one spec as the studio has it now – unsaved changes included – with its layout and validation problems |
| `list_node_kinds`, `get_schema`, `validate` | the palette (node kinds, conditions, resource kinds), the spec format, the validation |
| `add_node`, `remove_node`, `connect`, `disconnect`, `set_params`, `set_field` | the flow: nodes and edges, the parameters of a node, any field of the spec by JSON pointer |
| `add_resource`, `remove_resource`, `move_node` | the overview: tools, MCP servers, agents, knowledge, memory, skills …, connected to their port of the agent; positions on the canvas |
| `create_spec`, `write_file`, `read_file`, `write_harness` | a new spec with a valid first flow and its layout; a text file of the workspace (tool code, `SKILL.md` …) written or read – the generated `build/` folder and hidden folders are refused; a harness file, checked against the harness format |
| `list_workspace`, `describe_node_kind`, `describe_condition` | the inventory of the workspace (specs with their input and output types, tool files, MCP servers, skills, knowledge, harnesses); one node kind or condition in full |
| `list_tool_packages`, `new_tool_package`, `build_tool_package` | the tool packages of the workspace (`tools/<name>/`) with their tools and last build; a new package from the scaffold (nothing is written into an existing folder); *Build & Test* of a package – per tool whether it built with the compiler's messages and lines, the manifest's validation problems and the test result or why the tests were skipped. One build runs at a time, and one that takes longer than 10 minutes is given up. Publishing is not a tool of an MCP client: you publish in the studio |
| `propose_publish_tool_package` | **the assistant only**, not offered to MCP clients: asks you to publish a package; the studio shows a card (package, version, registry reference, signed or not) and publishes – the same code as *Publish…* – only when you approve; there is no tool that publishes on its own |
| `save_spec` | write the spec to disk |
| `run_spec` | run the spec as **Run** does and wait for output, status and token usage |

When something does not fit, the agent hears why: an unknown node kind (with the known ones), two
ports whose types do not fit and no condition converts (pass `when`), a JSON pointer that leads
nowhere, a spec with a `strategy` that has no graph to add nodes to.

### Live, with both of you editing

A change of the agent appears at once: on the flow and the overview, in the JSON view and in the
inspector. What it touched lights up for a moment, and EVENTS gets a line per change, e.g.
`claude-code · add_node ask (llm_request)`; a click on a line selects the node. Your selection
stays where it was.

You can keep editing while the agent edits. Both work on the same **working copy** that the studio
keeps for every open spec: changes to different parts of the spec – you move a node, the agent sets
a prompt – both survive. If both of you change the same value, the later change wins and the studio
tells you; a change to something the other one deleted meanwhile is dropped, with a note.

A run the agent starts with `run_spec` appears in RUN and in the history of its spec like your own.

### Saving

Nothing the agent does is saved on its own: the tab shows ● and **Save** writes the spec – yours and
the agent's changes together. An agent you asked to save calls `save_spec`. `run_spec` runs the saved
file: with unsaved changes it refuses, unless the agent passes `save: true`.

Closing a tab with unsaved changes discards them, the agent's included. If the file changes on disk
while the spec has unsaved changes (a `git checkout`), the studio says so, and **Save** asks before it
overwrites the file; a spec without unsaved changes simply follows the file.

## Undo and redo

**Ctrl+Z** (⌘Z on a Mac) takes back your last change of the shown spec (on the Workspace tab, of the
spec you last selected or moved a node of), **Ctrl+Shift+Z** (⇧⌘Z) or
**Ctrl+Y** does it again. The arrows in the header do the same; their tooltip names the step, e.g.
*Undo Move node ask*. The command palette has *Undo* and *Redo* too.

| You did | One undo takes back |
|---|---|
| dragged a node or a resource | the whole drag (the node goes back where it was) |
| drew or deleted a connection | the connection |
| added a resource from the palette, connected or disconnected it, deleted it | that one step (undo a connection first, then the resource) |
| typed into a field of the inspector | the typing until you paused for about a second or left the field |
| edited in the JSON view | everything since you went into the editor, once you leave it |
| *Edit as graph*, renaming, adding or deleting a node | the whole action |

In a text field and in the JSON editor, Ctrl+Z is the field's own undo; the spec's undo applies
when the field does not have the cursor.

**Only your own changes.** Ctrl+Z never takes back what a coding agent (or another browser tab)
changed: its node stays. Your steps still fit after its changes – you move a node, the agent sets
the node's prompt, and undoing your move puts the node back while the prompt stays. If the agent
changed or deleted exactly what a step would change, the step cannot be applied: the studio says
*Could not undo 'Move node ask': changed by claude-code* and drops the step.

**Undo an agent's change from EVENTS.** Every line of a change the agent made has an **Undo** button
that takes back exactly that change, e.g. the node of `claude-code · add_node ask (llm_request)`.
The line then shows *undone*. If something changed it since, the line says so instead.

The steps are kept per spec, also across **Save**, up to 200. **Revert**, closing the tab and the spec
being loaded again from disk clear them. A new change of yours clears what you could redo.

## Key order

Saving keeps the order of the keys in the spec file: a spec you wrote with `name` first and `graph`
last is written back that way, and *Edit as graph* puts `graph` where `strategy` was.

## Layout and Tidy up

The studio lays out flows and the overview with the Eclipse Layout Kernel (ELK): the flow runs from
left to right in layers with as few crossings as it can, `finish` at the end; subgraphs are groups
below the main graph – the subgraphs a planner runs side by side in a row below it, the others one
below the other. **Edges are orthogonal** – straight stretches with rounded corners – and run around
the nodes, never under one; a condition label sits beside its edge, on its own background, where it
covers no node and no other label. The selected edge is brighter, an invalid one red; the planners'
links are dashed, as before.

This happens by itself only for nodes **without a saved position**: a spec without a layout file,
or a node you added in the JSON view or an agent added. A new node is placed next to the nodes it
is connected to, where it overlaps nothing; nodes with a position stay where they are. When you
drag a node, its edges are routed around the nodes as they now stand.

**Tidy up** lays out the whole view you see – the flow or the overview – anew: the button
*Tidy up* next to *Overview / Flow / JSON*, the command *Tidy up* in the command palette, or
**Shift+Alt+F** (⇧⌥F on a Mac). It is one step: **Ctrl+Z** (⌘Z) puts every node back where it was.
After it, and when a flow opens or a run starts, the view is fitted – but not below 60 % zoom, so
texts stay readable; a wider flow starts at its left end, and you scroll to see the rest.

## Where the positions are kept

The positions of the nodes are not part of the spec. The studio keeps them in a second file beside
it: `writer.json` gets `writer.layout.json`, with the positions and the view of the flow and of the
overview, and the configuration of parked (not connected) resources. If you delete that file you
lose only the positions and the parked resources. The flow shown for a strategy is laid out anew
each time; its positions are not saved.

A spec without a layout file – one you wrote by hand, one from `ahornblatt spec create`, one Claude
Code wrote – is laid out automatically when you open it (see [Layout and Tidy up](#layout-and-tidy-up)).
If the layout file lacks some nodes (because you added them in the JSON), only those are placed,
next to their neighbours, where they overlap nothing; the others keep their positions. The next save
writes all positions. The routes of the edges are not saved: the studio works them out each time it
draws.

## The assistant

The studio has an assistant that builds specs with an LLM: you write what you want, it edits the
open spec through the same tools as an MCP client (previous section) – live on the canvas, as origin
`assistant`, every batch one undo step – and may also create other specs, tool files, skills,
knowledge files and harnesses inside the workspace. It uses the Anthropic (Claude), OpenAI
(Codex/GPT) or Ollama API with the keys of the studio (*API keys*); its context is generated from the
node catalog, the spec format, the workspace and the open spec, so it only uses what exists. At most
40 tool calls per turn.

**The panel.** The header button **Assistant** (or the command *Assistant*) opens a panel between the
canvas and the inspector; the canvas stays visible and shows every change as it happens, the
inspector keeps working. The assistant's answers are shown as formatted text (lists, tables, code blocks with a copy button, links that open in a new tab); raw HTML and images are never shown. Drag its left edge to resize it; open state and width are remembered. At the
top: the conversation (a list, and *+* for a new one; the last one is reopened), the provider and the
model of the next message (*Make default* stores them for the studio; *Settings → Assistant…* sets the
same default and shows whether the provider's key is set) and a chip naming the spec it works on – the
one that is open. Enter sends, Shift+Enter starts a new line; while a turn runs the input is disabled
and **Stop** ends it (the edits made stay and can be undone).

**Reload and restart.** If you reload the page, or leave the workspace and open it again, while the
assistant is working, the panel shows that turn again: what happened so far, approvals that still
wait (answerable here, also when the studio is open in several tabs – a decision made in one tab
shows in the others), **Stop**, and then the rest live; **Send** stays disabled until it ends. Undo
of an edit seen this way works only if this page recorded the change in EVENTS, otherwise the button
is disabled and says why. If the studio itself restarted while a turn ran, the turn is gone and
your message shows "Interrupted: this message was not answered (the studio restarted or the turn was lost)."; send it
again. A message the studio refuses to start (for example because two runs are running already) is not stored, so sending it again leaves it in the conversation once.

**What the chat shows,** per turn and in order: the model's tool calls (folded; open one for its
arguments and result), each edit with an **Undo** button, files it created or wrote (a click opens
them), the validation result, saves, notices and errors, then its answer as plain text and the tokens
used. Undo takes back exactly that batch through the same path as *Undo* in EVENTS, so your later
changes stay; if a later change touched the same place, or this page did not see the change (the spec
was opened afterwards or reloaded), the button is disabled and says why – use *Undo* in the header then.

**Where it works, what stays unsaved.** The chip under the model names the spec the assistant is told you
are looking at: the shown spec on a spec tab, the spec you last selected on the Workspace tab, none on a
file tab. On a file tab the chip names the file instead (`Works on tools/slugs/src/slugify.rs (tool package slugs)`), and the assistant is told that file: its content – your unsaved text in the editor when it has changes, else the file on disk, cut after 64 KiB – and, for a file in `tools/<name>/`, the package with its version, tools and last build state, so "fix this" needs no path. With nothing open the chip says *no file open* and the assistant is told no spec is open (it names the spec it changed). Hidden folders, `build/` and paths outside the workspace are never sent. A resource it adds
appears next to the agent on the overview and lights up; when you look at the flow, or at another spec,
a notice above the canvas says what changed and has a button to show the overview or open the spec. The
assistant's changes live in the working copy and stay unsaved until you save: under its answer the
panel says "N unsaved change(s) in agent.json" with a **Save** button (the same Save as the toolbar's;
the assistant itself only saves after you approve `save_spec`). The assistant is told to ask you for
values only you know (repository URLs, hosts, tokens, model names) instead of inventing them; a value
it still wrote that points at an example host (`example.com`, `example.org`, `example.net`) or at a
repository of an owner called `example` or `your…` is shown as a notice, "placeholder value at
<pointer>, please replace". It is also told to leave judgement, writing, reviewing, summarising and
classifying to model nodes with a prompt and to use code only for deterministic data work, saying so
in its proposal; code is compiled to WebAssembly and needs the Rust target `wasm32-unknown-unknown`.

**Approvals.** The assistant works on your files only with your agreement, which the studio enforces:
*save_spec*, *write_harness* (the studio then regenerates the harness's project and **pushes it to
GitHub**), *propose_publish_tool_package* (the card names the package, the version, the registry reference and whether it is signed; there is no diff) and writing over an **existing** file stop the turn with a card in the chat that names what
will happen and the path, and **show the change as a diff** (the file on disk against exactly the text that would be written; added lines green, removed lines red, a few unchanged lines around them, long unchanged parts folded; "new file" when there is no old content). A file over 256 KiB or one that is not text is not shown – the card says so, and you can still approve. The approval covers what you saw: if the file or the working copy changes before you answer, the call is refused and the assistant has to ask again. **Approve** runs it, **Refuse** tells the model you refused. The diff is only shown while the turn waits; a reopened conversation keeps the path, the label and your decision, not the texts. New files need
no approval (they are announced), and unsaved edits stay in the working copy until you save. The
assistant never changes `ahornblatt.toml` or `ahornblatt.lock` (the tool policy, the credential mapping)
and does not write specs or layouts as plain files; hidden folders and `build/` are refused.

**Tool packages with the assistant.** The assistant can make a tool package in `tools/<name>/` end to end except publishing: it scaffolds it (`new_tool_package`), writes the manifest `ahornblatt-tools.json` and the code of each tool (`src/<tool>.rs`, the body of a function from JSON arguments to a text result; only `std` and `serde_json`, no network, files or clock) and its tests, builds it (`build_tool_package`: the chat shows the summary and the first compiler errors with their lines) and fixes the errors until it builds. Replacing a file of the scaffold asks for your approval like any existing file. To publish, it can only *propose* it: a card names the package, the version, the registry reference and whether the package is signed, and only your **Approve** runs the same publish as *Publish…* in the Tool packages view (a refusal ends it; the assistant is told not to ask again). A published version is never replaced, so changed code needs a higher version. It never changes `ahornblatt.toml` or `ahornblatt.lock`.

**Network tools with the assistant (ADR-0135 stage 3).** The assistant knows tool ABI v2: for a tool that has to call an API it sets `"abi": 2` in the manifest, declares `network` (hosts, credentials, an optional header template) and writes the code with `HttpRequest::get(url).header(…).send()` and `HttpResponse` (`status`, `body`, `ok()`, `json()`). Credentials are never in the code or the manifest: the headers come from your grant. `build_tool_package` reports a module that calls the network without a declaration as an error and a declaration the module does not use as a warning. When the assistant adds such a package tool to a spec it inserts the grant from the declaration (no invented hosts or secret values) and tells you which variables to set as secrets; you set them in the grant's *Credentials* list or the harness's *Secrets* section.

**What the studio keeps of a conversation.** The conversation you reopen (in the studio's data folder,
mode 0600, never in the workspace) holds your messages and the assistant's answers, the names and
labels of what it did (tool names, paths, ids, short arguments, validation results, errors) and your
decisions on approvals. It does **not** hold the content it wrote or read: a long or content-bearing
argument (such as the text of `write_file` or a harness) and the result of a read show as
"[1234 characters not stored]", an approval keeps no diff, and an edit keeps no undo data (a past
turn's *Undo* works through EVENTS as described above). Conversations stored by an earlier studio
are cut the same way when they are opened and written back with the next message. The model's own
history – what is sent to the provider again with every message, including its tool arguments and
results – is kept separately in the data folder (`assistant/<workspace>/llm/`, mode 0600) and is
not changed by this; deleting the workspace deletes both.

**What leaves your machine.** The content of the workspace – the open spec, and the specs and files the
assistant reads – is sent to the chosen provider (the panel says so); Ollama stays local.

The API (see the OpenAPI description): `GET`/`PUT /api/v1/assistant/settings` (provider and model,
studio-wide), `GET`/`POST /api/v1/workspaces/{id}/assistant/conversations` (the last conversation
first), `GET …/conversations/{cid}`, `POST …/conversations/{cid}/messages` (starts a turn),
`GET …/assistant/turns/{turn_id}/events` (server-sent events: text, tool calls, edits with their
undo, approvals, validation, usage), `POST …/assistant/turns/{turn_id}/approvals/{approval_id}` with
`{ "approve": true|false }` and `POST …/assistant/turns/{turn_id}:stop`. Conversations are kept per
workspace in the studio's data folder, never in the workspace.

## Light mode

Light mode (ADR-0140, F14.47) is a second way to use the same studio for people who are not developers: no canvas, no inspector, no JSON, no Kubernetes terms. It is only the surface; the workspace, its files and everything behind it are the same, so you can switch at any time and nothing is lost.

- **The switch.** The header has a **Light | Expert** switch in both modes. Your choice is remembered in this browser, per workspace.
- **The workspace default.** What a workspace opens with comes from its configuration (`deployment.studio.mode`, set through `PUT /workspaces/{id}/deployment`; a workspace without it opens in Expert mode, as before). It is studio state, not part of `ahornblatt.toml`. The setup's last step (*Settings → Deployment setup…*, Done) has the section *Studio mode for this workspace*, and *New workspace* asks for it (Light is preselected). A link with `?mode=light` or `?mode=expert` opens that mode once and remembers it.
- **The screen.** Three columns: *My agents* on the left, the chat with the assistant in the middle, the history on the right (under 1024 px wide the history is a drawer; the header's *History* button opens it). The gear in the header opens the deployment setup. Under 800 px wide the agent list becomes a select above the chat.
- **The look (redesign, 2026-12).** Light mode has its own dark look: a cyan-to-indigo accent for everything you can act on, cards with a rounded border, and a status that always shows an icon, a word and a colour. The selected agent has a softly glowing border; with "reduce motion" set in your system, the glow, the shimmer and the spinning ring stand still. Expert mode looks as before. Expert mode uses the same look (header, menus, canvas, panels, dialogs), so switching the mode never changes the colours or fonts.
- **Quick actions on the selected agent.** Its card has **Test**, **Publish** and **Pause** or **Resume**. Test and Publish send that request to the assistant as a message, so the usual question (the approval card) comes first; Pause and Resume ask before they act. The other cards have a small pause or resume icon.
- **Status bar (2026-12-08).** The bottom bar of Expert mode is also at the bottom of the light shell: the tool policy and lockfile of the workspace, *Setup incomplete*, whether the model of the assistant is reachable (*anthropic reachable*), *MCP: connected*, and three chips for both shells: *signed in: <name>* or *Entra: signed out* (only when Entra is set up; a click opens the sign-in), *cluster reachable* or *cluster not reachable* (light shell, a click opens the deployment setup) and *OpenBao token: stored* or *missing* (only when the workspace has agents; a click opens the setup at that step). The validation chip and the run chips stay Expert-only.
- **Entra sign-in in the header (2026-12-08).** The person icon in the light header opens the same *Entra sign-in* dialog as Expert mode (*Settings > Entra sign-in*) and shows the name once you are signed in.
- **Test in the cluster (2026-12-08).** The card of a selected agent that is deployed has **Test in cluster**: the same *Test call* as in Expert mode (input, answer, events, errors with their code), with the checkbox **Run as <your name>** when you are signed in. The chat can do the same: ask the assistant to try the deployed agent; `test_deployed` asks first (it acts on your behalf), calls the agent in the cluster and reports the answer or the error code. `run_test` stays the test inside the studio.
- **Find an agent or action (Ctrl+K or ⌘K).** The search field in the header, or the shortcut, opens a list: *Publish <agent>*, *Test the selected agent*, your agents, *History* and *New agent*. Type to filter, use the arrow keys and Enter to run, Esc to close. Actions go to the assistant as messages and still ask before they change anything.
- **History by day.** The history is grouped by day (Today, Yesterday, the weekday), each entry has an icon for what happened; *Show what changed* shows removed lines in red and added lines in green, and *Roll back to here* lists the changes it takes back before you confirm. Under 1024 px the history is a panel the **History** button in the header opens; the rest of the page is dimmed behind it.
- **My agents.** Each harness of the workspace is an agent (its root spec is what the agent does; a spec without a harness is only visible in Expert mode). A card shows the name, what it is for (the `description` of its harness file, which the assistant fills in when it creates the agent; older agents show the first sentence of their instructions unless that only says "You are …", and then no line at all), a traffic light and a note: *Running*, *Changes not published*, *Not published*, *Paused* or *Needs attention*. The status comes from the harness file, the last deploy and the cluster; when the cluster does not answer, the list says so and shows what the files and the history know. The list refreshes by itself every 15 seconds.
- **Open in Expert mode.** The head of the chat names the agent you work on and links to the same agent in the editor (`/?w=<workspace>&mode=expert&agent=<harness file>&tab=<place>`): its root spec opens on the overview with the harness selected. `tab` is `overview` (default), `flow`, `inspector`, `secrets`, `network`, `build` or `kubernetes`; an unknown value opens the overview. The parameters are used once and removed from the address.
- **Chat.** The middle column is the assistant, scoped to the selected agent: every agent has its own conversation (the newest one is reopened; the first message of an agent without one starts it). You see what you and the assistant said, not the tool calls behind it. When the assistant wants to change a file it asks first (*Yes* / *Not now*). The cards for tests, approvals with their effects, progress and errors follow in later stages.
- **History.** The right column lists what happened, newest first, in plain words: "Changed the instructions", "Added a tool", "Published the agent", "Rolled back to version 2", a failed test run. *Selected agent* shows the entries of the agent you work on, *All* those of every agent; *Show older* loads the next page. Each entry says when it happened and where it stands: *Not published yet* (made since the last publication), *In version 3*, *Running now* or *Undone*; *Show what changed* unfolds the lines that changed. The studio writes the history by itself, whoever made the change – the assistant, the editor in Expert mode or a coding agent – and keeps it for 180 days (at most 20 000 entries per workspace). Secrets appear by name only, never with their value.
- **Undo.** A change that is not published yet has an *Undo* button. It takes just that change out and leaves the later ones in place. When a later change builds on it (it edited the same part again), *Undo* is greyed out and says so; roll back from an earlier point then. It also refuses, and changes nothing, when the file was edited outside the studio since or has unsaved changes in the editor.
- **Roll back.** *Roll back to here* on a change that is not published yet takes that change and everything after it out, for this agent. On a published version, *Go back to this version* asks first and then runs that version again (the image of that version is deployed; nothing is built). Going back is recorded as its own entry and is no new version. The agent card says which version runs ("Version 3 is running").
- **Creating an agent.** Say what you need; the assistant asks first (*Create the agent …*, nothing is published) and then shows an **agent card** in the chat. When it needs to know something it asks with buttons (a **choice card**); a click is your next message. *New agent* above the list starts a conversation for a new agent.
- **Test cards.** The assistant tries the agent for you (`run_test`): the card shows what was sent, what the agent answered, how long it took and what it cost. Secrets mapped to the agent are read for that one test only, in memory, and never appear in the card, the chat or the history. A test needs no approval; every test is written to the history. The same holds for a run in the expert editor: the secrets mapped to the harness of the spec you run (the first one when several have it) are its environment for that run only and are masked in its events; when they cannot be read (no OpenBao token, the agent is not prepared, the cluster does not answer) the run starts anyway and shows one notice saying so.
- **How it works.** An agent card has a short description of what the agent does, written by the assistant from the saved version and kept per version of the specification.
- **Costs.** An agent shows *Runs when called* and its **cost per run**: the mean of its last test runs, priced from the studio's price table; before the first test it says *unknown*. There is no monthly figure (it depends on how often the agent is called). The price table is filled with the providers' list prices (source and date next to it), a local model costs nothing, a model without a known price stays unknown; Expert mode has it under *Settings → Prices*.
- **Deploy from the chat.** Ask the assistant to put the agent to work: it asks first (*Put "…" to work*, what happens, *Runs when called* and the cost per run) and, after *Yes*, publishes, builds and starts the agent. A **progress card** shows the three steps (getting your changes ready, building, putting the agent to work) and ends with *Done* or the reason. Until an admin finished the deployment setup nothing is asked and you are told that your admin needs to finish the setup. Going back works the same way: *go back to the previous version* asks first and deploys the earlier version again.
- **Templates.** A workspace without agents, and *New agent*, start with a gallery: *Ticket summary*, *FAQ bot from help pages*, *Meeting notes to tasks* and *Weekly report*. A click sends the template to the assistant, which asks its few questions with buttons, builds the agent and then asks for the keys it needs. You can also just describe what you need.
- **Keys.** When an agent needs a key (a token, a password) the assistant shows a **secure field** in the chat. The value you type there is stored as a run variable of the workspace; it never appears in the chat, the history or the model's context, and the assistant only hears "stored". A message you type that looks like a key is not sent. When you put the agent to work, the approval says that the keys it uses are copied to the cluster for this agent.
- **Schedules.** The agent card lists the agent's [schedules](#schedules), adds, runs and deletes them, asked first; so does the assistant.
- **Pause and resume.** The agent card has *Pause* (the agent stops, its [schedules](#schedules) are suspended, nothing is deleted) and, for a paused agent, *Resume*; both ask first. The assistant can do the same when you ask.
- **Suggestions.** Below the cards the studio lists what you could do next: *Key missing - set it up* (opens the secure field), changes that are not live yet, or an agent that never ran. A click on the last two asks the assistant.
- **Errors.** A failure is shown in plain words (no codes or paths) on an **error card** with **Fix it**, which asks the assistant to repair it.

## Running the studio in the cluster

ahornblatt studio can run as a pod of your cluster, with one instance (ADR-0137, stage 1). You build
the image yourself, install it with `ahornblatt-k8-ops` and bring your own access: the studio has no
sign-in, so put a login in front of it (for example a Cloudflare tunnel with its own login). The
studio's code is private; `ahornblatt-k8-ops` only knows an image name.

1. **Build the image** in the repository that holds the studio (it is not in the open source tree),
   with Docker (buildx) or Podman on your machine, and push it to your registry:

   ```bash
   docker login registry.example.com
   scripts/build-studio-image.sh local --image registry.example.com/ahornblatt-studio:0.3.5
   ```

   The scripts take Docker when it has buildx, else Podman; `CONTAINER_ENGINE=docker|podman` (also in
   `scripts/release.env`) decides it. With Podman, log in with `podman login`. The platform defaults to the architecture of the cluster's nodes (`--platform` overrides it),
   `--dry-run` prints the commands. The build uses the committed HEAD; an in-cluster build is not
   offered because the cluster cannot fetch a private repository. The image holds the backend, the
   frontend, the examples and the Rust toolchain with `wasm32-unknown-unknown` for code nodes and
   self-made tools; it runs as a non-root user with a read-only root file system.

   The assistant is a second image of the same version (it holds the assistant's spec, which the
   studio exports from its own template, so the two cannot drift):

   ```bash
   scripts/build-studio-image.sh local --assistant --image registry.example.com/ahornblatt-assistant:0.3.4
   ```

   `--studio-namespace <ns>` (default `ahornblatt-studio`) names the namespace of the studio, which the
   assistant trusts as the one caller of its tools; `--model provider/id` sets its default model.
   `scripts/release.sh` builds both images in step 9, `scripts/studio-update.sh` builds both between releases. The update script takes the assistant's model from `--assistant-model <provider/id>` or `ASSISTANT_MODEL` in `scripts/release.env` (default `anthropic/claude-sonnet-5-5`), builds the image with it and passes its provider as `--assistant-provider` (key check and egress policy); `--otel` or `STUDIO_OTEL=1` adds `--otel`.

2. **Install it:**

   ```bash
   ahornblatt-k8-ops studio deploy --image registry.example.com/ahornblatt-studio:0.3.5 \
     --storage-class local-path --storage-size 10Gi [--pull-secret regcred]
   ```

   This makes the namespace `ahornblatt-studio`, the service account with its rights, a volume for the
   workspaces and the configuration, the Secret, the Deployment, a Service and a NetworkPolicy, and
   waits until `/health` answers. The assistant is deployed with it (step 3a). `--render` prints the YAML first and changes nothing. Running it
   again with a new image updates the studio; the volume and the Secret are kept. The volume is
   ReadWriteOnce, so a rollout stops the old pod before the new one starts (a short gap).

3. **Give it its tokens.** In the cluster the studio does not store tokens: it reads them from the
   Secret `ahornblatt-studio-secrets`, which is mounted read-only. Fill it from stdin (never an argument):

   ```bash
   printf '%s' "$GITHUB_TOKEN" | ahornblatt-k8-ops studio secret set github-token
   printf '%s' octocat          | ahornblatt-k8-ops studio secret set github-login   # optional
   ```

   `github-login` is optional: it is the user name that builds clone with. Without it the studio uses
   `x-access-token`, which GitHub accepts for fine-grained and classic tokens alike. The token must be
   able to read the project repository (a fine-grained token covers one owner only); otherwise a build
   is refused with `git_unreadable` before any Job starts.

   The other names are `registry-server`, `registry-username`, `registry-token` (the registry that
   builds push to) and `openbao-token`. A change reaches the studio within about a minute, without a
   restart. (`a2a-token`, for [other A2A clients](#other-a2a-clients-a-desktop-app), is read at the
   start of the studio instead.) The settings that would store one of these (GitHub token, registry, OpenBao token, a
   kubeconfig) answer `409 cluster_secret` and name the Secret; the studio uses its own service
   account for the cluster, so no kubeconfig is needed, and the volume never holds a token.

   **The setup dialog in the cluster.** The fields that would store a token (GitHub token, registry server, user and token, OpenBao token) and the kubeconfig are read-only there. Each shows the note *In the cluster this comes from the Secret ahornblatt-studio-secrets*, per key whether it is *set* or *not set* (never the value) and a command to copy, for example `printf '%s' "$TOKEN" | ahornblatt-k8-ops studio secret set registry-token` (for a value that is no token, such as `registry-server`, the command has a placeholder in quotes). The steps GitHub, Registry and OpenBao token turn complete when their keys are set (`github-token`; `registry-server`, `registry-username`, `registry-token`; `openbao-token`); the Kubernetes step says that the studio uses its service account. The status comes from `GET /api/v1/kubernetes` (`cluster_mode`: the Secret's name and the key names with `set`). Outside the cluster nothing changes.

3a. **The assistant (default, `--no-assistant` skips it).** `studio deploy` also deploys the assistant
   agent (ADR-0147) **in the studio's namespace**, from the image
   of the same version: by default the studio image's name with `ahornblatt-assistant` in place of
   `ahornblatt-studio` (same registry, same tag); `--assistant-image <ref>` names another one, and
   an image that is not called `…/ahornblatt-studio:…` needs it. The two talk over mTLS only, both ways, on
   port 8443: the studio serves `/mcp` there for the assistant's SPIFFE ID alone, and the assistant's
   callers list holds exactly the studio's SPIFFE ID (written by every deploy; nobody can add another).
   The assistant's plain port is closed by a NetworkPolicy and needs a token that is generated, never
   shown and kept in the Secret `ahornblatt-assistant-secrets`. So only the studio calls the assistant,
   and the exclusive tools (publish proposals, secret requests) are offered to nobody else.

   The assistant needs the key of its model. They are part of the same Secret and are set like the
   studio's tokens (from stdin, never an argument); the assistant reads them at its start, so restart it:

   ```bash
   printf '%s' "$ANTHROPIC_API_KEY" | ahornblatt-k8-ops studio secret set ANTHROPIC_API_KEY
   kubectl -n ahornblatt-studio rollout restart deploy/ahornblatt-assistant
   ```

   (`OPENAI_API_KEY`, `GEMINI_API_KEY`, `OPENROUTER_API_KEY`, `MISTRAL_API_KEY` and `GROQ_API_KEY` work the
   same way; the studio itself needs no model key.) The image knows the studio's namespace: with
   `--namespace` other than `ahornblatt-studio` build it with `--studio-namespace`, the deploy warns about it.
   The deploy waits for the assistant too; `studio undeploy` removes it and keeps its Secret unless
   `--purge-data`.

   **Updating it.** A new release brings a new assistant image next to the new studio image; deploy both.
   Changes of your own (prompt, model, tools) are made in the workspace `ahornblatt-assistant` that the
   studio creates at its first start (it is yours; the studio never overwrites it) and go through the
   normal pipeline: build, publish and deploy it (see *Deploying your own assistant* below). `--no-assistant`
   on a later deploy leaves the assistant running but takes the studio's variables away, so the studio no
   longer knows it.

   An image of your own stays: when the running assistant has one (the Deployment carries the annotation
   `ahornblatt.io/assistant-image-source: workspace`), `studio deploy` keeps it and says so, also when the
   release brings a newer assistant image. **Rollback to the release image:** the same command with
   `--replace-assistant` gives the assistant the `--assistant-image` again and removes the mark.

4. **Run as a person (optional).** `studio deploy` always gives the studio its own SPIFFE ID (a ClusterSPIFFEID and the
   CSI volume, so specs with `auth` load in the pod). With `--identity` it also points the studio at the identity
   service (`AHORNBLATT_IDENTITY_URL`) and admits it through a NetworkPolicy `identity-from-<namespace>`; then
   `ahornblatt-k8-ops identity allow --studio` lets it exchange a person's token. See chapter 14, *Signing in in
   ahornblatt studio*.

5. **The tunnel is yours.** The NetworkPolicy lets only the tunnel reach the studio. By default that
   is every pod of the namespace `cloudflared`. If your tunnel runs elsewhere, name it:

   ```sh
   ahornblatt-k8-ops studio deploy --image <ref> \
     --tunnel-namespace default --tunnel-selector app=cloudflared
   ```

   `--tunnel-namespace` is the namespace of the tunnel's pods, `--tunnel-selector`
   (`key=value[,key=value]`, needs `--tunnel-namespace`) narrows it to pods with these labels.
   Namespace and labels go into one entry of the policy, so a pod must match both. Without
   `--tunnel-selector` every pod of the namespace may reach the studio. Before it writes, the
   deploy looks for a pod of the tunnel and warns (`no tunnel pod found in default (app=cloudflared)`)
   if there is none; the warning does not stop the deploy. The existing NetworkPolicy remembers the
   tunnel: a deploy without `--tunnel-namespace` keeps the tunnel entries of the policy
   `ahornblatt-studio-ingress` that is already in the cluster and prints `tunnel: keeping namespace
   default, pods app=cloudflared (from the existing NetworkPolicy; pass --tunnel-namespace to change
   it)`. Only the first deploy, when there is no policy yet, needs the options (otherwise it gets the
   default `cloudflared`), and the options always replace what the policy has.
   `--render` reads no cluster: it shows the default or the options you give.
   Point your tunnel at `http://ahornblatt-studio.ahornblatt-studio.svc:80` and protect it with your login.

The studio's rights are a `ClusterRole` for the objects of agents (namespaces, service accounts,
config maps, services, volume claims, Secrets, Deployments, Ingresses, NetworkPolicies and
`ClusterSPIFFEID`s), the CronJobs of schedules (`batch/cronjobs`: get, list, create, patch, delete;
a studio installed before this needs `studio deploy` once more), the build Jobs and the pods' logs and port-forward (for the test call), the
service proxy (OpenBao) and some reads (nodes, CSI drivers, CRDs) – `ahornblatt-k8-ops studio deploy
--render` shows them. Everything that `ahornblatt-k8-ops doctor` checks (the `rights on …` lines) is granted: both use one table of rights (`ahornblatt_agent_deploy::rights`), so the studio's own cluster check passes in the cluster. Tool builds run inside the pod, limited by its resources (`--memory-limit`);
their cache is on the volume.

To remove it: `ahornblatt-k8-ops studio undeploy` keeps the volume and the Secret; `--purge-data`
deletes them too.

## Error lines and the request id

Every API request gets an id (`r-` and 8 hex characters). It is the `x-request-id` header of the answer, `error.request_id` in the body of an error, and it is shown in the UI after the message, for example `agent_refused: the agent answered 401 (request r-7f3a9c)`. For every answer of status 400 or more the studio writes **one JSON line to stderr** (`kubectl logs` shows it):

```json
{"ts":"2026-12-08T14:25:04.123Z","level":"error","component":"studio","event":"api_error","method":"POST","route":"/api/v1/workspaces/{id}/harnesses/{path}/test-call","status":424,"code":"agent_refused","workspace":"notes","cf_ray":"8f1c…-FRA","request_id":"r-7f3a9c","msg":"the agent answered 401 Unauthorized: …"}
```

`route` is the template, not the path. `level` is `error` for 5xx and 424, `warn` for 401, 403 and 409, `info` otherwise. `cf_ray` is Cloudflare's Ray ID (shown on its error pages) when the request came through it. Tokens, `Authorization`/`Cookie` headers and JWT-shaped text are masked before a line is written; names and UPNs are never in it. Failures of upstream systems (cluster, agent, registry, GitHub) are answered as **424**, not 502, 503 or 504, because Cloudflare replaces the body of some 5xx answers with its own page; `500` stays for bugs of the studio.

**Spans of the API requests (optional).** When the studio starts with the standard variable `OTEL_EXPORTER_OTLP_ENDPOINT` (or `OTEL_EXPORTER_OTLP_TRACES_ENDPOINT`; `OTEL_SERVICE_NAME=ahornblatt-studio` names the service), it exports one span per API request via OTLP/HTTP, for example to the LGTM stack (`http://lgtm.lgtm.svc:4318`): name `<method> <route template>`, attributes `http.request.method`, `http.route`, `http.response.status_code` and `ahornblatt.request_id` (the id above), status error for 5xx and 424. Never the path, a body or a header. Without the variable nothing is exported. Runs started in the studio do not export spans yet.

**Logs of an assistant turn.** When a chat turn ends the studio writes one more JSON line, `event: assistant_turn` (level `info`, `error` when the turn failed), with `path` (`agent` or `built-in`), `workspace`, `mode`, `duration_ms`, `tool_calls`, `approvals`, `outcome` (`answered`, `failed`, `stopped`), `error_code` for a failed turn and the `request_id` of the message request. It holds no message text and no tokens. In the LGTM stack the LogQL is `{k8s_namespace_name="ahornblatt-studio"} | json | event="assistant_turn"`.

**Traces, the model key and the egress of the assistant.** `studio deploy --otel [--otel-endpoint URL]` sends the spans of the studio and of the assistant agent to one collector and makes the assistant write its events to its pod log; the studio does not pass a trace context to the assistant yet, so the two are separate traces. `--assistant-provider <name>` (the provider of the assistant image's model, for example `anthropic`) makes the deploy warn when the Secret `ahornblatt-assistant-secrets` has no key for it, naming the command `printf '%s' "$KEY" | ahornblatt-k8-ops studio secret set ANTHROPIC_API_KEY` and the restart of the pod, and writes a NetworkPolicy `ahornblatt-egress` for the assistant: DNS, the studio on port 8443 and the provider's address (by port, as for `agent deploy --egress`). `studio undeploy` removes it.

## Limits

- Sub-agents in `agent_tools` are not opened from the canvas; open their spec file from the tree
  (the inspector of the agent resource offers **Open** too).
- A workspace from a GitHub repository comes with part 2b.
- In the cluster there is one studio instance; several instances (ownership of workspaces and
  forwarding) are stage 2 of ADR-0137.
- A harness is edited on the overview of its root spec; a sub-agent's overview does not say which
  harness it is part of. Calls between harnesses (A2A) come later.
- A node you dragged keeps its place even when it is in the way: its edges go around it, but
  only *Tidy up* moves the nodes themselves.
- Undo and redo are kept in the browser tab: a reload of the page starts with empty steps.
- Runs use the saved spec; `ask_user` does not work in them yet, and a spec in a subfolder uses the
  lockfile beside it, not the one at the top of the workspace.
- The type check of `agent` nodes against the sub-agent's spec and the check of local skill
  folders run only in `ahornblatt spec validate` so far.

For the API, the root folder and registry, the layout file in detail and building the studio, see
`studio/README.md` (Enterprise, not in the public repository).
