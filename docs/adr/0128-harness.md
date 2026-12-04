# ADR-0128: Harnesses – the boundary of a generated, deployable project

- **Status:** Accepted (2026-11-23; User, 2026-11-19: "approach the harness, the generation of the code with a
  Dockerfile, as a project – a box around the nodes in the studio with its own properties; several
  harnesses lead to several generated projects"; decisions H1–H4 as recommended; H5 2026-11-19: Kubernetes through `ahornblatt-k8-ops` with the harness file as input, no manifests in the project; H6 2026-11-19: the system level as an editor tab drawn with Rete, laid out by ELK without saved positions; H7 2026-11-19: a default image from a registry per workspace; H8 2026-11-19: the harness frame on the overview; H9 2026-11-19: one place to work – stage 1 without the System tab, stage 2 a workspace canvas; H10 2026-11-19: the workspace canvas, 2a select and edit in the inspector, 2b edit on the canvas; H11 2026-11-20: manifests after every build and deploy from the studio – amends decision 6, see the addendum; H12 2026-11-21: the name in the cluster and an owner per agent, see the addendum; H13 2026-11-23: A2A between harnesses, step 5, see the addendum)
- **Date:** 2026-11-19
- **Related:** ADR-0126 (studio, decision 2 "one harness is one spec", decision 5.2 deployment
  through `ahornblatt-k8-ops`), ADR-0115 (agent tree), ADR-0093/0096/0119 (generated service,
  `--dockerfile`, builder image), ADR-0120/0121 (`ahornblatt-k8-ops`, one agent, one namespace,
  `agent deploy`), ADR-0055/0101 (A2A sub-agents, `agent`/`for_each`), ADR-0123 (traces).

## Context
The studio treats "one harness as one spec" (ADR-0126), but the harness has no shape of its own:
there is no box on the canvas, no properties and no project that comes out of it. Everything needed
to make one exists separately:
- `spec generate --service --dockerfile` writes a crate with a `Dockerfile` that builds the agent
  tree offline on the builder image (ADR-0096);
- `ahornblatt-k8-ops agent deploy` runs an image or a spec in the agent's own namespace with
  identity, configuration and secrets (ADR-0121);
- the agent tree (ADR-0115) already knows which specs, code files, skills and packages belong to
  one root spec.

In AgentWeaver the harness box was exactly this boundary: everything inside it became one exported
project with a root `Dockerfile` and Kubernetes manifests, and several harnesses on one canvas gave
several projects. Its properties were a name (DNS label), the backend, the port, the Docker base
image, a skill registry and OpenTelemetry settings.

What ahornblatt lacks is a description of **how** an agent tree is packaged and run – which is not
part of what the agent does, and so does not belong in the spec.

## Decision
1. **A harness file per harness (H1).**
   - A harness is described in a file of its own, `<name>.harness.json` (for example under
     `harnesses/`), which refers to its root spec by a path relative to the file.
   - The spec stays free of packaging and deployment details; one spec can be the root of several
     harnesses (for example a generated and an interpreted variant).
   - The file is a ahornblatt format, versioned (`"version": 1`) and read by the CLI as well as the
     studio, so a harness can be generated without the studio.
   - First draft of the content:
     - `name` – DNS label (a–z, 0–9, `-`, starts with a letter, at most 63 characters); it names
       the generated crate, the image, the Kubernetes namespace and service, and the A2A host;
     - `spec` – the root spec;
     - `mode` – `generated` (crate and image, the default) or `interpreted` (`spec serve` on the
       CLI image with the agent tree in a ConfigMap, ADR-0121 decision 1);
     - `service` – port, A2A port and base path (ADR-0093);
     - `image` – repository and tag of the image, builder image (ADR-0096);
     - `env` – values that are not secret; `secrets` – references to OpenBao, never values
       (ADR-0110);
     - `tracing` – export of traces (ADR-0123);
     - `replicas` and `resources`.
2. **A harness is one agent tree (H2).**
   - A box contains the root spec and its local sub-agents – exactly the prepared agent tree of
     ADR-0115. That is one crate, one image, one namespace (ADR-0120).
   - Independent agents are not grouped into one container; they get a harness each.
   - An edge from an agent in one box to an agent in another box is an **A2A call**: the caller's
     spec gets an A2A sub-agent whose URL is derived from the target harness's name and service at
     generation time.
3. **The generated project lives in the workspace (H3).**
   - Generating a harness writes `build/<name>/` in the workspace: the crate from
     `spec generate --service --dockerfile` (with its `Dockerfile` and `app/`). No Kubernetes
     manifests: see decision 6.
   - It is visible in the studio's file explorer, versioned with the workspace and can be
     downloaded as a ZIP.
   - Generating again replaces the folder completely; the folder is output, not a place for
     hand edits (a note file in it says so).
   - Several harnesses give several projects side by side.
4. **First step: box, properties and generation (H4).**
   - A new **system** level in the studio above overview and flow: all harnesses of the workspace
     as boxes (Rete frames, laid out by ELK as compound nodes like the subgraph frames of decision
     19 of ADR-0126), inside each its agents; a double click on an agent opens its overview.
   - (H9, User 2026-11-19, replaces H6) **One place to work, in two stages.** The split between the
     System tab and the spec's overview is given up. *Stage 1:* the System tab goes; a click on
     the harness frame of a spec's overview selects the harness, and the spec's inspector edits it
     (properties, Generate, Build & push, publish state); the workspace-wide parts – every harness
     with its state and problem, New harness, Generate all, GitHub, Kubernetes – are a side bar
     view **Harnesses** of the activity bar. *Stage 2:* a workspace canvas with every harness frame
     and its agent, resources and local sub-agents editable on one surface (the flow stays in the
     spec's tab), where the A2A edges of step 5 are drawn.
   - (H10, User 2026-11-19) **Stage 2, the workspace canvas.** An editor tab **Workspace** shows
     every harness as a frame around the overview of its root spec (agent, resources, local
     sub-agents – the same drawing and the same positions as the spec's overview, which stay in
     the spec's layout file); root specs without a harness stand outside the frames, marked "no
     project", with *New harness*. Only the frames' places are new: `.ahornblatt-studio/
     workspace.layout.json`. A double click on an agent opens its spec's flow. It is the start
     view of a workspace that has harnesses. *2a:* select a node or frame and edit it in the
     inspector (through the spec's document: undo and live sync as in the spec tab), move frames
     and nodes. *2b:* add, connect, park and delete resources on the workspace canvas itself.
   - (H8, User 2026-11-19) The harness is **also drawn where one works**: the overview of a spec
     that is the root of a harness shows a frame around the agent, its resources and its local
     sub-agents, titled with the harness's name (several names if the spec is the root of several
     harnesses); remote agents (`url`, A2A) stay outside. A click on the title opens the harness in
     the System tab; a spec without a harness offers *New harness* for itself. The System tab stays
     the view of all projects of the workspace (and of the A2A edges of step 5).
   - (H6, User 2026-11-19) The system level is an **editor tab of its own, "System"**, one per
     workspace and without a file, opened from the activity bar and the command palette; it is
     drawn with **Rete** like the overview and the flow (agents as nodes, harnesses as frames), so
     that the A2A edges of step 5 fit in. The boxes are **laid out by ELK every time**; their
     positions are not saved yet (a `.ahornblatt-studio/system.layout.json` comes when moving them is
     needed).
   - The inspector edits the harness's properties with the same validation as the CLI.
   - "Generate" (per harness and for all) writes the projects of decision 3; errors of the agent
     tree appear at the box.
   - Building the image and deploying with `ahornblatt-k8-ops` from the studio is the next step
     (ADR-0126 decision 5.2), with the harness file as its input.
5. **Layers.** The harness format, its validation and the generation live below the apps (the
   format next to the agent tree, the project writing in the generator) and get a CLI command; the
   studio backend only calls them.
6. **Kubernetes through `ahornblatt-k8-ops`, with the harness file as input (H5, User 2026-11-19).**
   - The project gets no `k8s/` folder. What `agent deploy` writes depends on the cluster: the
     namespace, service account and OpenBao role of `agent add`, the SPIFFE CSI socket, the
     `ahornblatt.toml` with the OpenBao mapping, a generated server token, `ahornblatt-callers` and the
     egress NetworkPolicy resolved through DNS. Static manifests could not be applied on their own,
     and rendering them in a second place would duplicate `deploy.rs`.
   - Instead `ahornblatt-k8-ops agent deploy --harness <file>` reads from the harness file what is
     given as flags today (the agent's name, and with later fields the image, ports, `--env`,
     tracing); `ahornblatt-k8-ops` stays the only program that writes cluster objects.
   - Harness fields are added with the deploy option they replace; a flag given next to
     `--harness` for the same setting is refused, so there is one source per value.
   - Extracting the object rendering into a shared crate, to show manifests in the project, stays
     possible later; it is not planned.
   - (H7, User 2026-11-19) **A default image from a registry per workspace.** Without `image` in
     the harness, the image is `<registry>/<name>:<ahornblatt version>`, with `registry` from the
     section `[harness]` of the nearest `ahornblatt.toml` – in the harness file's folder or a folder
     above it. Without such an entry there is no default and the image must be given. The port
     needs none: it is 8080 in the generated `Dockerfile` and in `agent deploy` alike, and the
     studio shows that in the empty field. Caveat: a rebuilt image of the same ahornblatt version
     keeps its name, so the Deployment does not change; a new build of an agent gets an `image`
     with its own tag (or a restart).


## Addendum H11 (2026-11-20): manifests after the build, deploy from the studio

Owner's decisions of 2026-11-20 (questions 1–6 of the discussion); they amend decision 6 ("no
manifests in the project"), keep its reason (what `agent deploy` writes depends on the cluster)
and resolve it the way decision 6 left open: the object rendering moves to a shared crate.

1. **One renderer, three uses.** The objects `ahornblatt-k8-ops agent deploy` writes today
   (Deployment, Service, Ingress, ConfigMaps, PersistentVolumeClaim, NetworkPolicies) are rendered
   by one library below the apps, from the harness and what is read from the cluster. It is used
   by (a) `ahornblatt-k8-ops agent deploy --harness … --render` (prints YAML, writes nothing),
   (b) the studio after a build (point 3) and (c) the studio's Deploy (point 4) and
   `agent deploy` itself – the same objects in every case.
2. **Profile "full" only:** SPIFFE mTLS, OpenBao, callers and egress NetworkPolicies as
   `agent deploy` does today; no reduced profile for clusters without SPIRE/OpenBao.
3. **YAML after every successful build, pinned by digest.** After *Build & push* succeeded the
   studio writes `build/<name>/k8s/` (one file per object, plus a short README naming the
   one-time preparation) with the image as `<repository>@sha256:<digest>` (the digest Kaniko
   reports). The folder is published with the project (ADR-0130), so it can also be applied with
   `kubectl apply` or by GitOps; a new build with the same tag changes the digest and so rolls
   out. *Generate project* removes the folder like the rest of the project; the next build writes
   it again.
4. **Deploy from the studio, with a log like the build's.** A *Deploy* button (enabled after a
   successful build) applies the same objects and shows a KUBERNETES tab in the bottom panel:
   every object created/updated/unchanged, then the rollout (pods, restarts, events, readiness)
   until ready or failed. Applying both ways (YAML and button) is intended.
5. **Not in the YAML, one-time preparation:** secret values are never rendered; the server token
   and every variable live in OpenBao and are only referenced. The OpenBao role and policy, the
   SPIFFE registration and the token are made once by `ahornblatt-k8-ops agent add <name>`
   (it also creates the server token from now on); *Deploy* never talks to OpenBao and refuses
   with that command as the hint when the agent is not prepared. (Amended by ADR-0131 decision 4:
   the studio talks to OpenBao only in the setup routes – token check, doctor and *Prepare* – with
   the OpenBao token of the cluster; Deploy stays free of OpenBao.)
6. **New harness fields, each replacing the flag it feeds (decision 6):**
   - `replicas` (default 1). More than one replica needs no writable data volume (the volume is
     ReadWriteOnce): with `data_size`/writable folders and `replicas > 1` the harness is refused;
     the strategy is `Recreate` with `data_size` and `RollingUpdate` (maxSurge 1, maxUnavailable 0) otherwise (ADR-0133 addendum 2026-11-24).
   - `resources`: `{ "cpu": "500m", "memory": "512Mi" }` (`--cpu`, `--memory`).
   - `data_size` (`--data-size`).
   - `ingress`: `{ "host": "agent.example.com", "tls_issuer": "letsencrypt", "class": "traefik" }`
     (`--host`; `tls_issuer` adds the `cert-manager.io/cluster-issuer` annotation and a TLS
     block with the Secret `<name>-tls`; `class` is optional, the cluster's default class
     otherwise). The Ingress reaches only the HTTP port, which needs the server token.
   - No `secrets` field: secrets come from OpenBao (ADR-0110).

Implementation notes, step 2 (2026-11-20): the renderer is the adapter crate `ahornblatt-agent-deploy` (pure `render(&DeployInput) -> Vec<Value>`, `yaml::to_yaml`, the reads of the agent tree, the callers and the egress policy); `agent deploy` is `prepare` (checks and reads) plus an apply that picks the rendered objects by kind and name, and `agent deploy --render` prints them as YAML and writes nothing. `ahornblatt-callers` is rendered only if it does not exist. The YAML is written by a small emitter (no library). The apply path also fixes the switch of a Deployment from `RollingUpdate` back to `Recreate` (the defaulted `rollingUpdate` is removed by a merge patch first; `FakeCluster` enforces the API server's rule). The egress policy is now read before the first write, not after the Deployment.

Implementation notes, step 3 (2026-11-20): *H11 step 3.* After a successful Build & push the studio parses `Pushed <repository>@sha256:<64 hex>` from Kaniko's log (`builds::pushed_image`; `digest` and `image` in the build record and the `finished` event; no line: the build still succeeds, nothing is written and the log says why) and writes `build/<name>/k8s/`: `manifests::manifest_files` renders with `ahornblatt_agent_deploy::harness::render_harness` from the harness and the facts `read_facts` reads from the cluster (namespace with the agent labels, `ahornblatt-config`, `ahornblatt-callers`), one `<nn>-<kind>-<name>.yaml` per object in apply order plus a generated `README.md`. An agent that is not prepared, or a cluster that cannot be read, is rendered with defaults (namespace = agent name, `default_config`, callers `{}`) and the README and the build log say so; a setting the objects cannot carry gives a README only. The studio never talks to OpenBao: the server token mapping is `ahornblatt_agent_deploy::config::token_mapping`, which `agent deploy`'s `ensure_token` and `--render` use as well (the two copies in `ahornblatt-k8-ops` are gone, as is its `parse_env`, now `ahornblatt_agent_deploy::env`). The folder is written and committed by the publisher's queue (`Publisher::write_kubernetes`), in the harness's turn, so it cannot interleave with a regeneration; the commit is `Kubernetes objects for <image>@<12 hex>`; a failing commit removes the folder again, so `ahornblatt_git::build_source` never meets uncommitted files written by the studio. A workspace without a project repository keeps the folder uncommitted (the log says so). *Generate project* and every later publish regenerate `build/<name>/` and remove `k8s/`, as decided. `finished` is sent after `k8s/` was handled and carries `kubernetes { folder, readme, files, published }`; the BUILD tab and the inspector show the pinned image and the folder with a button to its README. Writing `k8s/` never changes the state of the build.

Implementation notes, step 4 (2026-11-20): *H11 step 4.* `ahornblatt_agent_deploy::apply::apply` (the objects in order, each created/updated/unchanged/deleted; callers ConfigMap only if missing, the `RollingUpdate` to `Recreate` fix, a hand-edited NetworkPolicy put back, objects the render leaves out – agent ConfigMap, Ingress, egress policy – deleted if they existed) and `rollout::wait` (ready replicas, pods, fatal waiting reasons, recent Events of the pods, `/health`, `Ready`/`Failed`/`TimedOut`, a callback per step) moved out of `ahornblatt-k8-ops`, which keeps the OpenBao parts (`ensure_token`, `agent add`, the service account) and words its lines per object. The studio's `POST /harnesses/{path}:deploy` renders from `read_facts` with the image of the latest successful build that has a digest and answers `202 { deploy_id }`; refusals `no_kubeconfig`, `no_build`, `not_prepared` (names `ahornblatt-k8-ops agent add <name>`; also a configuration without the server token mapping), `deploy_running`. Events over SSE (`started`, `line`, `object`, `rollout`, `finished { succeeded|failed|timed_out, message }`). The studio skips `ahornblatt-config` (it belongs to `agent add`). Frontend: the KUBERNETES tab, Deploy in the inspector, the build panel and the palette. Deploys, like builds, are written to the studio's history (2026-11-22, ADR-0129): they survive a restart (one that was running is shown `interrupted`) and Deploy takes the image of the last successful build from it; reattaching to a running rollout is open.

Fix (2026-11-20): `agent add` itself ensures the server token (created if missing, kept if present, never printed) and the `AHORNBLATT_SERVER_TOKEN` mapping in the agent's configuration, as point 5 said; before, only `agent deploy` did, so the studio's Deploy still refused `not_prepared` after `agent add`. The studio's check is the pure `ahornblatt_agent_deploy::harness::prepared(&ClusterFacts)`.

Order of the work: (1) the harness fields with `agent deploy --harness`; (2) the shared renderer
and `--render`; (3) the YAML after the build; (4) Deploy and the KUBERNETES tab in the studio.


## Addendum H12 (2026-11-21): the name in the cluster and the owner of an agent

The agent's name is its identity in the cluster: label `ahornblatt.io/agent`, service account,
SPIFFE ID, OpenBao path `agents/<name>` and role `agent-<name>`, callers and (step 5) A2A URLs.
Until now it was the harness name, so two workspaces or projects with a harness `agent` were the
same agent: the second deploy replaced the first one's image and both shared its secrets, without
a warning. Owner's decisions of 2026-11-21:

1. **An owner per agent.** `agent add` and every deploy (`agent deploy`, the studio's Deploy)
   write the annotation `ahornblatt.io/owner` on the agent's namespace: the project repository
   (normalized, e.g. `github.com/<owner>/<repo>`) and the harness file's path in the workspace,
   `github.com/<owner>/<repo>#harnesses/agent.harness.json`. When the namespace names another
   owner, `add` and `deploy` refuse before writing anything and name that owner; `--adopt` (CLI)
   or a confirmed *Take over* (studio) replaces it. A namespace without the annotation (agents made
   before H12) is marked by the next `add`/`deploy`. Without a known project repository (CLI
   without one) the caller has no owner: it may deploy to an unmarked agent, never to a marked one
   without `--adopt`. Applying `build/<name>/k8s/` with `kubectl apply` bypasses the check (the
   namespace is made by `agent add`, which checks).
2. **The name in the cluster, separate from the project name.** The harness field
   `cluster_name` sets it; without it the name is `[harness] name_prefix` of the nearest
   `ahornblatt.toml` followed by the harness `name` (no prefix: the harness name, as before). The
   prefix is not applied to an explicit `cluster_name`. The optional harness field `namespace`
   sets the namespace (default: the cluster name), as `agent add --namespace` does. The result must
   be a DNS label of at most 63 characters (checked with the harness).
3. **The owner is the project repository** (stable across machines), not the local workspace id.
   Renaming an agent in the cluster makes a new agent (new identity, OpenBao path and callers);
   the old one is removed with `agent remove`.

Implementation notes, H12 (2026-11-21): *Name.* `Harness` has `cluster_name` and `namespace` (DNS labels, errors at `/cluster_name`, `/namespace`); `Harness::cluster_identity(name_prefix) -> ClusterIdentity { name, namespace }` in `ahornblatt-spec-model` is the one function (cluster_name, else prefix + name, else name; namespace field, else the cluster name; the combination must be a DNS label of at most 63 characters, so the prefix is a label start of `a-z0-9-` beginning with a letter: `check_name_prefix`). `harness_config` reads `[harness] name_prefix` (checked, errors name file and key) and returns the config's folder as `root`. The default image (`<registry>/<name>:<version>`), `build/<name>/`, the Dockerfile and the build Job keep the harness `name`; everything that is the agent in the cluster uses the identity: `agent add --harness` and `agent deploy --harness` (`harness::place`), `ahornblatt_agent_deploy::harness::render_harness(&harness, &identity, …)`, the studio's `k8s/` rendering with its README, and Deploy; `agent deploy --harness` refuses a harness whose `namespace` is not where the agent lives. A prefix is applied literally (`acme-` + `agent`). OpenBao: the role and policy `agent-<name>` and the path `agents/<name>` stay far inside OpenBao's limits for a 63-character name (no length limit applies to role or policy names; the PVC `<name>-data` and Secret `<name>-tls` are DNS subdomains, up to 253). *Owner.* `ahornblatt_agent_deploy::owner`: `OWNER_ANNOTATION`, `owner_value(repository, harness path)` and the pure `check_owner(current, caller, adopt) -> Result<OwnerAction, OwnedElsewhere>` (no owner on the namespace: `Set` if the caller has one; same: `Keep`; another owner or a caller without one on a marked namespace: refused naming the owner and `--adopt`; `adopt` replaces – which needs a caller owner, so `--adopt` without one is refused as well). The repository is normalized by `ahornblatt_git::normalized_repository` (`https`, `ssh://` and `git@host:path` remotes give `host/owner/name`, no credentials, `.git` or ssh port, host in lower case); the studio gives it `<github web>/<owner>/<name>` of the project repository setting, so both sides agree. CLI: the owner of `agent add|deploy --harness` is the `origin` of `<root>/build/<name>` if that folder exists, else of the checkout holding the harness file, none otherwise; the harness path is relative to the *workspace root* – the folder of the nearest `ahornblatt.toml`, else the top of the git checkout, else the harness file's folder (the studio uses the workspace folder, which is the same in the usual layout). `agent add <name>` has no owner unless `--owner` is given; `agent add` marks the namespace through its server-side apply (keeping the current owner in the object so the apply does not drop it), `agent deploy` and the studio through a merge patch before the objects are applied; the check comes before the first write (`agent deploy --render` refuses too). The studio refuses `409 owned_elsewhere` with `error.owner`; `POST …:deploy?adopt=true` replaces; the KUBERNETES tab offers *Take over* with `window.confirm`. *The owner's agent `agent`* (namespace `agent`, no annotation): the next `agent add`/`deploy` that has an owner marks it (no prompt, same agent, same identity); a caller without an owner leaves it unmarked and works as before.

H12 follow-up (2026-11-21): default resources, egress from the studio. Two owner decisions. *Default resources.* Measured on the owner's running agent pod (idle): about 0.2 millicores CPU and 4 MiB memory. When neither the harness `resources` nor `--cpu`/`--memory` gives a value the renderer (`ahornblatt-agent-deploy::objects`, so CLI and studio alike) sets requests `cpu: 50m`, `memory: 64Mi` and the limit `memory: 256Mi`, no CPU limit (constants `DEFAULT_CPU_REQUEST`, `DEFAULT_MEMORY_REQUEST`, `DEFAULT_MEMORY_LIMIT`). A given value is request and limit as before; with only `cpu` the memory defaults stay, with only `memory` the CPU request default stays and there is no CPU limit (the memory limit default applies only when memory is not given). The init container copies the container's resources. *Egress.* The harness field `egress` (bool, default false) is the source of `agent deploy --egress` (the flag next to it is refused, decision 6). `ahornblatt_agent_deploy::harness::gather_egress` derives the policy with the default `EgressOptions` from the spec tree next to the harness file, the harness `env` and the configuration's OpenBao address, with the cluster's Services and a `Resolver` (`StudioConfig::resolver`; the system resolver, a fixed table in tests); no `--otel` endpoint and no identity service (the harness renders neither). The studio's Deploy and `k8s/` include `ahornblatt-egress`; a policy that cannot be derived fails Deploy with 422 `invalid_harness` before the namespace is marked or anything is applied, and leaves `k8s/` with its README only. An external name that does not resolve is not an error (it is only port-restricted, as in the CLI). The form has the checkbox *Restrict egress (NetworkPolicy)*. Existing tests whose expectations changed: only those that asserted no `resources` on a deployment without `--cpu`/`--memory` (`k8-ops-app/tests/deploy.rs`).


**Note (2026-11-30): previous repositories, take over versus remove.** Owner's problem: after the project repository of a workspace was moved twice, every deploy was refused as `owned_elsewhere` (the namespaces named the first repository), and *Take over and undeploy* in the Kubernetes list only undeployed and left the mark unchanged – two near-identical buttons did opposite things. Decisions: (1) *Previous repositories.* The workspace stores the repositories it published to before (`github.com/<owner>/<name>`, no duplicates, never the current one; `previous_repositories` in its metadata and in `GET …/project-repository`). They are recorded when the project repository setting changes (`PUT …/project-repository`, `PUT …/deployment`, which includes the move of 2026-11-29 and the address `build/` was cloned from) and when an agent is taken over from a repository (3); going back to an earlier repository removes it from the list. (2) *Ours.* An owner mark that names a previous repository of this workspace counts as ours, whatever its harness path – the namespace is the agent name the harness defines, so the repository is enough. Deploy and prepare adopt such an agent without `adopt` and log one line `took over <agent> from <repository> (a previous repository of this workspace)` (a `line` event of the deploy, a `step` of kind `owner` and outcome `info` of the prepare); the cluster list shows it as `owner_state: previous_repository` (*ours (previous repository)*), and its undeploy needs no `adopt`. Marks of any other repository keep refusing. The command line has no workspace and is unchanged (`--adopt`). (3) *Take over is not Remove.* `POST …/cluster/agents/{namespace}:take-over` only merge-patches `ahornblatt.io/owner` to this workspace's owner for the harness that defines the agent (`409 no_harness` when none does; `400 no_project_repository`); nothing is deleted, and the old owner's repository becomes a previous repository, so its other agents follow. The list names that harness as `takeover_harness` for an agent owned elsewhere and the workspace's `repository`. *Remove* is the former *Take over and undeploy* (`:undeploy?adopt=true`) with a warning that says what is deleted. (4) *Older moves.* The list shows one banner per other repository that owns agents defined by this workspace's harnesses (*N agents of this workspace's harnesses belong to <owner/repo>. Take them over?*); it takes them over one by one with (3).

## Addendum H13 (2026-11-23): A2A between harnesses (step 5)

Owner's decisions of 2026-11-23 for step 5 (decision 2: an edge between agents of two harnesses is
an A2A call):

1. **A reference, not a URL, in the spec.** The caller's spec gets an `agent_tools` entry with a
   `url` that names the target harness, `"url": "harness:<harness name>"` (the `name` of the target's
   harness file in the same workspace). The spec stays free of cluster details; the reference is
   resolved when the caller's project is generated and when its objects are rendered: to
   `https://<cluster name>.<namespace>.svc:<mtls port>` of the target (H12 cluster name and namespace,
   the target harness's port settings) with `auth.spiffe` expecting the target's SPIFFE ID
   `spiffe://<trust domain>/ns/<namespace>/sa/<cluster name>`. The trust domain is the caller's own
   (same cluster); where it is not known when the project is generated, the generated service takes
   it from its own SVID at start. An unknown harness name, a target without a harness, or a target
   that is the caller itself is an error at the entry's pointer (validation in the studio, `ahornblatt
   harness generate`, `agent deploy --harness`). Outside a workspace (plain `spec run`) a
   `harness:` URL is refused with that message.
2. **Calls are allowed automatically.** Deploying a caller (`agent deploy --harness`, the studio's
   Deploy) grants every `harness:` target the call: the target's `ahornblatt-callers` gets the caller's
   SPIFFE ID and its NetworkPolicy the caller's namespace - what `ahornblatt-k8-ops agent allow` does.
   The owner rule (H12) applies: a target owned by another project is not changed (the deploy names
   it and continues without that grant; `--adopt` does not cover other agents). A target that is not
   deployed yet gets the grant when it is prepared (`agent add`) or deployed. Removing the edge and
   deploying the caller again withdraws the grant (`deny`) for targets of the same owner.
3. **The edge is an `agent_tools` entry with `url`** (above), with the usual `description` (the tool
   description the caller's model sees; default from the target spec's description/name). The
   workspace canvas draws such an entry as an edge from the caller's agent to the target frame's
   agent; drawing an edge between two frames creates it (one undo step), deleting the edge removes
   it. The Agents step of the deployment setup and the cluster overview show the grants.

Stages: (1) format, resolution and validation (spec model, agent tree, generator/host, studio
validation) with `harness generate`; (2) automatic grants in the shared deploy/apply code (CLI and
studio) and in `agent add`; (3) the canvas edges and the inspector.

Implementation notes, H13 stage 1 (2026-11-23): *Format.* `AgentToolSpec::target()` in `ahornblatt-spec-model` gives the distinct `AgentToolTarget::{Local, Remote, Harness}`; `parse_harness_reference` checks the name (DNS label). Validation (`ahornblatt-spec`): `InvalidHarnessReference` at `/agent_tools/<id>/url`, `HarnessReferenceWithHeaders` (`…/headers`), `HarnessReferenceAuth` (`…/auth/spiffe`: only a plain mTLS `id`, which must be the target's – checked when resolving). *Resolution.* One function in `ahornblatt-agent-tree` (`HarnessLinks`, below the apps, shared by the CLI, the host, the deployment's egress and the studio): the workspace is the folder of the nearest `ahornblatt.toml` (else the top of the git checkout, else the harness file's folder – `workspace_root`, moved from `ahornblatt-k8-ops`); every parsable `*.harness.json` below it (not in hidden folders, `build`, `node_modules`, `target`) is a possible target; `resolve(name)` gives `https://<cluster name>.<namespace>.svc:8443` and the path `/ns/<namespace>/sa/<cluster name>` from `Harness::cluster_identity(name_prefix)`. The mTLS port is `DEFAULT_MTLS_PORT` (8443), the constant `render_harness` puts into `DeploySettings` – a harness has no mTLS port field. Errors: unknown name (the known names are listed), the caller itself, an ambiguous name (two files). "A target without a harness" is the unknown-name case: the reference names a harness, not a spec. *Trust domain.* `auth.spiffe` supports an exact `id`, a list, or any ID of a trust domain, checked against the bundle by `ClientAuth`; the trust domain is a property of the cluster's SPIRE server that neither the workspace nor `harness generate` knows, and `agent deploy`/render are pure and read no trust domain for an interpreted tree. So the simplest correct option is the runtime one: the new field `auth.spiffe.id_path` (`/ns/<ns>/sa/<name>`) is the marker in the spec copy, and `ahornblatt_host::spiffe::client_auth` builds the exact `SpiffeMatch::Id` from `spiffe://<trust domain of its own SVID><id_path>` (no network call; the own SVID is already needed for the call). The target is exactly as strict as with a hand-written `id`, and the trust domain is never configured twice. An explicit `auth.spiffe.id` is kept if its path is the target's, else an error at `…/auth/spiffe/id`. *Where it applies.* `ReadOptions::harness_links`: with links the tree resolves the entries in the node's spec (`image_spec`, the embedded root) and in the copied documents (`image_document`, sub-agents in `app/`); the files you wrote are never changed. `generate_harness` (CLI and studio) reads with the links of the harness file; the egress derivation of `gather_egress` (studio Deploy and `k8s/`) gets them too, so the target's Service is a destination. Without links the tree has `Child::Harness` leaves, and `spec generate`, `run`/`serve` (loader), `AgentFiles::read` (`agent deploy --spec`) and `egress::derive` refuse them with `… cannot be resolved outside a workspace: run, serve or deploy the agent through its harness`. Studio: `POST /specs/validate` with a `path` adds problems at `/agent_tools/<id>/url` for an unknown harness or one whose root spec is the validated spec. *Not done in stage 1:* the ADR-0101 type check against the target's root spec (the `Harness` child is a leaf like a remote agent; cheap to add later with the target's spec read from its harness), the automatic grants (stage 2) and the canvas edges (stage 3); the doctor check of `caller_spec` knows `id_path` only as "no exact id" (no finding).

Implementation notes, H13 stage 3 (2026-11-23): *Drawing.* `lib/a2a-edges.ts` (pure) reads the `harness:` entries (`a2aCalls`); `workspaceDrawing` draws each as an edge `a2a:<spec>#<tool>` (`DrawEdge.a2a`, dashed, label `A2A <tool>`) from the caller's agent `output` port to the `input` port of the agent of the target's frame (harness name → valid harness file → its root spec → that spec's frame) and drops the entry's resource node; an entry that cannot be drawn (unknown harness, ambiguous name, the caller's own harness, root spec not loaded) is not an edge but raises the error count and the tooltip of the caller's agent. *Creating.* An agent Output dropped on an agent Input is refused by the socket classes, so `WorkspaceCanvas`' `refuse` routes it to `a2aConnection` (refusals: unknown node, not two agents, itself, target frame without a harness, entry exists, harness rooted in the caller), which gives caller, unique tool name and entry; `workspaceCanvasStore.addA2aCall` runs the spec store's `addA2aCall` on the caller's spec (`asEdit` label `add A2A agent <name>`). The selection kind `{ type: "a2a", tool }` (spec store, `lib/selection.ts`: pointer `/agent_tools/<tool>`) is selected by a click on the edge (`EDGE_SELECT_EVENT`) and removed by Delete, the edge's context menu or the inspector (`removeA2aCall`, `renameA2aCall`); `A2aForm` resolves the target with `resolveA2aTarget` (the rows of `GET /deployment/agents`, else `Harness::cluster_identity`'s rule without explicit values and mTLS port 8443) and shows the grant of the caller's last deploy (`grantOf`). No backend change. Browser check: `E2E_ONLY=a2a-edges`. *Not done:* the routing of an edge between frames is the generic one (a straight line that can cross other frames), the context menu entry was not exercised in the browser, no ADR-0101 type check of the call.

Implementation notes, H13 local runs (2026-11-23): *Bug.* The studio's Run (and `spec run`, `serve`) refused `harness:<name>` with "cannot be resolved outside a workspace": the loader read the tree without `HarnessLinks`, although the studio runs inside the workspace. *Decision.* A local run resolves `harness:<name>` to the target harness's root spec as a local sub-agent (as if the entry were `{ spec: <path>, description }`), because the cluster URL with mTLS is not reachable from a developer machine; generate and deploy keep the cluster resolution of stage 1. *Code.* `HarnessLinks::for_local_run(spec_file)` (workspace by the rule of stage 1 from the spec's folder; `None` without a harness file = outside a workspace) gives links in local mode; the read phase turns the entry into `Child::Local` (entry rewritten in the node's spec, `auth` and `headers` dropped, ADR-0101 types checked, specs of the whole workspace inside the boundary) and records `AgentTree::notes()`; `ahornblatt_host::agent_tree::read_for_run` is used by `AgentLoader::load_provisioned`, which prints the notes to stderr or hands them to `with_notice` (studio: a `notice` run event). *Cycles* A → B → A are refused by the existing node chain at the entry's `url`. The refusal outside a workspace names the local run.

Addendum H16 (2026-11-30): network targets and egress options (F14.42). *Problem.* `agent deploy --egress` derived the NetworkPolicy `ahornblatt-egress` from the spec tree, but the studio showed none of it, `--egress-strict`, `--cluster-cidr` and the DNS options had no place in the harness file or the workspace, and the studio's Deploy always used the k3s defaults, so a studio deploy and `agent deploy --harness` could differ. *Decision.* (1) The harness file gets the optional bool `egress_strict` (default false) **next to the existing bool `egress`** instead of turning `egress` into an object: released files carry `"egress": true`, and an object would have broken them (`deny_unknown_fields`, no `untagged`, ADR-0025). `egress_strict` without `egress: true` is refused at `/egress_strict`. (2) The workspace keys `[harness] egress_cluster_cidr` (a list of CIDR ranges), `egress_dns_namespace` and `egress_dns_selector` (`key=value`) of `ahornblatt.toml` are read by `ahornblatt_agent_tree::harness_config` (checked by `check_cluster_cidr`, `check_dns_namespace`, `check_dns_selector`) – the cluster belongs to the workspace, not to a harness, like `ollama_host`. (3) `ahornblatt_agent_deploy::harness::egress_options(harness, config)` turns both into the library's `EgressOptions` (k3s defaults for what is not set); it is part of `EgressSource`, so the studio's Deploy, `build/<name>/k8s/` and `agent deploy --harness` render the same `ahornblatt-egress`. *CLI rule.* The values are defaults: `--egress-strict` (on if either says so), `--cluster-cidr`, `--egress-dns-namespace` and `--egress-dns-selector` (the last two lost their clap default) override them – unlike the settings of decision 6 they are not refused next to the file, because a flag may legitimately refine a workspace default. (4) *Studio.* `GET /harnesses/{path}/egress` (read only, no cluster access, made with `egress` off too) lists the targets of the spec tree from the same derivation (`harness::egress_view`, `egress::describe`), each with group (model, tools, agents, platform), kind (cluster, ip, external, unknown), source (the JSON pointer, with the sub-agent's spec file), the variable that supplies it and whether strict mode would drop it (external host names); the inspector's *Network* group shows them with the switches *Egress on* and *Strict*, a warning that lists what strict would block, and the note that a change applies on the next deploy; the setup's Kubernetes step edits the three workspace keys (checked in the browser and by `PUT …/deployment`). *Compatibility.* Like `observability` (H15) the new field is unknown to older tools: they refuse a harness file with `egress_strict` (`unknown field`); the workspace keys are ignored by older tools (an unknown key of `[harness]` is not read) – so a workspace that sets them deploys with the k3s defaults from an old CLI. Release notes: *Changed behaviour* – harness files may carry `egress_strict`; older tools reject it. *Not done.* The effective NetworkPolicy of a deployed agent is not shown in the inspector (`agent status` and the KUBERNETES tab show the counts), and a strict view cannot know that an external name resolves to the cluster's own LoadBalancer (deploy resolves it and keeps it; the view marks it as dropped).

Addendum H15 (2026-11-24): observability of the deployed agent (F14.36). *Problem.* `agent deploy` has `--otel`, `--otel-endpoint`, `--otel-content` and `--events`, but a harness file could not carry them, so the studio's Deploy (which renders the harness) never switched tracing or events on. *Decision.* The harness file gets one optional object `observability` – `{ otel: bool, otel_endpoint?: URL, otel_content: bool, events: bool }`, all off without it, `deny_unknown_fields` like `ingress` – named like the flags with the dashes as underscores (as `tls_issuer`, `data_size`). `otel_endpoint` defaults to `ahornblatt_spec::DEFAULT_OTEL_ENDPOINT` (`http://lgtm.lgtm.svc:4318`, moved from the CLI); it is checked by `check_otel_endpoint` (the CLI's own check, shared) at `/observability/otel_endpoint`, and `otel_endpoint` or `otel_content` without `otel: true` is refused at their field. `render_harness` (`ahornblatt_agent_deploy::harness::otel_of`) turns the object into `DeploySettings.otel`/`events`, so the studio's Deploy, `k8s/` and `agent deploy --harness` make the same Deployment; `parse_env` refuses the reserved variables as with the flags; the collector joins the derived egress policy. *CLI rule (decision 6).* A flag for a setting the file sets is refused (`--otel: the harness file sets `observability.otel` already; …`); a flag alone may still turn a setting on; `--otel-endpoint`/`--otel-content` need `--otel` or the file's `otel` (the clap `requires` became this check, because the file may supply `--otel`). *Studio.* The inspector has an *Observability* group (one undo step per change; the content switch says that prompts and answers go to the trace backend); `GET …/cluster/agents` reports per agent `observability: { otel, otel_endpoint?, otel_content, events }` read from the Deployment (`workload::tracing_of`/`events_of`, also for agents deployed by the CLI), shown as the chips *traces* and *events*; the expanded row's log view filters *events only* / *hide events* (the JSON lines `agent logs --events-only` prints) and shows event lines compactly. *Not done.* A workspace default `[harness] otel_endpoint` in `ahornblatt.toml` (the key reader refuses URLs with a scheme; it would need the `ollama_host` treatment in three callers) and a link *open traces* from `[harness] traces_url` (no Grafana address is known to ahornblatt; a template with `{service}` would be the only input) – both can follow.

Addendum H14 (2026-11-23): OLLAMA_HOST default. *Problem.* A deployed agent whose spec uses the `ollama` provider reached `localhost:11434` inside its pod (the egress derivation names `OLLAMA_HOST` as `from_env`, but the Deployment had no such variable): no model. *Decision.* A workspace-wide default address `[harness] ollama_host` in `ahornblatt.toml` (a URL such as `http://ollama.ollama.svc:11434` or `http://192.168.178.10:11434`; `ahornblatt_spec::check_ollama_host`: http or https, a host, no path except `/`, and not `localhost`, `127.*` or `::1` – refused with "localhost inside a pod is the pod itself"). *Why `ahornblatt.toml` and not the studio's workspace configuration.* The CLI (`agent deploy --harness`) and the studio must make the same objects (H11), and only `ahornblatt.toml` is read by both – the studio already edits `[harness]` there (ADR-0131 D7: `registry`, `builder_image`, `name_prefix`), so the setting is one more key of that table and the setup dialog writes it with `toml_edit` like the others. *Effective env.* `ahornblatt_agent_deploy::ollama`: `decide(uses_ollama, env, default)` is pure – the harness's own `OLLAMA_HOST` always wins (`Own`; an empty one is an error), else a spec tree that uses Ollama (`uses_ollama`: the tree of the root spec and its local sub-agents has a destination with `from_env` `OLLAMA_HOST`, for a model or embeddings; `harness:` targets are other harnesses and decide for themselves) gets the default (`Default`), without a default there is the warning (`Missing`), a tree without Ollama gets nothing (`NotUsed`). `for_harness_file` returns a copy of the harness with the default in its `env`; the harness file is never rewritten, so a changed default reaches every harness with its next deploy. The copy goes to `render_harness` (Deployment env) and `gather_egress` (the `from_env` of the egress derivation reads the same env, so the policy allows the real address); the studio's Deploy and `k8s/` rendering and `ahornblatt-k8-ops agent deploy --harness` all call it. A tree that cannot be read counts as "no Ollama" here (the build and the egress derivation report it). *Warning.* `the spec uses Ollama but OLLAMA_HOST is not set for the cluster: the agent would reach localhost inside its pod; …`: a line of the deploy and of the build log, on stderr of the CLI, and `ollama.warning` of `GET …/harnesses/{path}` for the inspector; deploys are not blocked. *Studio.* `GET …/harnesses/{path}` has `ollama: { state: not_used|own|default|missing, host?, default?, warning? }`; `PUT …/deployment` takes `harness.ollama_host`. The inspector lists `OLLAMA_HOST` with the value and a muted "default from workspace" marker when `state` is `default`; *Override* writes it into the harness's `env` (one undo step), removing the entry returns to the default. *Studio process (2026-12-04).* The studio itself reaches Ollama (model discovery, runs, test runs, the assistant) with `OLLAMA_HOST` of its own environment; when that names no address (nor `OLLAMA_BASE_URL` in chat API mode) the workspace's `[harness] ollama_host` is the fallback (`Runs::env_with`; `GET /discovery/models?workspace=<id>` for the route that is not workspace-scoped), so a studio in the cluster finds an Ollama on another machine.

## Open points
- The exact place of the harness format – decided in the implementation plan against ADR-0016
  (step 1: `ahornblatt-spec-model`).
- The name of the CLI command (`ahornblatt harness generate <file>` as a first proposal).
- Where the system canvas keeps its layout once boxes can be moved – decided with H10 2a:
  `.ahornblatt-studio/workspace.layout.json`.
- H10 2a, left open: the workspace canvas opens a working copy of every spec of the workspace (it
  must know the local sub-agents to tell root specs from sub-agents), which costs a request per spec
  on a large workspace; a node's position is read from the mirror's layout, so a spec that has
  never been opened and has no layout file shows the default overview positions (`completeOverview`)
  until it is shown in a spec tab, where ELK may place it differently; problem markers of the
  nodes are not drawn on this canvas; the viewport is saved only together
  with the frames' places (a frame drag).
- How the studio shows that a generated project is older than its specs.
- Whether an `interpreted` harness also writes a project folder or is only deployed with
  `agent deploy --spec`.

## Consequences
- "One harness is one spec" in ADR-0126 becomes "one harness is one agent tree with its own
  harness file"; a spec without a harness can still be opened, validated and run in the preview.
- Packaging and deployment get one description that the CLI, the studio and
  `ahornblatt-k8-ops` share, instead of command-line flags repeated in each.
- A2A between harnesses becomes visible on the canvas; the URL of a sub-agent in another harness
  is no longer typed by hand.
- Generated code in the workspace makes reviews of the generated project possible, but enlarges the
  workspace's repository.

## Implementation notes (2026-11-19, step 1: format and CLI)

- **Format:** `Harness` in `ahornblatt-spec-model` (`src/harness.rs`; re-exported by `ahornblatt-spec`):
  `version`, `name`, `spec` for now – the other fields of decision 1 come with the steps that use
  them. `Harness::parse` reads with `deny_unknown_fields` and the spec's format errors
  (`SpecError::Format` with a JSON pointer), then refuses another `version` than
  `SUPPORTED_HARNESS_VERSION` (`/version`) and a `name` that is no DNS label (`/name`).
- **CLI:** `ahornblatt harness generate <file> [--out-dir build]` (`commands/harness.rs` of
  `ahornblatt-cli`) resolves `spec` against the harness file's directory, removes an earlier
  `<out-dir>/<name>/`, runs `spec generate --dockerfile` into it and adds `GENERATED.md`. The
  folder is removed only after the harness file was read without errors.
- **Open point decided:** the CLI command is `ahornblatt harness generate`.

## Implementation notes (2026-11-19, step 2: `agent deploy --harness`)

- **Fields:** `image`, `port` and `env` (an object `NAME` → value) – optional, read only by
  `ahornblatt-k8-ops`. The draft's `service` object, `mode`, `secrets`, `tracing`, `replicas` and
  `resources` are not added yet; the A2A port and base path are no deploy option today.
- **`ahornblatt-k8-ops agent deploy --harness <file>`** (`src/harness.rs`, `agent.rs`): the positional
  name is refused next to it (clap), `--image` is required only without a harness. `one_source`
  refuses a flag for a setting the file sets, before anything is written. The harness's `env`
  becomes `NAME=VALUE` lines through the checks of `--env` (names, reserved variables, OpenBao
  mapping). `--port` lost its clap default; `DEFAULT_PORT` (8080) applies when neither gives one.
- **Shared messages:** `Harness::parse_named(name, json)` in `ahornblatt-spec-model` words the errors
  for the CLI and `ahornblatt-k8-ops`, which may not depend on each other.
- `spec` of the harness is not used by `agent deploy` yet (an interpreted harness, `--spec`, is an
  open point).

## Implementation notes (2026-11-19, step 3: the studio's API)

- **Routes** (`ahornblatt-studio`, `/api/v1/workspaces/{id}/…`): `GET /harnesses` (every
  `*.harness.json` with `name` and `spec`, or only its `problem`), `GET`/`PUT /harnesses/{path}`
  (as stored, keys in their order; only a valid harness is written, `422 invalid_harness`) and
  `POST /harnesses/{path}:generate` (`{ project, warnings }`, `422 generate_failed`).
- **Layers (decision 5):** the generation moved from the CLI into
  `ahornblatt_host::project` (`generate_harness`, `write_crate`, `copy_app_files`, `BUILDER_CRATES`,
  `NOTE_FILE`); the chat API's file names moved with it (`ahornblatt_server::chat_api` re-exports
  them). The CLI and the studio call the same function, so a project is the same from both.
- **`build/`** is left out of the studio's spec and harness listings (its `app/` holds copies of
  the specs); the file tree shows it.
- **Open:** a failed generation has already removed the earlier project when the agent tree or a
  tool build fails after the harness file was read; generating into a temporary folder and
  swapping it in would keep the old one.

## Implementation notes (2026-11-19, step 4: the System tab)

- **Tab:** `SYSTEM_TAB` (`lib/tabs.ts`, path `system:` – a `:` no workspace path holds); the file
  store's main tab `system`; `store/systemStore.ts` loads `GET /harnesses` and `GET /specs`.
- **Drawing:** `lib/system-view.ts` – `systemModel` (a box per harness, its root spec resolved
  against the harness file), `systemDrawing` (agents as nodes of kind `agent` with role `resource`,
  since the role `agent` shows the open spec's badge; an invalid harness as a marked node of kind
  `harness`; one frame per harness), `systemLayout` (ELK, each harness as a group). The canvas is
  the read-only Rete set-up of the derived flow (`sync`, `drawFrames`).
- **Inspector:** `HarnessInspector` with `lib/harness-form.ts` (the file's key order kept, empty
  optional fields left out); Save through `PUT /harnesses/{path}`.
- **Generate:** *Generate project* and *Generate all* through `POST /harnesses/{path}:generate`,
  one result line per harness.
- **New harness:** a dialog (header, empty state, command) with the root spec and a name suggested
  from it (`suggestedName`), checked before writing (`newHarnessProblem`: a DNS label, the file must
  not exist – `PUT` would replace it), written as `harnesses/<name>.harness.json` (`newHarness`).
- **Not yet:** the local sub-agents inside a box, saved positions; `npm run build`
  cannot run in the development container (the `node_modules` there come from macOS), so the build
  and a look in the browser are done on the owner's machine.

## Implementation notes (2026-11-19, step 4b: the harness frame on the overview, H8)

- `harnessesOfSpec` and `harnessFrame` (`lib/system-view.ts`): the overview of a root spec gets a
  `CanvasGroup` with `title` and `harness` around the agent and its resources, without `a2a_agent`
  nodes and parked resources; `drawFrames` draws such a frame blue and opens its harness in the
  System tab instead of folding (the System tab's frames got the same title, `harness <name>`,
  instead of `subgraph <name>`). `EditorApp` loads the harnesses on mount, so the overview knows
  them without the System tab.
- The spec's inspector has a *Harness* section (`HarnessSection`): its harnesses, or *New harness*
  with the spec preselected (`newHarnessDefaults`); the dialog moved to `EditorApp`.
- Not yet: a sub-agent's overview does not say which harness it is part of.

## Implementation notes (2026-11-19, H9 stage 1: one place to work)

- **Selection:** `{ type: "harness", path }` in the spec store's `Selection` and `lib/selection.ts`
  (no pointer, no JSON: a harness is not part of the spec). `selectHarness(path)` sets it, shows
  the inspector's Properties tab and reads the harness file; the spec's `Inspector` shows
  `HarnessEditor` (form, Save, Generate project, Build & push with its log, publish state) for it.
  A click on a harness frame's title or badge on the overview, and the buttons of the *Harness*
  section, select the harness; the frame carries the publish badge.
- **Side bar view Harnesses:** `SideView` `harnesses`, `HarnessesView`, with `harnessRows` and
  `repositoryHint` (`lib/harness-list.ts`, pure). A row opens the root spec on the overview with
  the harness selected (`openHarness`); a harness with a problem (invalid file, missing root spec)
  opens its file in the file editor. New harness, Generate all (with the result lines), GitHub… and
  Kubernetes… are its buttons; the dialogs are mounted in `EditorApp`. The command *Show system:
  harnesses* became *Show harnesses*.
- **Removed:** the System tab (`SYSTEM_TAB`, the tab kind and main tab `system`, `SystemView`,
  `SystemCanvas`, the activity bar's System button, `systemDrawing`, `systemLayout`, the node-key
  helpers). `systemStore` is now `harnessStore`, `lib/system-view.ts` `lib/harness-view.ts`,
  `HarnessInspector` `HarnessEditor`.
- **Not yet:** stage 2 – the workspace canvas with every harness frame; a harness file written by
  hand shows in the Harnesses view when the view is opened (it loads the harnesses then).

## Implementation notes (2026-11-19, H10 stage 2a: the workspace canvas)

- **Backend:** `GET|PUT /workspaces/{id}/workspace-layout` (`layout::WorkspaceLayout`,
  `workspace::WORKSPACE_LAYOUT_FILE`) for `.ahornblatt-studio/workspace.layout.json`:
  `{ workspace_layout_version: 1, frames: { "<frame key>": { x, y } }, viewport?: { x, y, zoom } }`.
  The frame key is the harness file's path, or `spec:<spec path>` for a root spec without a
  harness. Missing file → empty layout; `PUT` checks version, finite places and a positive zoom
  (`400 invalid_layout`) and writes atomically. **A frame's place is the shift of its spec's
  overview** (added to the node positions of the spec's layout), not the frame's top left corner:
  moving a node inside a frame changes the frame's box but never the other nodes.
- **Model:** `lib/workspace-canvas.ts` (pure, tested): one frame per valid harness root spec,
  keys `<spec path>|<overview key>`; root specs that are no harness root and no `agent_tools[].spec`
  of another spec: agent node only, frame `spec:<path>` "<name> · no project" with *New harness*;
  frames without a place in a row; `inSpec` for the way back.
- **Tab and store:** the tab kind `workspace` (`lib/tabs.ts`), `store/workspaceCanvasStore.ts`,
  `components/studio/WorkspaceView.tsx` and `WorkspaceCanvas.tsx` (reusing `createSpecEditor`,
  `sync`, `drawFrames`). The specs are not read with `GET /specs/{path}` but through the document
  store's working copy (`ensureDocument`), so unsaved edits, MCP changes and undo history are the
  same as in the spec tabs; the spec store opens specs through the same function and so reuses a
  mirror the canvas holds.
- **Editing:** a click on a node makes its spec the shown spec of the spec store in the background
  (so it also gets a spec tab) and selects it, the inspector edits it; a click on a frame selects
  its harness in its root spec; a double click on an agent opens its spec (flow, or overview for a
  strategy). Nodes of the shown spec move through the spec store, those of another spec as an
  undo step of that spec's document; Undo/Redo in the tab act on the spec last selected or moved
  (`workspaceCanvasStore.lastSpec`). Delete does nothing on the tab (2b).
- **Start:** opening a workspace that has harnesses shows the tab; command *Show workspace*, button
  *Show workspace* of the Harnesses view.
- **Not yet:** the A2A edges of step 5. (2b below.)

## Implementation notes (2026-11-19, H10 stage 2b: editing on the workspace canvas)

- No backend change. Every edit makes the spec of the frame the shown spec of the spec store in
  the background (as the selection does in 2a) and runs the spec store's own action, so the undo
  label and group, the refusals and `refreshAgents` are those of the overview and not copied:
  `workspaceCanvasStore.connectResource|disconnectResource|removeResource|addResource|
  addAgentReference` (`onSpec`), each setting `lastSpec`, so Undo/Redo follow the spec last touched.
- **Routing, pure and tested** (`lib/workspace-canvas.ts`): `connectionOf` (resource and agent of
  one spec; two specs → error message, A2A edges are step 5), `dropTarget` (the frame under a canvas
  point → its spec and the point in the overview's coordinates, `WorkspaceDrawing.frames`),
  `resourceOfEdge`.
- **Canvas:** `connect`/`refuse`/`pick` callbacks of `createSpecEditor` (highlighting limited to the
  picked node's spec), context menu (Connect/Disconnect/Delete of a resource, Disconnect of a
  connection, Open the spec on an agent), drop of palette resources and workspace specs into a frame
  (outside a frame: a message); palette click adds to `lastSpec` (message when none), parked next to
  the agent. Delete removes the selected resource of `lastSpec` on the tab.
- **Left smaller:** a palette click does not scroll or place into the visible area (the overview's
  `visibleRect` logic) but puts the node next to its agent, which may be off screen; connections
  cannot be selected by click on this canvas, so Delete on a connection is the menu only; the store
  routing and the component wiring have no automated test (the pure parts do; Playwright was not
  run); a drop onto a frame whose spec's agent is a strategy is accepted like on the overview.
- **Open:** A2A edges between harness frames (step 5); a click on a palette entry with no spec ever
  selected only shows a message.

## Implementation notes (2026-11-22, cluster overview in the studio)

- The KUBERNETES tab became an overview of all agents in the workspace's cluster (owner's request): one table, with
  logs, undeploy and the last deploy of a harness in the expanded row. The reads and the removal live in
  `ahornblatt_cluster_setup::overview` (`list`, `find_agent`, `logs`, `plan_undeploy`/`execute_undeploy`), shared with
  `ahornblatt-k8-ops agent undeploy`, whose output and tests did not change.
- Routes `GET /workspaces/{id}/cluster/agents`, `…/{namespace}/pods/{pod}/log[/stream]` and
  `POST …/{namespace}:undeploy[?adopt=true]`. The H12 owner rule applies relative to the workspace: the owner names
  the project repository (`ours`, with the harness file) or another (`owned_elsewhere`: undeploy is `409` unless
  `adopt=true`, which the UI asks for twice) or none (`unmarked`). A namespace without the agent labels is never read or
  touched (`404`). An undeploy of an agent of a harness of the workspace makes the history's last deploy `undeployed`.
- Undeploy never removes the data volume (no `--purge-data` in the studio), the identity, the OpenBao role and secrets,
  the namespace or the callers.

Implementation notes, H13 stage 2 (2026-11-23): *Code.* `ahornblatt_cluster_setup::grants` (`grant_callees` for a deploy, `admit_callers` for a target that was prepared or deployed), used by `agent deploy --harness`, `agent add --harness` (`ahornblatt-k8-ops`) and the studio's Deploy and Prepare; the writes of `agent allow`/`deny` (`callers::write_callers`, `ensure_policy`) moved there from `ahornblatt-k8-ops`; `HarnessLinks` got `harnesses`, `relative`, `resolve_identity`, `harness_references(spec)` lists the targets of a tree. *Owner rule.* "Same owner" is the same project repository (the owner value before `#`; two harnesses of one project have different paths): a target without an owner is granted and the line says so, another owner is reported (`not granted: <target> belongs to <owner>`) and never changed, `--adopt` does not apply; a caller without an owner reaches only unmarked targets. *Mark.* An automatic entry is recorded in the annotation `ahornblatt.io/granted-by` of the target's `ahornblatt-callers` (JSON: SPIFFE ID to `harness <caller harness path>`), `callers.json` stays the plain mapping the service reads; `agent allow` of a marked entry removes the mark (a manual grant is never withdrawn), `deny` and `forget` drop the marks of removed entries, `agent callers` shows `granted automatically by …`. *Order.* Grants are written after the caller's own objects and before the rollout wait; a failure is reported (CLI: stderr, studio: line) and never undoes the deploy; nothing is withdrawn when the references cannot be read; a harness whose spec file does not exist grants and withdraws nothing. *Events.* Studio deploy: `grant { target, outcome, line }`; Prepare: `grant { harness, target, outcome, line }`. *Not done:* the callers of an agent in the cluster overview row.

Implementation notes, H13 type check (2026-11-23): *Owner:* the input and output types of a `harness:` target were not checked against its spec, neither when drawing the edge nor in validation. *What ADR-0101 compares.* An `agent_tools` entry itself declares no types; the types come from the flow steps that use it: an `agent` node (`params.input`/`output`, default `string`) or a `for_each` whose body is `{ agent }` (the element types of its lists). They must be the `input`/`output` of the sub-agent's spec (`check_sub_agent_types`, `SubAgentTypeMismatch`). An entry that no step uses has nothing to compare. *What an A2A call carries.* The tool argument is `{ request: text }` (ADR-0055); `DynTool::call_step` turns a text input into it and fails for a typed (object) input; the answer comes back as text (data parts as JSON text). A typed target parses the text as JSON (`json_input`). *Rule.* Where a spec reaches the target as a `harness:` entry (generate, deploy, validation, the canvas edge) the entry is checked against the target's root spec (only that file is read, never the target's sub-agents, so a cycle through harnesses cannot loop). (1) and (2) are errors at `/agent_tools/<id>`: (1) the same as for a local sub-agent: a step declares an input or output type that is not the target's – `harness:reviewer (reviewer/review.json) has the input type 'Review', but the node at /graph/nodes/0/params declares 'Draft'` (output likewise); (2) different from a local run, because the semantics differ: a step declares a typed (not `string`) input or output, since a flow step cannot pass or receive typed values over A2A – `harness:reviewer (reviewer/review.json): an A2A call carries text only, but the node at /graph/nodes/0/params declares the input type 'Review'; declare 'string'` (a mismatch is not reported a second time as (2)). Untyped on both sides is always fine; an entry that no step uses is not checked; a target that is unknown or unreadable is reported by its own checks, not here. (3) A warning, for the model that calls the entry as a tool, not for a flow step: the target has a typed input – `harness:reviewer (reviewer/review.json) has the input type 'Review': over A2A the calling model sends it as JSON text in `request`, not as typed arguments` (a local sub-agent offers the type's schema as arguments); it is shown in validation and on the canvas and never blocks generate. A local run reads the entry as a local sub-agent and applies (1) only, so a spec that fails (1) fails in both, and a spec with typed steps runs locally but is refused for deployment (2). *Code.* `ahornblatt_agent_tree::check_harness_types(spec, links)` (`src/harness_types.rs`), called by the read phase when links are not local (so `harness generate`, the studio's build and every program reading with `ReadOptions::harness_links` refuse with `<file>:/agent_tools/<id>: …`), by studio validation and by the canvas check (see the studio notes).

Implementation notes, H13 type check, studio (2026-11-23): `check::harness_reference_problems` (validation with a `path`) adds the type problems of `check_harness_types` at `/agent_tools/<id>` with their severity; `POST /api/v1/workspaces/{id}/a2a/check { spec, path, tool, harness }` (`A2aCheckInput`) is the one rule for the canvas: the entry `tool` is added to the candidate spec when missing and only the problems of that entry come back, so the frontend does not know the type rule. `CLI spec validate` reads without links (outside a harness context) and does not check; `harness generate` and the studio's build do (read phase).

**Note (2026-11-30, F14.43): cleanup and credential check in the cluster list.** Four actions with distinct meanings: *Undeploy* (removes what Deploy made; keeps identity, secrets, data), *Undeploy and delete data* (the same with the confirmation's checkbox, `:undeploy?purge_data=true`, the library path of `agent undeploy --purge-data`), *Remove agent* (`:remove[?purge_secrets=true]`, `agent remove`: namespace with everything in it, the entries in the callers of other agents, OpenBao role and policy, optionally the secrets; `dry_run=true` gives the confirmation's lists; needs the stored OpenBao token) and *Take over* (owner mark only). The former *Remove* button for agents of another owner was an undeploy and is now *Undeploy* with the owner warning, so *Remove* means only *Remove agent*. All of them share one owner rule: ours, previous repository and unmarked are fine, another owner is `409 owned_elsewhere` unless `adopt=true` (the confirmation names the owner). *Check credentials* (`:check-credentials`, `agent check`) runs a Job with the agent's own image and shows ok or failed with the reason per credential source; it needs no OpenBao token and refuses agents of another owner. `agent remove` and `agent check` moved into `ahornblatt-cluster-setup` (`remove`, `credentials_check`); the studio's ClusterRole needed no change.

**Note (2026-11-30, F14.38): manual call grants in the studio, automatic versus manual.** The studio lets a person do what `ahornblatt-k8-ops agent allow/deny` does: `POST …/cluster/agents/{namespace}:allow-caller` (`{caller, user?}`, the caller an agent of the cluster by name, `user` = `--as`, never a SPIFFE ID) and `:deny-caller` (`{spiffe_id}`), both through `ahornblatt_cluster_setup::callers::{allow_caller, deny_caller_id}` (the CLI's code, moved there; its output is unchanged). Owner rule as for the other cluster actions (target ours, of a previous repository or unmarked; another owner only with the confirmed `adopt`; the caller may be any agent). The rule between automatic and manual stays the one of H13 stage 2: **an entry has the mark `ahornblatt.io/granted-by` when a deploy made it for a `harness:` reference, no mark means by hand** (so no `studio:<user>` mark is added). *Allow* by hand takes the mark of an automatic entry away, so no deploy withdraws it any more. *Deny* of an automatic entry is **refused** (`409 granted_automatically`) instead of warned about: the next deploy of the caller would admit it again, so the reference has to be removed from the caller's spec, and its next deploy withdraws the entry. The studio's ClusterRole already allowed `create` and `patch` on `configmaps` and `networkpolicies`; nothing was added. On the workspace canvas the menu of an A2A edge offers *Allow call in cluster* / *Deny call in cluster* when both agents are deployed and says "granted automatically" for a `harness:` reference.

**Note (2026-11-30, H11): builder version mismatch is refused before the build.** A Kaniko build ran seven minutes before the generated Dockerfile's guard failed (`crate generated by ahornblatt 0.1.4, builder is 0.1.3`). `:build` now compares the semver tag of `[harness] builder_image` with the studio's own version (the one the generator writes) and answers `409 builder_mismatch` with the suggested image in `error.suggested`; digests and non-version tags are not checked. There is no allow-mismatch for the studio (that flag exists only for `spec generate`). `GET …/deployment` gains `studio_version`; the BUILD tab and the setup's registry step offer a one-click fix that writes only the tag, after which the project has to be generated again.

**Note (2026-11-30, H12): step ⓪ Prepare is clickable.** The step showed *pending* for ever and could not be clicked. It now says *runs with Deploy* and a click prepares just this agent through the setup's prepare route (`POST …/deployment/agents:prepare` with one harness; no new backend route), with the streamed steps in the step's detail and the failure reason shown there; without a stored OpenBao token the click opens the deployment setup at the token step, an agent of another owner is taken over first (the usual confirmation). The agents list is read again afterwards.

**Note (2026-11-30, H12): a Deploy prepares a new agent itself.** Adding a harness to an existing workspace and deploying it was refused as `not_prepared` with the command `ahornblatt-k8-ops agent add <name>`; neither the command line nor the setup dialog should be needed. Decision: when the agent is not prepared (no namespace with the agent labels, no configuration, no server token mapping) and an OpenBao token is stored for the cluster, `:deploy` runs the same code as the setup's Prepare for this one harness (`prepare_api::prepare_harness`: namespace with labels and owner, OpenBao role and policy, configuration, server token mapping, call grants), streams its steps into the deploy log as `preparing <agent>: …` lines and then goes on with the deploy. The owner rule is the one of Prepare: a namespace of another owner is refused as `409 owned_elsewhere` before anything is written (the confirmed *Take over* adopts), a previous repository counts as ours. The route keeps its contract (`202 { deploy_id }`, the same events); the prepare runs in the background task, so a failing prepare ends the deploy `failed` with its reason and writes nothing of the deploy. Without a stored token the refusal stays `409 not_prepared` but carries the hint `openbao_token` and says to store the token in Settings -> Deployment setup (step OpenBao token); the command line is named only as the alternative. The studio shows a step ⓪ Prepare in front of Generate for such an agent and a button *Open deployment setup* at the refusal.

**Note (2026-12-02, H12): usage and resources in the KUBERNETES tab.** Owner's request: see what an agent pod uses and what limits it has, so an OOMKill is not a mystery. The cluster agent list (`GET …/cluster/agents`) now gives per pod and container the requests and limits of the pod spec, the usage from `metrics.k8s.io/v1beta1` (`PodMetrics` of the agent's namespace), the restart count and the last termination (reason and time). A missing or forbidden metrics API is no error: `usage` is `null` and the agent has `metrics_unavailable: true`. The studio's ClusterRole gets get/list on `pods` of `metrics.k8s.io` (read only; the doctor does not need it). The Overview tab's pods table shows CPU and Memory (usage / request / limit with a bar, yellow from 80 percent, red from 95 percent), restarts and the last termination, and a banner asks to raise `resources.memory` after an OOMKill or at 95 percent of the memory limit. The harness inspector's Resources group validates CPU and memory as Kubernetes quantities and shows the defaults of the H12 follow-up as placeholders (request 50m / 64Mi, memory limit 256Mi); a given value stays request and limit.
