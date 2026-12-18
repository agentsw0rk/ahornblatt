# 8 External tools and other agents

In [chapter 3](03-tools.md) you wrote tools yourself. But many useful tools already exist ready-made
– as **MCP servers**. And sometimes the best tool for a subtask is a whole other agent. This chapter
shows both:

- `mcp_servers` integrates tools from third-party MCP servers, started locally or on the network.
- `agent_tools` turns other agents into tools – your own specs on your machine or remote agents
  that speak the A2A protocol.

To the model, both look like any other tool. So your flow needs a tool loop; the examples use the
`single_run` template from [chapter 4](04-flows.md) for this.

## Starting MCP servers locally

The **Model Context Protocol** (MCP) is an open standard through which programs offer tools to an
AI agent – for files, Git, databases, web pages and much more. A local MCP server is a program that
ahornblatt starts when the agent starts and talks to over standard input and output (stdio):

```json
{
  "spec_version": 1,
  "name": "file_guide",
  "model": { "provider": "ollama", "id": "qwen3.5:9b" },
  "system_prompt": "You answer questions about files in the shared directory. Look things up with the tools instead of guessing.",
  "mcp_servers": {
    "files": {
      "command": "npx",
      "args": ["-y", "@modelcontextprotocol/server-filesystem", "."],
      "tools": ["list_directory", "read_text_file"]
    }
  },
  "strategy": { "kind": "single_run" }
}
```

The file: [`examples/08-mcp-files.json`](examples/08-mcp-files.json). For this example you need
Node.js (`npx`).

| Field | Meaning |
|---|---|
| key (`files`) | name of the server, lowercase (`[a-z][a-z0-9_]*`) |
| `command` | program that starts the server |
| `args` | arguments for the program (default: none) |
| `tools` | the server's tools that your agent may use (required) |

The server runs in the current working directory – so `"."` in `args` here means the directory in
which you call `ahornblatt`, not the spec's folder.

```bash
ahornblatt spec run docs/user-guide/examples/08-mcp-files.json "Which chapters does the user guide have?"
```

Roughly:

```text
The folder docs/user-guide contains the chapters 01-getting-started.md to 11-code-generation.md,
plus README.md and the examples folder.
```

**Why declare tools?** A server often offers many more tools than your agent needs. ahornblatt offers
the model only the listed ones. It also lets `spec validate` check tool names without starting the
server. Which tools a server has is in its documentation. If a declared tool is missing at startup,
ahornblatt aborts and names the available ones, roughly like this:

```text
MCP server 'files' does not offer tool 'read_file' (available: read_text_file, list_directory, …)
```

**Security:** your own tools from [chapter 3](03-tools.md) run in an isolated sandbox. MCP servers,
on the other hand, run as normal programs with your permissions. Use only servers you trust, and
give them access only to what they need (here: one directory).

### Giving a local server the agent's identity: `workload_api`

A stdio server is a child process of the agent. It does **not** get the agent's Workload API
settings by default: `SPIFFE_ENDPOINT_SOCKET` and `SPIFFE_FETCH_TIMEOUT` are removed from the
environment it inherits. A server that logs in to an internal service with SPIFFE can be given
them (ADR-0110):

```json
"mcp_servers": {
  "internal": { "command": "internal-mcp", "tools": ["search"], "workload_api": true }
}
```

- Only for `command` servers; with `url` it is a validation error (`WorkloadApiWithoutStdio`).
- Without `SPIFFE_ENDPOINT_SOCKET` in the agent's environment the agent does not start; the error
  names the server (`MCP server 'internal': \`workload_api\` needs a workload identity, but
  SPIFFE_ENDPOINT_SOCKET is not set`).
- **The child gets the agent's identity.** SPIRE's Kubernetes attestor does not tell processes of
  a pod apart, so everything the agent may do with its SVIDs, the child may do too. A separate
  identity for the child needs the SPIRE Unix attestor (user ID or binary path selectors): cluster
  configuration, not done by ahornblatt. Use `workload_api` only for servers you trust as much as the
  agent.

