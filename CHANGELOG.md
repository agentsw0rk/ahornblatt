# Changelog

Release notes of ahornblatt, newest first.

### Release 0.3.5

What is new:

- **Agent definitions (ADR-0143):** a spec can carry a `definition` (role, goal, working context, autonomy rules, acceptance criteria and a result contract), inline or as `definition_file` (`<id>.agent.json`, shared by several specs). The interpreter and generated crates render it deterministically into the system message and pin the task of every run; a strategy starts with the goal. With `definition.result` a run ends with a checked `AgentResult` (the node `report_result`, a ledger of finished tool calls, the event `result_checked`); `agent_starting` names the definition with id, version and sha256, and the agent span of OpenTelemetry carries it with the status of the checked result. A runtime stop (budget) of such a run ends with a typed `budget_exceeded` result instead of an error. A blocked run is saved and continued with a decision: `continue_with` in the interpreter and generated crates, `ahornblatt spec run <file> --continue <run-id> --decision <text>` on the command line (a blocked run prints its run id and the command), and over A2A as `INPUT_REQUIRED` (a decision continues the task), with `budget_exceeded` mapped to `FAILED`. New chapter 17 of the user guide with tested examples.
- **Per-tool approvals (ADR-0149):** the spec section `approval.tools` (tool names and `*` patterns, MCP tools included) marks tools that need a person's agreement. A run with checkpoints and no approver pauses at such a tool (`tool_approval_pending`) and continues on a decision (`tool_approval_decided`), also after a restart. On the command line `spec run --run-id` prints the pending calls and `--continue-approval <run-id> --approve|--reject` continues. Served agents show the pause over A2A as `TASK_STATE_INPUT_REQUIRED` with the pending call in a data part, and a data-part decision continues the task; generated services take part when `AHORNBLATT_RUNS_DIR` names a checkpoint directory.
- **Schedules (ADR-0148):** the harness file has a `schedules` section (name, cron, time zone, input, grant) that becomes Kubernetes CronJobs. `ahornblatt-k8-ops schedule apply|list` and `agent deploy --harness` apply them (`--schedule-image`); a studio deploy applies them after the rollout, pause suspends them, undeploy and remove take them along, and a suspend changed in the cluster is put back. The studio lists, applies and runs schedules through its API and draws them as nodes on the workspace canvas with their own inspector (they replace the unused cron node). The light mode lists schedules on the agent card and has the assistant tools `list_schedules`, `set_schedule`, `delete_schedule` and `run_schedule`, each asked first.
- **The studio assistant is an agent (ADR-0147):** the built-in assistant is gone; the chat talks to an assistant agent that `studio deploy` runs next to the studio (mTLS on port 8443 both ways, callers only the studio, an egress policy for DNS, the studio and its provider). New for agents in general: MCP server entries with `"tools": "*"` (or none) offer all tools of the server, listed again for every served run, in generated apps and services as well, and a `"*"` server that is down at the start no longer stops the agent; `${VAR}` in the `url` of MCP servers and A2A agents; an optional `timeout` on MCP server and A2A agent entries; `model.allowed` lets an A2A caller pick the model with `ahornblatt.io/model`; run id, context, task and message metadata reach MCP calls in `_meta`, and the A2A server hands `contextId`, `taskId` and message metadata to the run context. The studio also serves `/a2a` (SendMessage, SendStreamingMessage, GetTask, CancelTask, approvals as `INPUT_REQUIRED`) with an agent card for other clients with their own token, so a desktop app can connect to it. Deploy of the assistant workspace updates the running assistant's image (`studio deploy` keeps such an image, `--replace-assistant` goes back); `studio deploy --otel` sends traces of the studio and the assistant to one collector.
- **Agent definition in the studio:** a form for the definition in the expert inspector and on the light agent card, and the light assistant works one out in conversation (`get_definition` hands out a short interview guide, one `set_definition` call with all fields, one approval).
- **Delegation and identity:** run as the signed-in person in the studio (a Run as toggle, Test as on the light card, token exchange with the studio's workload identity), Entra sign-in with the device code in the Settings menu, Test in cluster and `test_deployed`, the studio's workload identity (`studio deploy --identity`, `identity allow|deny --studio`), `identity` in the harness, the delegation probe (`ahornblatt delegation-probe serve`, `ahornblatt-k8-ops delegation-probe install|remove|status`), `examples/delegation/entra-id-apps.sh` to register the apps in a real Entra ID, and strict Txn-Token checks. Trial is one module for trying an agent in the studio or in the cluster (ADR-0146).
- **Tool packages (ADR-0141 stages 3 to 5):** git catalogs (read-only copies in the workspace, update hints for newer tags, packages of a catalog added to a spec), studio-wide trusted keys with a settings dialog, `hosts_from_grant` in network declarations, `auth.spiffe` per host of a network grant, the package `github`, and the studio's GitHub token offered to git packages on the GitHub host only. The built-in `fetch` tool is removed (see below).
- **Errors and logs (ADR-0145):** one JSON log line per 4xx/5xx of the studio API with a request id (`x-request-id`, `error.request_id`, shown in the UI), upstream 502/503/504 answered as 424 so the reason passes Cloudflare, one OTLP span per API request, pod logs in Loki (Alloy values file), the workspace trace default `[harness] otel`/`otel_endpoint`, and `scripts/grafana-query.sh errors|loki|tempo`.
- **Light shell:** status bar with Entra, cluster and OpenBao token chips, pause and resume of an agent, the secure field of `request_secret`, and the template gallery and suggestions.
- **Podman, scripts and operations:** `scripts/studio-update.sh` and `scripts/build-studio-image.sh` work with Docker or Podman and check free disk space first (`BUILD_MIN_FREE_GB`); `studio-update.sh` has `--identity`/`STUDIO_IDENTITY=1`, builds the assistant image next to the studio and installs `ahornblatt-k8-ops` with cargo on Linux; `release.sh` works with Docker or Podman and deploys the studio with `STUDIO_OTEL` and `STUDIO_IDENTITY`; `studio-update.sh --with-builder` builds the matching builder image in the own cluster without GitHub; the export script prunes `Cargo.lock` of the excluded crates; the release notes moved from the README to this file; egress also matches the addresses of the cluster's own DNS (split DNS).
- **Approvals in the studio's test call (ADR-0149 stage 2):** the test call of an agent with `approval.tools` speaks A2A to the pod, so the pause is the durable one: the card shows each call's tool and arguments with Approve and Reject and a reason, in the expert studio and on the light agent card (`POST …/harnesses/{path}/test-call/{task}/approval`). `studio deploy` and `agent deploy` give such an agent a checkpoint directory (`--runs-dir /data/runs` or `AHORNBLATT_RUNS_DIR`) in its data volume; without a `data_size` volume a pod restart loses paused runs.
- **Worker agents (ADR-0142):** a worker is a harness (`mode: "worker"`) whose spec arrives with each task and runs once in a fresh session inside an envelope the operator wrote (models with globs, built-in tools, tool packages and catalogs, network hosts, credentials, agent tools, limits, concurrency and queue, sandbox class). `ahornblatt worker serve --envelope <file>` runs one (or a pool of envelopes), the tasks come over A2A as a data part or `/run`, every spec is checked by `admit` and a violation names its JSON pointer. `ahornblatt harness validate` checks a worker harness, `ahornblatt-k8-ops agent deploy --harness` deploys it (Deployment with `replicas`, ConfigMap, egress from the envelope, optional `runtimeClassName`). Per-task tool packages come from signed git catalogs (SSH tag signature, module digest from the signed tag annotation, per-pod cache; release tool `ahornblatt-tools release` and a CI template), the workspace tool policy goes into the pod, and a caller reaches a worker with `agent_tools` entries that have `worker_spec` (checked against the envelope by `spec validate` and `harness generate`).
- **Workers in the studio:** the agent type Worker in + Agent, an envelope panel with live checks at JSON pointers, a test task that runs `admit` before anything is sent, deploy from the studio (no image build; `409 no_image` on a development studio without `image` or `schedule_image`), signers copied from the studio-wide trusted keys into `allowed_signers` (a name that is unknown or has two different keys is refused), and worker edges for `worker_spec` on the canvas with the used-by report on rename and delete. The light shell does not list workers.
- **Docs:** ADR-0141 to ADR-0149 and their features in the catalog, user guide chapters 14, 16, 17 and 18.

Changed behaviour when you upgrade:

- **Breaking:** the built-in `fetch` tool and `builtin_tools.fetch` (`allowed_hosts`, `allow_http`, `headers`, `auth`) are removed. Use the tool package `fetch` of `agentsw0rk/ahornblatt-tool-packages` with a network grant; a spec that still has `builtin_tools.fetch` is refused with a message naming the package. The Cargo feature `fetch` is now `knowledge-urls`.
- **New cluster rights:** the studio's ClusterRole gets `batch/cronjobs` (get, list, create, patch, delete) and `get` on `node.k8s.io` `runtimeclasses` (the studio's worker deploy checks the sandbox class). Run `ahornblatt-k8-ops studio deploy` once to apply them.
- **New setting `[harness] schedule_image`:** the ahornblatt CLI image that the CronJobs of a harness's `schedules` run. A released version defaults to `ghcr.io/agentsw0rk/ahornblatt:<version>`; a `-dev` version has no default, and applying schedules answers `schedule_image_missing` until it is set (`ahornblatt-k8-ops` takes `--image`/`--schedule-image` instead).
- **The type name `AgentResult` is reserved** in specs: it may only be the result type of a `definition` (a spec that declares its own type of this name is refused). With `definition.result` the `output` must be `string` or `AgentResult`, and the default `string` becomes `AgentResult`.
- **Rust API:** `AgentRun::run` now requires `O: Serialize + DeserializeOwned + Send` (it was `Serialize + Send`).
- **New events and fields:** `agent_starting` has a `definition` object (id, version, sha256) for agents with a definition, and there are the new events `result_checked`, `tool_approval_pending` and `tool_approval_decided`; consumers of run events should accept them.
- **`AHORNBLATT_RUNS_DIR`:** a generated service keeps A2A tasks that wait for an approval or a decision (`INPUT_REQUIRED`) across a restart only when this directory (relative to `AHORNBLATT_DATA_DIR`) is set.
- **The studio has no built-in assistant:** the chat needs the assistant agent; without one the chat answers `409 no_assistant_agent`. Redeploy the studio with `studio deploy` (it deploys the assistant next to the studio unless `--no-assistant` is given; `scripts/studio-update.sh` builds both images). Model keys stay in the studio only for preview runs.
- **`studio secret set a2a-token`:** the studio serves `/a2a` and its agent card only with an A2A token (`--a2a-token` or the optional `AHORNBLATT_STUDIO_A2A_TOKEN`). In the cluster: `printf '%s' "$A2A_TOKEN" | ahornblatt-k8-ops studio secret set a2a-token`, then restart the studio, which reads it at its start; a studio deployed before this needs one more `studio deploy` first. The token must differ from the MCP token and the assistant token, or the studio refuses to start.
- **`scripts/studio-update.sh` on Linux** installs `ahornblatt-k8-ops` with `cargo install` into `~/.cargo/bin` (toolchain `RUST_TOOLCHAIN`, default 1.99). Use `--identity` (or `STUDIO_IDENTITY=1`) if the studio uses "Run as <name>", because a deploy without it removes the studio's connection to the identity service. Both update scripts now stop when less than `BUILD_MIN_FREE_GB` (default 30) are free.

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

- `[harness] otel` and `otel_endpoint` in `ahornblatt.toml` switch traces on for every harness without an `observability` section (ADR-0145); pod logs reach Grafana through Alloy (user guide, "Logs in Grafana")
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
