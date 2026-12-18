# 18. Worker agents

A **worker** is a service whose agent comes with every task. The caller sends a spec and an input; the worker runs the spec **once, in a fresh session**, returns the result and forgets everything: no conversation, no memory, no files, no checkpoints. What a task may do is bounded by an **envelope** that the operator wrote: the models, the tool groups, the hosts, the secrets and the limits a task spec may use. A task spec can only narrow the envelope.

Use a worker when many different jobs run on shared compute (a cron job, another agent, a script) and each job should start clean, so that context from one task never steers the next. Use `ahornblatt spec serve` when one agent serves many requests.

> Stages 2 and 3 of [ADR-0142](../adr/0142-worker-agents.md): `ahornblatt worker serve` runs one worker process (or a pool of envelopes), the harness mode `worker` deploys it ([below](#deploying-a-worker)). Tool packages that are fetched per task, `worker_spec` calls between agents and the studio ([below](#in-the-studio)) are described further down.

## The envelope

The envelope is a JSON file. Everything you leave out is refused. This one lets tasks use any Ollama model and the file tools, gives them no network and no secrets, and bounds each task:

```json
{
  "models": ["ollama:*"],
  "builtin_tools": ["think", "file"],
  "limits": { "max_steps": 20, "max_tool_calls": 20, "max_duration_s": 120 },
  "concurrency": 2,
  "queue": 4,
  "max_spec_bytes": 65536
}
```

(`examples/18-worker/envelope.json`). The fields:

| Field | Meaning |
|---|---|
| `models` | `provider:id` patterns, `*` in the id matches any run of characters: `anthropic:claude-sonnet-*`. Every model of the spec (also fallbacks and the models of nodes) must match one. |
| `builtin_tools` | tool groups a task may use: `think`, `todo`, `kv`, `git`, `file`, `command` (also needs `allow.command`). `user` is never admitted: there is no human at a worker. |
| `tool_packages` | tool packages the worker has locked at start (below); a task uses one by repeating the entry |
| `network.allowed_hosts` | the ceiling for every host a task names (grants, MCP servers) |
| `credentials` | names of environment variables a task may name as `${NAME}`; a task never carries a value |
| `agent_tools` | `agent_tools` targets a task may call |
| `allow` | dangerous features, all off: `code`, `self_tools`, `command`, `mcp_stdio` |
| `limits` | ceilings: `max_cost`, `max_tokens`, `max_steps`, `max_tool_calls`, `max_prompt_tokens`, `max_duration_s` |
| `concurrency`, `queue` | tasks that run at once in this process, tasks that wait for a slot |
| `max_spec_bytes` | the largest task spec (serialized JSON), default 65536 |
| `log_specs` | write the task spec into the audit line (default: only its hash) |

`ahornblatt worker serve` refuses an envelope that fails its own checks and names every problem with a JSON pointer.

## Starting a worker

```sh
ahornblatt worker serve --envelope envelope.json --addr 127.0.0.1:8080
```

The worker serves `POST /run`, `POST /run/stream` (SSE), A2A (`POST /a2a`, `GET /.well-known/agent-card.json`) and `GET /health`. Authentication is that of `spec serve`: the token in `AHORNBLATT_SERVER_TOKEN`, `--users`, SPIFFE callers (`--spiffe`); without any of them only local addresses are served. The name of the envelope is the file name without `.json` (or `--name`). Credentials: the process gets only the secrets of the envelope's `credentials` in its environment.

## Sending a task

A task is the same JSON for `/run` and for A2A:

```json
{
  "spec": { "spec_version": 1, "name": "summarize",
            "model": { "provider": "ollama", "id": "qwen3.5:9b" },
            "system_prompt": "Summarize the text in two sentences.",
            "strategy": { "kind": "single_run" } },
  "input": "ahornblatt runs agents from JSON specs ...",
  "context": { "messages": [], "files": [] },
  "limits": { "max_cost": 0.10 }
}
```

(`examples/18-worker/task.json`; `envelope` and `context` may be left out.)

```sh
curl -s http://127.0.0.1:8080/run \
  -H "Authorization: Bearer $AHORNBLATT_SERVER_TOKEN" \
  -H 'Content-Type: application/json' -d @task.json
# { "output": "…", "task_id": "task-…", "usage": {…}, "cost": … }
```

Over A2A the task is the `data` part of the message of `SendMessage` (the answer is the artifact `answer` of a completed task) or `SendStreamingMessage` (task, artifact updates, final status):

```json
{ "jsonrpc": "2.0", "id": 1, "method": "SendMessage",
  "params": { "message": { "messageId": "m-1", "role": "ROLE_USER",
      "parts": [ { "data": { "spec": { … }, "input": "…" }, "mediaType": "application/json" } ] } } }
```

- `context.messages` is the only history a task gets (messages as in the chat history); `context.files` are attachments (`{ "media_type", "data" | "url" }`, as for `spec serve`).
- A `contextId` (A2A) or `context_id`/`conversation_id` (`/run`) is refused with `worker_tasks_have_no_context`: a worker keeps no conversation. Send the history in `context.messages` instead.
- `limits` of the task are lowered to the envelope (`min`). `max_duration_s` is the wall clock of the task: a task that runs longer is stopped and cleaned up (`/run`: 504 `max_duration_exceeded`).
- A task that names an `envelope` must name the one of this worker. A process that serves several envelopes (`--envelope a.json --envelope b.json`, a pool) picks the envelope by that name; the name may be left out only when it serves exactly one. An unknown name (`unknown_envelope`) or a missing one (`envelope_required`) is refused before `admit` and before any model call, with an audit line. Each envelope of a pool keeps its own limits, `concurrency`, `queue` and task directories.

## What a refused task looks like

Before any model call the worker checks the spec against the envelope (`ahornblatt_spec::admit`). A spec outside it fails with the list of violations, each with the JSON pointer of the place to change:

```json
{ "code": "admit_refused",
  "error": "admit_refused: the task spec is outside the envelope (1 violation)",
  "violations": [ { "pointer": "/model", "message": "…" } ], "task_id": "task-…" }
```

`/run` answers 422; over A2A the task is `TASK_STATE_FAILED` and the status message has a data part `{ "error": { "code", "message", "violations" } }`. Other outcomes:

| Outcome | `/run` | A2A |
|---|---|---|
| malformed task, `contextId`, unknown envelope | 400 with `code` | JSON-RPC error -32602, `error.data.code` |
| outside the envelope, too large | 422 | `TASK_STATE_FAILED` with the violations |
| no free slot and the queue is full | 503 with `Retry-After` | `TASK_STATE_REJECTED` |
| over `max_duration_s` | 504 | `TASK_STATE_FAILED`, `max_duration_exceeded` |
| the run failed | 500 | `TASK_STATE_FAILED` |

## Concurrency, files and secrets

`concurrency` tasks run at the same time; up to `queue` more wait; the next is rejected as busy. Each task gets its own temporary directory as the root of the file tools (a spec cannot choose `builtin_tools.root`); the directory is deleted when the task ends, also when it times out. A task names secrets as `${VAR}` for names in the envelope's `credentials`; the values never appear in results, events or audit lines (they are replaced by `***`).

## Tool packages of the envelope

Tool packages in the envelope's `tool_packages` are resolved from the envelope's own lockfile `ahornblatt.lock` next to the envelope file (`--locked`; signatures as your tool policy requires) when the worker starts, so a missing or changed lock stops the worker, not a task. A task uses a package by an entry equal to the envelope's.

## Packages per task: `package_catalogs`

A task can also bring a package that is not preloaded, if the envelope allows the repository:

```json
"package_catalogs": [ { "git": "https://github.com/acme/tool-packages", "signers": ["acme-releases"],
                        "packages": { "atlassian": "^1" } } ],
"network": { "allowed_hosts": ["*.atlassian.net"] },
"credentials": ["ATLASSIAN_API_TOKEN"]
```

and the task spec lists `{ "git": "https://github.com/acme/tool-packages", "path": "atlassian", "tag": "atlassian-v1.2.0" }` in `tool_packages`. The worker accepts it only when

* the repository, the package name and the tag version are inside the catalog (otherwise the task is refused with a pointer, nothing runs),
* the tag is an **annotated tag with an SSH signature** of one of the `signers`, whatever your tool policy says (an unsigned or lightweight tag is never accepted), and
* the module it downloads has the SHA-256 digest that the signed tag message names.

Put the keys that the names stand for in a file `allowed_signers` next to the envelope, one line per key: `acme-releases ssh-ed25519 AAAA…`. The worker does not start without it. (`ahornblatt-k8-ops agent deploy --harness` puts exactly this file into the pod; the studio can also take the keys from its studio-wide trusted keys, see [In the studio](#in-the-studio).) The tool's network is what the package declares, cut by the task's grant and by the envelope's `network.allowed_hosts`; credentials come only from the envelope's `credentials`. Verified modules are cached per pod (`package_cache`: `max_bytes`, `max_packages`, `max_module_bytes`, `fetch_timeout_s`, `compile_timeout_s`); several tasks that want the same tag share one download, and the tag is verified again on every task. When anything fails (signature, digest, timeout, unreachable host) the task fails with the code `package_unavailable` (HTTP 502); the worker keeps serving. The pod's egress policy allows the catalog's git host and the host of the modules (by default the release downloads of the same repository; `module_url` in the catalog names another one).

### Publishing a package for workers

In the package repository, `ahornblatt-tools release <dir> --path <folder in the repository>` builds the module exactly like `tools pack` (set `SOURCE_DATE_EPOCH` for reproducible builds) and writes `release/assets/<package>-<module>.wasm` and `release/tag-message.txt` with one `ahornblatt-module: <path>/<module>.wasm sha256:<hex>` line per module. Upload the assets as release assets and create the annotated tag `<package>-v<version>` with that message, signed with an SSH key (`git tag -s -F release/tag-message.txt …` with `gpg.format ssh`). `ahornblatt-tools release --workflow` prints a CI workflow that does all of it.

## Observability and the audit line

The task ID is the run ID and the A2A task ID. The events of the run (`agent_starting`, with `--events`) and the spans (with `--otel`) carry `worker.task_id`, `worker.envelope` and `worker.spec_sha256`, and a `traceparent` of the caller is continued. Every task, also a refused one, writes one JSON line to stderr:

```json
{"event":"worker_task","time":"2026-12-15T09:00:00Z","task_id":"task-…","caller":"spiffe://…","envelope":"envelope",
 "spec_sha256":"…","admit":{"verdict":"admitted","violations":[]},"packages":[],"cost":0.002,"outcome":"completed"}
```

Tasks with per-task packages also have `"released": [{ "git", "path", "tag", "commit", "modules": { "<path>/<module>": "<sha256>" }, "signer", "cached" }]`, and the steps (verified, downloaded, cache hit, evicted) are extra JSON lines `worker_package` and `worker_package_step` on the same stream. The spec itself is only in it with `log_specs: true`. Outcomes: `completed`, `refused`, `rejected_busy`, `timed_out`, `failed`.

## Calling a worker from an agent

An agent calls a worker like any other agent over A2A: an entry of `agent_tools` whose `url` is `harness:<worker>` ([chapter 8](08-external-tools-and-agents.md#another-harness-of-the-workspace-harnessname)). A worker has no spec of its own, so the entry brings one, **a spec file of the caller's own tree**:

```json
"agent_tools": {
  "digest": {
    "url": "harness:digest",
    "worker_spec": "digest-task.json",
    "description": "Summarises a text in two sentences; pass the text as the request."
  },
  "pooled_digest": {
    "url": "harness:pool",
    "envelope": "digest",
    "worker_spec": "digest-task.json",
    "description": "The same summary, run by the pool under the envelope digest."
  }
}
```

(`examples/18-worker/caller.json`, `digest-task.json`, `caller.harness.json`.) The model sees an ordinary tool with one argument, `request`. Every call sends a task to the worker: the file `digest-task.json` inline as `spec`, the `request` as `input` (when the spec's `input` type is not `string`, the request must be the JSON of that type), and `envelope` when the entry names one. The worker admits the task like any other, runs it in a fresh session and returns the result as the tool's answer; a task it refuses comes back as a tool error with the violations. The caller cannot change the spec at run time: the model only chooses the input, and the file is the one that was checked.

- **`worker_spec`** is a path relative to the spec, below its folder (`..` and absolute paths are refused), and the file must be self-contained: the worker gets the document alone, so `tool_files` and `definition_file` are refused (write the content into the spec). It needs a `description`, like a local sub-agent, and `url` without `headers`. The file is an ordinary agent spec; `ahornblatt harness generate` copies it into the image (`app/`), so a deployed caller sends it without the source tree.
- **`envelope`** names the member of a pool whose envelope applies (a pool serves several); leave it out for a worker that serves one envelope. A name that is not a member is an error at `…/envelope`.
- **Checked before anything runs.** In a workspace (a folder tree with the `*.harness.json` files) `ahornblatt spec validate` and `ahornblatt harness generate` read the target harness, take its envelope (for a pool the named member's) and run the same `admit` as the worker does over the file. A violation is an error with the JSON pointer inside the file: `caller.json:/agent_tools/digest/worker_spec/model: outside the envelope 'digest': …`. A `worker_spec` on a target that is not a harness of mode `worker`, a missing or invalid file, an unknown pool member and a pool without `envelope` are errors as well. A fitting spec passes; the worker still checks every task when it arrives (the envelope may have changed since).
- **Locally** (`spec run`, `chat`, `serve`, the studio's Run, in a workspace) the spec file runs as a local sub-agent, with the same note on stderr as for any `harness:` entry; no worker is needed. Deployed, the same file is sent to the worker.
- **A worker's own tasks cannot use `worker_spec`**: `admit` refuses `worker_spec` and `envelope` in a task spec (a worker does not start workers and has no files to send). A worker may call another worker only by an `agent_tools` target of its envelope.
- The spec must be self-contained in what it uses at the worker too: the envelope's models, tool groups, network and credentials apply, so a spec that names a model the envelope does not allow is an error at validate time, not a failed call.
- The worker's address and SPIFFE identity are filled in like for every `harness:` entry; with an address of a worker outside the workspace (`"url": "https://…"` plus `worker_spec`) nothing can be checked at validate time, and the worker's own check is the only one.

## Deploying a worker

A worker is a **harness mode**: a harness file with `"mode": "worker"` and the envelope in `worker` instead of a root spec ([ADR-0142](../adr/0142-worker-agents.md)):

```json
{
  "version": 1,
  "name": "research",
  "mode": "worker",
  "image": "registry.example.com/team/ahornblatt:1.0",
  "replicas": 2,
  "egress": true,
  "worker": {
    "models": ["ollama:*"],
    "builtin_tools": ["think", "file"],
    "credentials": ["GITHUB_TOKEN"],
    "network": { "allowed_hosts": ["api.github.com"] },
    "limits": { "max_steps": 20, "max_tool_calls": 20, "max_duration_s": 120 },
    "concurrency": 2,
    "queue": 4,
    "sandbox": { "runtime_class": "gvisor" }
  }
}
```

(`examples/18-worker/research.harness.json`). The image is **the ahornblatt CLI image**: a worker needs no generated project and no image build (`ahornblatt harness generate` says so), because the agents come with the tasks. `ahornblatt harness validate <file>` checks the file with every rule of the format and names each problem with a JSON pointer (`research.harness.json:/worker/concurrency: …`); a harness of mode `worker` has no `spec`, `strategy`, `schedules` or `data_size`.

```sh
ahornblatt-k8-ops agent add --harness research.harness.json
ahornblatt-k8-ops agent deploy --harness research.harness.json
ahornblatt-k8-ops agent deploy --harness research.harness.json --render   # the YAML, nothing written
ahornblatt-k8-ops agent undeploy research
```

`agent deploy` makes the objects of every agent ([chapter 13](13-setting-up-a-cluster.md#from-a-harness-file---harness)) and these:

- The Deployment runs `ahornblatt worker serve --envelope /etc/ahornblatt-worker/<name>/envelope.json --work-dir /work` with `replicas` pods, the same probes (`/health`), rolling update, resources (`resources` of the harness), mTLS and SPIFFE identity as every agent. The envelope is in the ConfigMap `ahornblatt-worker` (the file the CLI reads is the harness shape `{ version, name, mode, worker }`), its `ahornblatt.lock` too when the envelope lists `tool_packages` (put the lock next to the harness file; without it the deploy stops). It is a folder of its own, not `/etc/ahornblatt` where the credential sources are: the worker copies the lock beside an envelope into every task directory and must never copy the credentials there.
- `/work` is an `emptyDir` with a size limit of `1Gi`: the task directories live there and go with the pod; nothing else is writable that matters, and there is no data volume.
- **Secrets** are not environment of the Deployment. The values of the envelope's `credentials` come the way every agent gets its secrets: as variables of the agent's configuration, resolved from OpenBao when the process starts (`ahornblatt-k8-ops secret set research <key> --variable GITHUB_TOKEN`). `agent deploy` warns, naming the command, for a credential that no variable maps; the deploy goes on, and a task naming it finds nothing.
- **Egress** (`"egress": true`): the NetworkPolicy `ahornblatt-egress` allows the model providers of `models` (the default address of each provider), `network.allowed_hosts`, the URL entries of `agent_tools` (a `harness:<name>` entry is resolved like in an ordinary harness) and the package sources of `tool_packages` and `package_catalogs`, plus DNS, OpenBao and the trace collector as for every agent. Everything else is blocked. The flags and `[harness]` settings of [chapter 13](13-setting-up-a-cluster.md#limiting-what-an-agent-may-reach-egress) apply.
- **Sandbox class:** `sandbox.runtime_class` becomes `runtimeClassName` of the pod, as a second isolation layer around the process (gVisor, Kata). It is off by default. `agent deploy` checks that a `RuntimeClass` of that name exists in the cluster and stops before it writes anything otherwise: `the sandbox class 'gvisor' (sandbox.runtime_class) is not a RuntimeClass of this cluster: …`. The nodes must run the handler; ahornblatt does not install it. The studio's role needs `get` on `runtimeclasses` for its own deploy of a worker; `ahornblatt-k8-ops studio deploy` grants it, so an existing install needs `studio deploy` once more before it can deploy a worker with a sandbox class.
- `agent undeploy` removes the Deployment, the Service and the ConfigMap `ahornblatt-worker` as for any agent; the identity, the secrets and the callers stay.

`replicas` pods each run `concurrency` tasks at once, so the capacity is the product. Only synchronous and streamed tasks are reliable with several replicas (A2A `GetTask` answers on the pod that ran the task).

**Who may call.** The callers of a worker are those of any agent: `agent allow` / `agent deny` and the `harness:` references of other harnesses, the same ConfigMap and the same NetworkPolicy. For an agent that calls a worker (`worker_spec` above) nothing extra is needed: its `harness:<worker>` entry is a reference like any other, so deploying the caller admits it at the worker (the same SPIFFE rules and NetworkPolicy as for a call to any agent), and the caller's egress policy contains the worker's address. A worker that itself lists `harness:<name>` targets in the `agent_tools` of its envelope gets the same automatic grant at those targets when it is deployed. A restriction inside the envelope (`callers` per envelope) does not exist: every caller the agent admits may send any task that fits the envelope; the identity of the caller is in every audit line.

### A pool of envelopes

Several small envelopes of the same trust level can share one Deployment. A **pool** harness names other worker harnesses of the workspace; each task names the envelope it runs under (`"envelope": "digest"`, optional when the pool serves exactly one):

```json
{ "version": 1, "name": "pool", "mode": "worker",
  "image": "registry.example.com/team/ahornblatt:1.0", "replicas": 2,
  "pool": { "envelopes": ["research", "digest"] } }
```

(`examples/18-worker/pool.harness.json`, with the two harnesses it names beside it). The named files are ordinary worker harnesses; their own `replicas`, `image` and `egress` are ignored while they are served by a pool. The pod serves them all: its secrets, its NetworkPolicy and its environment are the **union** of the envelopes, which is wider than each one alone. So `ahornblatt harness validate` warns when the envelopes differ in `credentials` (the example does: `research` has `GITHUB_TOKEN`, `digest` none), and refuses a pool whose envelopes ask for different sandbox classes (the pods have one `runtimeClassName`) or that names a harness that does not exist, is not a worker harness or is a pool itself. A task that names an unknown envelope is refused before `admit`, with the names the pool serves.

Prefer one Deployment per envelope for envelopes that differ in trust; the pool is for many small ones.

## In the studio

ahornblatt studio ([chapter 16](16-ahornblatt-studio.md)) works with worker harnesses in the expert shell (the light shell lists no workers and cannot create one).

- **Create.** *+ Agent → New spec… → Worker* asks for a name (a DNS label) and writes `harnesses/<name>.harness.json` with `"mode": "worker"` and a starter envelope: the models of the studio's default provider (`<provider>:*`), the `think` tool, small limits (20 steps, 20 tool calls, 120 s), concurrency 2 and a queue of 4. There is no spec. Widen the envelope by editing the file; a pool is a harness file with `pool.envelopes`, written by hand.
- **Edit and inspect.** The harness opens in the file editor with the **worker panel** on its right. It shows the success line of `ahornblatt harness validate` for the saved file, the envelope or, for a pool, the members (a member that names no harness of the workspace is marked), the warnings (a pool whose envelopes differ in `credentials`), and the problems of the text in the editor, checked while you type, each with its JSON pointer (`/worker/models/0: …`, `/pool/envelopes/1: …`). The checks are the ones the command line uses, including the cross-file rules of a pool.
- **Check a task.** Paste the task spec as JSON, or name a spec file of the workspace, and press *Check against the envelope*: the studio runs `admit` locally, with the same rules and messages as the worker, and lists each place where the spec leaves the envelope with its pointer in the spec. Nothing is sent. A pool needs the name of the envelope.
- **Test call.** The *Test call* box of the panel sends the task and an input to the deployed worker through the same port-forward as an agent's test call (the server token stays in the studio). The task is checked locally first; a task outside the envelope is refused with `outside_envelope` and the pointers before anything reaches the cluster. The answer and the worker's events are shown as in any test call. A test needs the worker deployed (KUBERNETES tab) and ready.
- **Deploy.** *Deploy* on the KUBERNETES tab needs no build: a worker runs the ahornblatt CLI image. The image is the harness's `image`, else `schedule_image` of `[harness]` in `ahornblatt.toml`, else the published CLI image of the studio's release (`ghcr.io/agentsw0rk/ahornblatt:<version>`). A development build of the studio names none and answers `409 no_image` with this hint. Deploy renders the objects of `agent deploy --harness` (envelope ConfigMap, work directory, egress derived from the envelope with *Network* showing its targets, `runtimeClassName`) and refuses a sandbox class that the cluster does not have before it writes anything.
- **What the studio does not do for a worker.** *Generate*, *Build & push* and *Release* refuse it (there is no project to build), nothing is published to the project repository, and the Worker panel and the deploy are the only parts of the studio that know the envelope; the rest of the project steps stay with the CLI.
- **Worker edges.** A caller's `agent_tools` entry with `worker_spec` is shown as what it is: on the Workspace canvas a dashed edge `worker <tool> · <task spec file>` from the caller's agent to a **worker node** (teal, named after the harness; one node per worker, however many callers), and in the *Files* list of the caller the file has the role *task spec for worker <harness>*. A click on the worker node opens its harness file with the panel. Renaming or deleting the task spec file, or the worker harness file (or a folder with either), answers with the entries that used it, and the studio lists them (`<spec>, tool <tool>: sends the task spec <file> to worker <harness>` / `calls worker <harness>`). This is display and refactoring help only: nothing is rewritten, and what runs does not change. A plain `harness:<worker>` entry without `worker_spec` is still not drawn (the caller says the target is a worker).
- **Signers of the catalogs.** When you deploy a worker harness from the studio, each name under `package_catalogs[].signers` is resolved before anything is written: against the file `allowed_signers` next to the harness file and against the studio-wide trusted keys (*Settings → Trusted keys…*). A studio key is named by the comment after it (`ssh-ed25519 AAAA… acme-releases`; a key without a comment has no name and is never used). Only the names the envelope lists are copied into the `allowed_signers` of the pod, never the whole key set. A name found in neither place stops the deploy with its name; a name found in both with different keys stops the deploy too (the studio key does not override the file, nor the file the studio key) – make them the same or remove one; the same key on both sides is fine. Every key is checked as an SSH public key first. The Worker panel lists each name with where it resolves from (*from allowed_signers…*, *from the studio-wide trusted keys*, *in both*, *not found*, *defined differently*). The command line `agent deploy --harness` is unchanged: it uses the file next to the harness only.

## The tool policy in the pod

The tool policy of the workspace (the `[tool_packages]` table of the nearest `ahornblatt.toml` above the harness file) goes into the worker pod next to the envelope, both with `ahornblatt-k8-ops agent deploy --harness` and with the studio deploy (the studio adds its studio-wide trusted keys to the keys the policy names). Only the `[tool_packages]` rules travel, never `[credentials]` or `[harness]`; the key files the policy names (`oci_keys`, `git_allowed_signers`) travel with it. A workspace without `[tool_packages]` rules carries nothing.

What the worker does with it when it starts:

- The envelope's `tool_packages` are resolved from the lockfile through the loader, which applies the whole policy (registries, git hosts, signatures, network rules). A violation stops the start with the message of the policy.
- Each `package_catalogs[].git` must pass `allowed_git_hosts`; otherwise the worker does not start and the message names the envelope and the pointer (`/package_catalogs/0/git`).
- The policy file is copied into every task directory, so the packages of a task spec meet the same rules. A policy can only tighten: the tags of a catalog are always verified with the keys of `allowed_signers`, whatever the policy says.

For a local `worker serve`, a key file named by the policy must sit next to `ahornblatt.toml` (it is copied flat); a key in another folder stops the start with that message. `allowed_network_hosts`, `allow_insecure_http` and the network limits are carried along but apply only where the loader uses them (the envelope's own `tool_packages` and the packages of a task spec); the network of a per-task catalog tool is still decided by its package, the task's grant and `network.allowed_hosts` of the envelope.