## MCP servers on the network

Many MCP servers run as a service on the internet. Instead of `command` you then specify `url`;
ahornblatt talks to them over the "Streamable HTTP" transport:

```json
"mcp_servers": {
  "deepwiki": {
    "url": "https://mcp.deepwiki.com/mcp",
    "tools": ["read_wiki_structure", "ask_wiki_question"]
  }
}
```

The complete file: [`examples/08-mcp-http.json`](examples/08-mcp-http.json).

```bash
ahornblatt spec run docs/user-guide/examples/08-mcp-http.json \
  "How is the repository tokio-rs/axum structured?"
```

The answer roughly summarizes the repository's wiki structure.

**Older servers (HTTP+SSE):** some servers only speak the older transport of protocol version
2024-11-05, in which the client opens an event stream with `GET` and sends its messages by `POST` to
an address the server announces. Choose it explicitly with `transport` (default:
`streamable_http`; `transport` only works together with `url`):

```json
"mcp_servers": {
  "legacy": {
    "url": "http://127.0.0.1:8931/sse",
    "transport": "sse",
    "tools": ["reverse"]
  }
}
```

The complete file: [`examples/08-mcp-sse.json`](examples/08-mcp-sse.json). ahornblatt does not
guess the transport: if you point `streamable_http` at an old server (or `sse` at a new one), the
connection fails with the server's HTTP status. To try it without a server of your own, start the
example server of the repository (one tool, `reverse`):
`cargo run -p ahornblatt-mcp --features test-sse-server --example serve_sse_mcp`. If an AgentWeaver `mcp-server` has the transport
`sse`, use `"transport": "sse"`.

If a server needs credentials, you specify **headers** under `headers`. Don't write the secret into
the spec, but as `${VARIABLE}`; ahornblatt inserts the value of the environment variable at startup:

```json
"mcp_servers": {
  "docs": {
    "url": "https://mcp.example.com/mcp",
    "headers": { "Authorization": "Bearer ${DOCS_TOKEN}" },
    "tools": ["search"],
    "resources": true
  }
}
```

```bash
DOCS_TOKEN=secret ahornblatt spec run my-spec.json "…"
```

If the variable is missing, startup aborts with `missing environment variable DOCS_TOKEN`.

**Resources:** besides tools, some servers also offer **resources** – readable content with an
address (URI), such as documents or records. With `"resources": true`, the agent gets two additional
tools for this, named after the server:

- `docs_list_resources` lists the resources with URI, name, description and type,
- `docs_read_resource` reads a resource (argument `uri`).

`resources` is available for local and remote servers.

### Securing the connection with SPIFFE

Inside a cluster that runs SPIRE you need no token for a server of your own. Give the entry an `auth.spiffe` instead of `headers`
(the two exclude each other for `Authorization`); ahornblatt then proves its identity with a short-lived certificate:

```json
"mcp_servers": {
  "tickets": {
    "url": "https://tickets-mcp.tools.svc:8443/mcp",
    "tools": ["search"],
    "auth": { "spiffe": { "id": "spiffe://agentswork.de/ns/tickets/sa/tickets-mcp" } }
  },
  "wiki": {
    "url": "https://mcp.example.com/mcp",
    "tools": ["search"],
    "auth": { "spiffe": { "mode": "jwt", "audience": "wiki-mcp" } }
  }
}
```

`mtls` (the default) presents the certificate and accepts the server only if its SPIFFE ID is the given `id` (or one of `ids`, or any ID of `trust_domain`); the URL must be `https`. `"mode": "jwt"` sends a JWT-SVID for `audience` as `Authorization: Bearer`, for servers behind an ingress that ends TLS. `auth` needs `SPIFFE_ENDPOINT_SOCKET` and does not work with `command`.

The called side must check callers as well: a ahornblatt agent needs `AHORNBLATT_SPIFFE=1` and a callers file (`AHORNBLATT_SPIFFE_USERS`) that lists your agent, in a cluster set up with `ahornblatt-k8-ops` `agent allow <target> --from <your agent>`.

Two errors tell the causes apart:

```text
MCP over HTTP: TLS handshake with https://tickets-mcp.tools.svc:8443/mcp failed: the server is spiffe://agentswork.de/ns/tickets/sa/other, expected spiffe://agentswork.de/ns/tickets/sa/tickets-mcp; the call was not executed
MCP over HTTP: no connection to https://tickets-mcp.tools.svc:8443/mcp (refused or given up after 30 s); the call was not executed
```

The first means the server answered with another identity than `id`: fix `id`. The second means nothing is listening or a NetworkPolicy keeps you out. Details: [chapter 9](09-operations.md#agents-calling-agents-with-spiffe), [chapter 13](13-setting-up-a-cluster.md#letting-agents-call-each-other) and the reference ([`auth.spiffe`](reference-spec.md#authspiffe-in-agent_toolsid-and-mcp_serversid)).

`url` of a remote server (and of an A2A agent) may name an environment variable, `"url": "${STUDIO_URL}"` – also as a part of the address: the address of a service that only the place where the agent starts knows stays out of the spec. A missing variable stops the start with its name; the variable counts as one the spec names itself (credential sources may supply it), and `agent deploy --egress` leaves the address to it.

### All tools of a server, fresh on every run: `"tools": "*"`

`tools` is a list of names. Write `"tools": "*"` – or leave `tools` out – to offer every tool the server has:

```json
"mcp_servers": { "studio": { "url": "https://studio.example/mcp" } }
```

A served agent (`spec serve`, A2A, MCP, `/run`) asks such a server for its tools again at the start of every run, so a tool the server added since is there without redeploying the agent, and the server decides what the agent sees. Within one run the list stays as it was asked. Notes:

- A list of names is checked once, at the start; a name the server does not offer stops the agent from starting. `"*"` cannot be inside a list.
- The names of an `"*"` server are unknown before the run, so `validate` cannot see collisions with other tools, and `tools` of a subgraph cannot name them.
- A server that does not answer at the start (not up yet, e.g. both restart together after a deploy) does not stop an agent whose entry says `"*"`: the agent starts without the tools of that server, says so once on stderr, and every run asks the server again, so the tools appear as soon as it is reachable, without a restart. Waiting for the server is bounded (30 s at the start, 5 s per run), so a server that stays down or silent does not hold the runs. This holds for `"*"` only, and not with `resources: true`: a list of names or the resource tools are required and stop the start. A missing `${VAR}` in `url` or `headers` is no outage and still stops it.
- `spec run` and `chat` ask again for every run (in `chat`: every message), too. If the server does not answer for a run, the tools of the start stay.
- Generated crates (`spec generate`) behave the same: the generated service (`--service`) and `run_provisioned` offer the model the tools listed for that run. Code that calls the plain entry points (`run`, `run_with_tools`) passes no tools of such a server.

### Slow tools: `timeout`

A call that waits for a person's approval or a long build needs more than the default ten minutes without data. Give the entry a `timeout` (`s`, `m` or `h`, at most `"2h"`); it works the same for `agent_tools` with a `url`:

```json
"mcp_servers": { "approvals": { "url": "https://studio.example/mcp", "tools": ["ask"], "timeout": "30m" } }
```

When a run is stopped, the calls it waits for end at once.

### What an MCP server learns about the run (run context)

Every `tools/call` carries the run's context in `params._meta` (ADR-0147), so a server can tie the call to a run and a conversation and, with OpenTelemetry, join the agent's trace:

```json
"_meta": {
  "ahornblatt.io/run": "run-3f9a…",
  "ahornblatt.io/context": "context-…",
  "ahornblatt.io/task": "task-…",
  "ahornblatt.io/turn": "t1",
  "traceparent": "00-<trace id>-<span id>-01"
}
```

`context` and `task` exist for a run started over A2A (`contextId`, `taskId`). Of the A2A `message.metadata` the caller sent, only the entries whose key starts with `ahornblatt.io/` (like `ahornblatt.io/turn`) are passed on as given; other keys stay in the run and never reach an MCP server; `run`, `context`, `task` and `traceparent` always win over a metadata entry of the same name. `traceparent` is there when the run is traced. Without any of it there is no `_meta`. Secrets never go into `_meta`: the Txn-Token stays a header, and every MCP server the agent calls sees the metadata, so send only what such a server may know.

### Typical errors

```text
…:/mcp_servers/files: MCP server needs exactly one of `command` (local) and `url` (remote)
…:/mcp_servers/files/transport: `transport` only applies to a remote MCP server with `url`
…:/mcp_servers/files/tools/2: tool name 'read_text_file' is used more than once (the other one is the … at …)
```

All tool names of a spec share one namespace: your own tools, MCP tools, sub-agents, search and
memory tools must not have the same name.

## Agents as tools: `agent_tools`

Instead of letting one agent do everything, you build a team: small, specialized agents, each with
its own spec, its own model and its own system prompt. A **coordinator** distributes the work by
calling the others like tools.

```json
{
  "spec_version": 1,
  "name": "coordinator",
  "model": { "provider": "ollama", "id": "qwen3.5:9b" },
  "system_prompt": "You coordinate requests to customer service. You pass bug reports on to create_ticket and translations into German to translator. Afterwards, briefly summarize the results for the user.",
  "agent_tools": {
    "translator": {
      "spec": "08-team/translator.json",
      "description": "Translates an English text into German"
    },
    "create_ticket": {
      "spec": "08-team/create_ticket.json",
      "description": "Turns a bug report into a ticket with title, priority and tags"
    }
  },
  "strategy": { "kind": "single_run" }
}
```

The file: [`examples/08-coordinator.json`](examples/08-coordinator.json). The two sub-agents are in
[`examples/08-team/`](examples/08-team/):
[`translator.json`](examples/08-team/translator.json) is a simple text agent,
[`create_ticket.json`](examples/08-team/create_ticket.json) returns a `Ticket` as in
[chapter 5](05-structured-data.md).

| Field | Meaning |
|---|---|
| key (`translator`) | name of the tool, lowercase like every tool name |
| `spec` | spec file of the sub-agent, relative to this spec |
| `description` | what the sub-agent is for; required with `spec`, because the model decides based on it |

This is how a sub-agent behaves:

- **Arguments:** if its `input` is text, the tool gets an argument `request` with the task. If its
  `input` is a type of its own, that type's fields are the arguments.
- **Result:** text comes back unchanged, a type of its own as JSON text.
- **Own history:** every call starts fresh, with the model and system prompt of its spec. It does
  not see what the coordinator has discussed so far – so write complete tasks.
- **Errors** of the sub-agent are shown to the model as tool errors, and it can react to them.
- Sub-agents may themselves have tools, MCP servers, knowledge and further sub-agents; ahornblatt
  loads everything at startup.

The specs of an agent and its local sub-agents (`agent_tools` with `spec`) form a tree, and one set
of rules holds for the whole tree in every command (`spec validate`, `spec build`, `tools lock`,
`spec run`, `spec serve`, `spec generate`):

- **The path rule.** A sub-agent's spec must be inside the directory of the root spec (the one you
  give the command): a path that leads out of it with `..`, or an absolute path, is an error
  (`sub-agent spec outside the agent's directory`). This way the whole tree can be copied into an
  image. Paths with `..` that stay inside the directory are fine.
- **Cycles** are errors, naming the chain: `sub-agents form a cycle: a.json → b.json → a.json`.
  `spec validate` reports them like a run does.
- **Diamonds.** If two agents name the same sub-agent spec, it is one sub-agent: read once, and at
  run time loaded once and shared by both parents – one set of MCP servers, one knowledge index.
- **One lockfile and one policy.** The `ahornblatt.lock` and the tool policy (`ahornblatt.toml`, or
  `AHORNBLATT_TOOL_POLICY`) next to the root spec cover every agent of the tree, so no sub-agent
  brings a laxer policy. The entries of a sub-agent's tool packages and git skills are in the root
  lockfile under `<spec path relative to the root's directory>#<reference>`, for example
  `agents/writer.json#ghcr.io/acme/tools/math:1.0`; entries of the root spec keep the plain
  reference. A `ahornblatt.lock` next to a sub-agent's spec is not used (a warning says so).
  `spec build` and `tools lock` cover the sub-agents, too. An entry that no agent of the tree uses
  any more (say, after you removed a sub-agent) is stale: `--locked` fails and names it, without
  `--locked` the entry is dropped from the lockfile.
- A remote sub-agent (`url`) is a leaf: it has no spec files, no signature check.

`spec validate` checks the whole tree. Errors in it are shown with the sub-agent's file name:

```bash
ahornblatt spec validate docs/user-guide/examples/08-coordinator.json
```

A run, roughly:

```bash
ahornblatt spec run docs/user-guide/examples/08-coordinator.json \
  "When paying with PayPal, only a blank white page appears. Please also provide this in German for our service provider."
```

```text
I created a ticket: "Blank white page when paying with PayPal" (priority 1, tags: payment,
paypal, checkout). In German for the service provider: "Beim Bezahlen mit PayPal erscheint nur
eine weiße Seite."
```

With `--events` you can see when the coordinator calls which sub-agent.

## Remote agents via A2A

**A2A** (Agent-to-Agent) is an open protocol through which agents of different frameworks give each
other tasks. Every ahornblatt agent that you start with `spec serve` is reachable through it
([chapter 9](09-operations.md)) – and conversely, your agent can use remote A2A agents as
sub-agents. Instead of `spec` you then specify `url`:

```json
{
  "spec_version": 1,
  "name": "requester",
  "model": { "provider": "ollama", "id": "qwen3.5:9b" },
  "system_prompt": "You pass questions about the house rules on to caretaker and repeat its answer.",
  "agent_tools": {
    "caretaker": {
      "url": "http://127.0.0.1:8080",
      "headers": { "Authorization": "Bearer ${CARETAKER_TOKEN}" }
    }
  },
  "strategy": { "kind": "single_run" }
}
```

The file: [`examples/08-a2a.json`](examples/08-a2a.json).

- `url` is the agent's base address (ahornblatt then loads `/.well-known/agent-card.json`) or directly
  the address of its **agent card** – the agent's self-description.
- `headers` works as with MCP, `${VAR}` included.
- `description` is optional here; if omitted, ahornblatt takes the description from the agent card.
- Every call is a new, separate message without a remembered conversation history. If the remote
  agent asks a follow-up question, it comes back as the result, and the model can respond to it.
- If the agent card offers streaming (`capabilities.streaming`, always the case for ahornblatt
  services), ahornblatt fetches the answer piece by piece. Long tasks then do not abort after ten
  minutes at the read timeout: it applies only between two signs of life from the agent.
- A call is tried again, at most twice (three attempts in all, waiting about 0.5 s and 1.5 s, never
  more than 5 s in total), when it certainly did not reach the agent's work: no connection, a
  refused TLS handshake, HTTP 502/503/504, or 429 (a `Retry-After` is honoured if it fits). Each
  retry is a line on stderr. Anything else is not repeated, because the agent may already have
  run: a 500, a JSON-RPC error, a timeout, or a connection that closes while the agent answers
  (the error then says `not retried because the call may already have run`; this happens when
  the remote agent is restarted during the call).

To try it out, start the knowledge agent from [chapter 7](07-conversations-and-knowledge.md) as a
service and call it in a second terminal:

```bash
AHORNBLATT_SERVER_TOKEN=secret ahornblatt spec serve docs/user-guide/examples/07-knowledge.json
CARETAKER_TOKEN=secret ahornblatt spec run docs/user-guide/examples/08-a2a.json \
  "May I leave my bike in the stairwell?"
```

The answer is roughly: `No, bicycles belong in the bicycle cellar – the stairwell is an escape
route.`

### Securing the connection with SPIFFE

For an agent of your own cluster, `auth.spiffe` replaces the bearer token. The URL is the target's mTLS port over `https`; with a target behind an ingress that ends TLS, use `jwt`:

```json
"agent_tools": {
  "reviewer": {
    "url": "https://reviewer.reviewer.svc:8443",
    "auth": { "spiffe": { "id": "spiffe://agentswork.de/ns/reviewer/sa/reviewer" } }
  },
  "archivist": {
    "url": "https://archivist.example.com",
    "auth": { "spiffe": { "mode": "jwt", "audience": "archivist" } }
  }
}
```

The called agent needs `AHORNBLATT_SPIFFE=1` and a callers file that names your agent (`AHORNBLATT_SPIFFE_USERS`); in a cluster `ahornblatt-k8-ops agent allow reviewer --from <your agent>` does both the file and the NetworkPolicy. Mind that the agent card of the target is fetched while your agent starts, so a target that cannot be reached stops your agent at start.

A wrong `id` and an unreachable port look different:

```text
A2A over HTTP: TLS handshake with https://reviewer.reviewer.svc:8443/.well-known/agent-card.json failed: the server is spiffe://agentswork.de/ns/reviewer/sa/reviewer, expected spiffe://agentswork.de/ns/intruder/sa/intruder; the call was not executed
A2A over HTTP: no connection to https://reviewer.reviewer.svc:8443/.well-known/agent-card.json (refused or given up after 30 s); the call was not executed
```

The first names the identity the server really has: set `id` to it. The second means the port is not reachable (agent not deployed, or a NetworkPolicy keeps the caller out). See [chapter 9](09-operations.md#agents-calling-agents-with-spiffe), [chapter 13](13-setting-up-a-cluster.md#letting-agents-call-each-other) and the reference ([`auth.spiffe`](reference-spec.md#authspiffe-in-agent_toolsid-and-mcp_serversid)).

### Another harness of the workspace (`harness:<name>`)

When both agents are harnesses of one workspace ([chapter 13](13-setting-up-a-cluster.md#from-a-harness-file---harness)), name the target by its harness instead of typing its cluster address:

```json
"agent_tools": {
  "billing": { "url": "harness:billing", "description": "Answers billing questions" }
}
```

The spec stays free of cluster details. `ahornblatt harness generate` and the studio's generate resolve the reference into the project's copy of the spec (`build/<name>/`, the files you wrote are not changed): the URL becomes `https://<cluster name>.<namespace>.svc:8443` of the target (its name and namespace as in [chapter 13](13-setting-up-a-cluster.md#the-agents-name-in-the-cluster-and-its-owner) – with `name_prefix`, `cluster_name` and `namespace` applied) and `auth.spiffe` expects the target's identity `/ns/<namespace>/sa/<cluster name>` in the trust domain of the calling agent (the same cluster); the agent completes the trust domain from its own SVID when it starts. `headers` are not allowed; `auth.spiffe` may be left out or give the target's full `id` (it must match).

An unknown harness name, a harness that is the caller itself and a name that is no DNS label are errors at the entry's `url` (in the studio's validation, in `ahornblatt harness generate`). `spec generate` and `agent deploy --spec` refuse a spec with a `harness:` reference ("cannot be resolved outside a workspace"); generate or deploy it through its harness. **Running it locally** – the studio's Run, `spec run`, `chat`, `serve` and `mcp` – works when the spec lies in a workspace (a folder tree with a `*.harness.json`, below the `ahornblatt.toml` or the git root): the reference then stands for the target harness's root spec as a local sub-agent, as if you had written `{ "spec": "<path of that spec>", "description": … }`, because the cluster address is not reachable from your machine. One line per entry says so on stderr (in the studio: a note in the run): `billing: harness:billing runs locally as a sub-agent (agents/billing/billing.json); deployed it is an A2A call to https://billing.billing.svc:8443`. The entry's `description` is kept, `auth` is ignored locally (the line says so), and a harness that refers back to the running one (A → B → A) is refused with `sub-agents form a cycle: …` at the entry's `url`. Outside a workspace `spec run` refuses the reference and says that inside a workspace the run uses the target locally. Allowing the call in the cluster (`agent allow`) is still done by hand; the deployment will do it automatically in a later step.

#### Types of a call to another harness

The types of the target are checked against its root spec (read from its harness; only that file) in the studio's validation, in `ahornblatt harness generate` and the studio's build, and on the Workspace tab. A flow step (an `agent` node, or a `for_each` whose body is an agent) that uses the entry declares the types it expects, and these must be the target's `input` and `output`, exactly as for a local sub-agent: `harness:billing (billing/billing.json) has the input type 'Invoice', but the node at /graph/nodes/0/params declares 'string'`. A call carries text only, so a flow step cannot pass or receive a typed value over A2A either: `harness:billing (billing/billing.json): an A2A call carries text only, but the node at /graph/nodes/0/params declares the input type 'Invoice'; declare 'string'` (a local run does not report this one, because there the target is a local sub-agent; deployed, the call would fail). Both are errors at `/agent_tools/<id>`. A target with a typed input is a warning for the model that calls the entry as a tool: `harness:billing (billing/billing.json) has the input type 'Invoice': over A2A the calling model sends it as JSON text in `request`, not as typed arguments`. Untyped (`string`) on both sides, or an entry that no flow step uses, is always fine.

### Typical errors

```text
…:/agent_tools/caretaker: sub-agent needs exactly one of `spec` (local) and `url` (remote, A2A)
…:/agent_tools/translator/description: local sub-agent needs a `description`
…:/agent_tools/Checker: 'Checker' is not a valid ID: allowed are lowercase letters, digits and '_', starting with a letter
```

## What do I use when?

| You want … | Use |
|---|---|
| a ready-made tool (files, Git, web, database) | an MCP server, locally via `command` |
| a service on the network with an MCP interface | an MCP server via `url` with `headers` |
| the same service or an agent inside your cluster, without a shared secret | `auth.spiffe` on the `url` entry |
| a subtask with its own prompt, model or tools | a local sub-agent via `spec` |
| an agent from another team or framework | a remote sub-agent via `url` (A2A) |
| only part of the flow with a different model or different tools, but in the same history | a subgraph ([chapter 6](06-subgraphs-and-planners.md)) |

## Key points

- `mcp_servers` names either `command` (+ `args`) or `url` (+ `headers` with `${VAR}`, and
  `transport`: `streamable_http` or `sse`) per server, and always the `tools` used; `resources: true` adds `<server>_list_resources` and
  `<server>_read_resource`.
- MCP servers run outside the sandbox with your permissions.
- `agent_tools` turns other agents into tools: locally with `spec` and a required `description`,
  remotely with `url` (A2A) and optional `headers`.
- `"url": "harness:<name>"` calls another harness of the workspace; the address and identity are filled in when the project is generated.
- Sub-agents work with their own, fresh history; argument `request` for text input.
- Inside a cluster with SPIRE, `auth.spiffe` on a `url` entry replaces the token: `mtls` with `id`, or `jwt` with `audience`.
- All tool names share one namespace.

Continue with [chapter 9: Operations](09-operations.md).
