# ADR-0131: Deployment setup in ahornblatt studio – a guided dialog from a new workspace to a prepared agent

- **Status:** Accepted (2026-11-23) – decisions taken 2026-11-21 (see "Decisions of 2026-11-21" below) (User, 2026-11-21: "when a new workspace is made I want to do the setup in a
  modal window with all steps needed to deploy the agent: the agent's name, namespace and prefix,
  the OpenBao registration where I enter the token only once, `ahornblatt-k8-ops agent add`, and
  before that a doctor check that everything is there")
- **Date:** 2026-11-21
- **Related:** ADR-0128 (harnesses; H11 point 5 "the studio never talks to OpenBao" – amended here,
  H12 cluster name, prefix and owner), ADR-0129 (builds, Kubernetes dialog), ADR-0130 (project
  repository, GitHub token), ADR-0120/0121 (`ahornblatt-k8-ops`: `doctor`, `agent add`, `openbao token`),
  ADR-0110 (credentials from OpenBao), ADR-0126 (studio).

## Context

Today a workspace becomes deployable in five places: the Kubernetes dialog (kubeconfig, registry),
the GitHub dialog (token, project repository), the harness inspector (name, cluster name,
namespace), `ahornblatt.toml` by hand (`[harness] registry`, `builder_image`, `name_prefix`) and a
terminal with `ahornblatt-k8-ops doctor` and `agent add` (with `OPENBAO_TOKEN`). The order matters
and errors show late: Deploy refuses with `not_prepared` only at the end. The owner wants one guided
dialog.

## Decision (proposal)

1. **A setup dialog "Deployment setup"** (modal, steps on the left, the current step on the right,
   every step showing its state – done, needs input, failed – and re-runnable). It opens
   - after **New workspace** on the start page (checkbox "Set up deployment now", on by default),
   - from **Settings → Deployment setup…**, the Harness menu and the command palette at any time,
   - from a `not_prepared` or `no_kubeconfig` refusal of Build/Deploy ("Open setup").
   Closing it keeps what was done; reopening shows the current state (it reads, it does not remember).
   It never builds or deploys – the last step points to the pipeline bar (Deploy is never automatic).

2. **The steps:**
   1. **Cluster** – the kubeconfig and its context (the Kubernetes dialog's fields, reused), Check
      (`kubernetes:check`).
   2. **Registry and builder** – registry server and credentials (as today), `[harness] registry`
      and `builder_image` of the workspace's `ahornblatt.toml` (written by the dialog; the builder image
      checked to be pullable through the cluster: a short Job or the registry API – see open points).
   3. **Project repository** – GitHub token and project repository (the GitHub dialog's sections,
      reused). Needed for builds and as the agent's owner (H12).
   4. **Cluster check (doctor)** – the checks of `ahornblatt-k8-ops doctor` (prerequisites: SPIRE
      agents, SPIFFE CSI driver, Pod Security Admission, rights on `services/proxy`; setup: trust
      domain, OIDC discovery provider and keys, OpenBao JWT auth and KV v2 mount, the agents'
      ClusterSPIFFEID) as a list with ok/warn/fail and the fix of each. A failed prerequisite stops
      the dialog here (the studio does not install SPIRE); a missing setup item names
      `ahornblatt-k8-ops oidc install` / `openbao setup` (see open point 1).
   5. **Agent name and namespace** – the harness (or a new one: name and root spec, as *New
      harness*), `cluster_name`, `namespace` and the workspace's `name_prefix`, with a live preview
      of what they mean in the cluster: agent name, namespace, SPIFFE ID
      `spiffe://<trust domain>/ns/<namespace>/sa/<name>`, OpenBao path `kv/agents/<name>/`, role
      `agent-<name>`, owner `<project repository>#<harness path>`; and whether that agent exists and
      whose it is (H12 owner rules: free / ours / owned elsewhere → *Take over* with confirmation).
   6. **OpenBao token** – entered once, stored like the GitHub token (studio config folder, file
      mode 0600, never shown or logged again, Remove button); the dialog recommends the restricted
      token of `ahornblatt-k8-ops openbao token` (policy `ahornblatt-k8-ops`) and checks it
      (`auth/token/lookup-self`: valid, its policies, TTL; a `root` token is accepted with a warning,
      as `doctor` does). OpenBao is reached through the Kubernetes API service proxy, as
      `ahornblatt-k8-ops` does, so the studio needs no network route to it.
   7. **Prepare the agent (`agent add`)** – the same code as `ahornblatt-k8-ops agent add --harness`:
      namespace with labels and owner, service account, ClusterSPIFFEID, server token in OpenBao (kept
      if present), `ahornblatt-config`, OpenBao policy and role; each object created/updated/unchanged in
      a log like the BUILD tab's. Idempotent: running it again changes nothing.
   8. **Done** – a summary and "Build & push next" (focuses the pipeline bar).

3. **Shared code, no shelling out.** `doctor` and `agent add` move from the app
   `ahornblatt-k8-ops-app` into a library below the apps (with `ahornblatt-agent-deploy` or a new crate,
   e.g. `ahornblatt-cluster-setup`, with `ahornblatt-openbao`); `ahornblatt-k8-ops` and the studio call
   it. The studio does not run the `ahornblatt-k8-ops` binary.

4. **OpenBao in the studio – amends ADR-0128 H11 point 5.** The studio talks to OpenBao only in
   steps 4, 5 and 7 of this dialog (and their API routes), with the stored token. Deploy stays free
   of OpenBao (the token is only referenced, as today). Without a stored token step 7 shows the
   `ahornblatt-k8-ops` commands to run instead, so the CLI path keeps working.

5. **API sketch** (under `/api/v1`): `GET|PUT|DELETE /openbao/token` (status only, never the value),
   `POST /openbao/token:check`; `POST /kubernetes:doctor` → checks; `GET
   /workspaces/{id}/harnesses/{path}/cluster-identity` → name, namespace, SPIFFE ID, OpenBao path,
   owner, existing agent and its owner; `POST /workspaces/{id}/harnesses/{path}:prepare[?adopt=true]`
   → events like a deploy (`object`, `line`, `finished`); `PUT /workspaces/{id}/config/harness`
   (the `[harness]` section of `ahornblatt.toml`: registry, builder_image, name_prefix – keeping the
   rest of the file).

## Decisions of 2026-11-21 (owner)

The open points are decided; these decisions win over the proposal above where they differ.

- **D1 – Cluster-wide setup is only shown.** A missing setup item of the doctor step names the
  `ahornblatt-k8-ops oidc install` / `openbao setup` command to run; the dialog never runs them.
- **D2 – One OpenBao token per kubeconfig context**, stored in the studio's config folder keyed by
  the stored kubeconfig and its context (file mode 0600, never shown again).
- **D3 – The dialog opens automatically** after *New workspace* (and on the first open of a
  workspace that has no workspace configuration yet); it can be closed and reopened at any time.
  **Amended 2026-11-22 (owner): it opens on every open of a workspace (and after *New workspace*) until
  the setup is complete.** Complete = every step passed and the Done step reached; the studio then
  stores `setup.completed_at` in the workspace configuration and the dialog never opens by itself
  again (*Settings → Deployment setup…* still opens it). A workspace without a harness counts the
  agents and prepare steps as passed ("no harness yet – nothing to prepare"), so it can be
  completed; adding a harness later needs Prepare again. *Not now* (closing while incomplete) keeps it
  closed for this browser session of that workspace (sessionStorage) and it opens again on the next
  open or reload; there is no "never ask again". A "Setup incomplete" chip in the status bar opens it.
  Changing the workspace's kubeconfig or context clears `completed_at` (the cluster changed).
- **D4 – The builder image is checked through the registry API** with the stored registry
  credentials (manifest of `builder_image` exists, for the cluster nodes' architecture).
- **D5 – All harnesses:** the name step and *Prepare* cover every harness of the workspace (a table:
  harness, cluster name, namespace, owner state, prepared?), with *Prepare all*; each row can also
  be prepared on its own.
- **D6 – Order: kubeconfig and the git repository first.** The steps become:
  1. **Kubernetes** – paste a kubeconfig (or pick one already stored in the studio), choose the
     context, Check.
  2. **Git** – GitHub token and the project repository (create or set up), as the GitHub dialog.
  3. **Registry and builder image** (D4).
  4. **OpenBao token** (D2).
  5. **Cluster check (doctor)** (D1).
  6. **Agents** – names, namespaces, prefix of all harnesses (D5).
  7. **Prepare** (`agent add` for all, D5).
  8. **Done.**

  2026-11-22: OpenBao token before the cluster check. The doctor's OpenBao checks (token policy, JWT
  auth method, KV v2 mount, the agents' roles) need the token; without it they only report "token
  missing". The token step needs only the workspace's kubeconfig/context and the OpenBao settings; a
  check that cannot reach OpenBao is shown as a failed check with the reason and does not block
  Next. The cluster check shows the hint "OpenBao checks need the token – step 4" (with a link)
  while no token is stored. Step ids are unchanged; only order and numbering moved.
- **D7 – Everything is saved as the workspace configuration.** Non-secret settings belong to the
  workspace, secrets to the studio:
  - *Workspace configuration* – a section `deployment` in the workspace's metadata (the
    `.ahornblatt-studio/workspace.json` of an own workspace, the registry entry of a registered one,
    so a foreign folder is still never written): the kubeconfig (by the id of a kubeconfig stored
    in the studio) and context, the project repository and branch, the registry server and user,
    the OpenBao address settings (namespace, mounts; defaults of `ahornblatt-k8-ops`), and the setup
    state (which steps passed, when). Switching workspaces switches the cluster, repository and
    registry with them – today the kubeconfig and registry are one per studio.
  - *ahornblatt.toml* `[harness]` keeps what the CLI also needs (`registry`, `builder_image`,
    `name_prefix`); the dialog writes it there, keeping the rest of the file.
  - *Studio secrets* (config folder, 0600): the kubeconfig contents (several, by id), registry
    tokens (by server and user), the GitHub token (one), OpenBao tokens (by kubeconfig and context).
  - The existing settings are migrated: the one stored kubeconfig and registry become the
    workspace configuration of every workspace on first open (until changed there).

## Open points (decided above – kept for the record)

1. **Cluster-wide setup in the dialog?** Step 4 can (a) only show `ahornblatt-k8-ops oidc install` /
   `openbao setup` for missing setup items, or (b) run them too (they need cluster-admin rights and
   change shared objects). Recommendation: (a) – the dialog prepares agents, not the cluster.
2. **Scope of the OpenBao token:** one per studio (like the GitHub token) or one per kubeconfig
   context. Recommendation: per context, because each cluster has its own OpenBao.
3. **When it opens:** automatically after every *New workspace* (checkbox on), or only on request.
4. **Builder image check in step 2:** a pull test through the cluster (a tiny Job) or only the
   registry API with the stored credentials. Recommendation: registry API (no Job, fast).
5. **Several harnesses in one workspace:** step 5 for one harness (chosen in the dialog) and a
   "Prepare all" button, or the dialog per harness.

## Consequences

- One place from an empty workspace to a prepared agent; Deploy's `not_prepared` becomes rare.
- A third secret in the studio's config folder (OpenBao token); the studio gains OpenBao access,
  limited to the restricted policy when the recommended token is used.
- `doctor` and `agent add` become library code with two callers; their tests move with them.

## Implementation notes – stage 1 (2026-11-21)

Done: the workspace configuration (D7), several stored kubeconfigs and registry credentials by server and
user, builds, deploys and the check using the workspace's configuration, the registry check (D4), the
`[harness]` writer, and the dialog with steps 1 to 3 (D6) and its automatic opening (D3).

- `deployment` section of the metadata (`deployment.rs`): `kubeconfig_id`, `context`,
  `project_repository` (moved from the old metadata field, `/project-repository` stays compatible),
  `registry { server, username }`, `openbao { namespace, jwt_mount, kv_mount }`, `setup { opened_at,
  steps }`. `GET|PUT /workspaces/{id}/deployment`.
- Migration on first read of a workspace without a configuration: the studio's single kubeconfig (kept
  among the stored ones) and context, its registry and the old project repository become the
  workspace's; stored at once. The old global endpoints stay and only feed workspaces that have none.
- Decision taken: the builder image check uses the stored credentials only for the registry host the
  image lives on, and reads no Docker configuration. The `[harness]` file is edited with `toml_edit`
  (already in the lock file through `toml`) to keep comments and order.
- Not yet: steps 4 to 8 (doctor, agents, OpenBao token, prepare, done) – listed as *coming next*.
- Not covered by tests in this stage: the browser e2e script (the dialog now opens automatically for a
  workspace without setup state, which the script has to dismiss).

## Implementation notes – stage 2 (2026-11-21)

Done, backend only (no dialog steps yet; the UI follows in stage 3): the shared library, the OpenBao
token (D2), the doctor, the list of agents (D5) and *Prepare*.

- **Library: a new crate `ahornblatt-cluster-setup` (adapters).** `doctor` and `agent add` need the objects
  of an agent (`ahornblatt-agent-deploy`), the OpenBao calls with their transports (`ahornblatt-openbao`,
  through the Kubernetes API service proxy or HTTP) and the cluster (`ahornblatt-k8s`). Putting the
  OpenBao client into `ahornblatt-agent-deploy` would pull it into everything that only renders
  objects, and `ahornblatt-openbao` must stay free of Kubernetes, so the code that needs both has a
  crate of its own. It holds `Settings` (the flags of the CLI with the feature `clap`, plain data for
  the studio) and `Services` (cluster, OpenBao client, `ProxyTransport`), the readers (`spire`,
  `hcl`, `callers`, `caller_spec`, `workload`), `doctor::collect` → `Vec<Check { section, name, level,
  message, fix }>` and `add::add` with a callback of `Step { kind, name, outcome, line }` (outcome
  `created|updated|unchanged|kept|info`). `ahornblatt-k8-ops` prints exactly the same lines (its tests are
  unchanged); the checks of one agent have the section `agent`, which the CLI prints under setup.
  The fake cluster with SPIRE and the fake OpenBao of the k8-ops tests moved to the crate's feature
  `testing`, which the tests of both programs use.
- **OpenBao token per cluster (D2).** In `kubernetes.json` (mode 0600) by (stored kubeconfig, context);
  `GET|PUT|DELETE /workspaces/{id}/deployment/openbao/token` (status only, never the value),
  `POST …/openbao/token:check` (`auth/token/lookup-self` through the service proxy: valid, policies,
  lifetime, root warning; `ahornblatt_openbao::Bao::token_info` is new). The status shows what the last
  check found.
- **Doctor and agents.** `POST /workspaces/{id}/deployment:doctor` (D1: setup that is missing only shows
  the command; without a token the OpenBao checks warn `token missing`) and `GET …/deployment/agents` (D5:
  per harness cluster name, namespace, SPIFFE ID, OpenBao path and role, owner, existing agent and its
  owner, `prepared`, problems).
- **Prepare.** `POST …/deployment/agents:prepare { harnesses: [paths] | "all", adopt? }` → `202 {
  prepare_id }`; `GET …/deployment/prepares/{id}` and `…/events` (SSE: `started`, `step`, `harness_finished`,
  `finished`). Refusals: `no_kubeconfig`, `no_openbao_token` (409, naming `ahornblatt-k8-ops agent add` as
  the way without the studio), `prepare_running`. A harness owned by somebody else, or an invalid one,
  fails alone (`harness_finished { ok: false, code }`) unless `adopt`; the others go on. Prepares are kept
  in memory like builds and deploys.
- Not yet: the dialog steps 4 to 8 and the browser e2e script (stage 3).

## Implementation notes – stage 3 (2026-11-21)

Done, frontend: steps 4 to 8 of the dialog; the *coming next* placeholders are gone.

- **Backend (small):** `PUT /workspaces/{id}/deployment` accepts `doctor`, `agents`, `openbao` and `prepare` in `passed`, and `setup.steps` stores when they passed (`lib/api` regenerated). "Done" is not stored: it is derived.
- **States are derived** (`lib/deployment-setup.ts`, `stepStates(config, failures, live)`): a step with a live result of this session goes by it (cluster check failed = a failed prerequisite; agents done = harnesses without a problem; OpenBao token = one is stored; prepare = every harness prepared), otherwise by `setup.steps`. The dialog records `passed` when the doctor shows no failed prerequisite, the table loads without problems, a token is saved or checked valid, and when a prepare succeeds or every harness is found prepared.
- **Blocking:** only a failed prerequisite of the doctor blocks Next (`nextBlocked`); warnings, failed setup items and failed agent checks do not (D1: the dialog prepares agents, not the cluster).
- **Live identity preview** (`lib/setup-agents.ts`): `clusterIdentity` is the TypeScript twin of `Harness::cluster_identity` (the Rust code stays the authority; the backend refuses what the preview accepts wrongly). The agents list shows effective values, so a cluster name that is not `<saved prefix><name>` and a namespace that is not the cluster name count as explicit when the prefix changes in the preview.
- **Saving a row** goes through the harness store's autosave path (`edit` + `flush`) when the harness is open in the inspector, else `GET` and `PUT` of the harness file with `identityChange`; the name prefix is `PUT …/deployment { harness: { name_prefix } }`.
- **Prepare** (`store/setupStore.ts`): one `EventSource` on `…/prepares/{id}/events`, closed at `finished` or on a lost connection; the agents table is read again at the end. Events fold in `lib/setup-prepare.ts`; the log is the shared `LogView`.
- **Without a stored OpenBao token** step 7 shows `OPENBAO_TOKEN=… ahornblatt-k8-ops agent add --harness <file>` per harness instead of the buttons.
- Not covered: the browser e2e script (and no browser run of the new steps in this stage).

## Implementation notes – the dialog until complete (2026-11-22)

- Backend: `setup.completed_at`; `PUT …/deployment { completed: true }` records it; a changed `kubeconfig_id` or `context` clears it. Frontend: `shouldAutoOpen(config, dismissedInSession)`, `setupIncomplete`, `dismissedKey` in `lib/deployment-setup.ts`; `DoneStep` records the completion when every step is done; `stepStates` treats an empty harness list as agents and prepare passed. `opened_at` is still recorded but no longer decides.

## Implementation notes – secrets per agent (2026-11-24)

- **Decision (owner, gap analysis #1):** the studio manages the secrets of a harness's agent, so a variable such as `ATLASSIAN_API_TOKEN` no longer needs a terminal. It is the second place after prepare where the studio talks to OpenBao with the stored token (decision 4); the CLI keeps `secret get --reveal`, the studio has no read-back.
- **Code:** the logic of `secret set|list|get|delete` moved to `ahornblatt_cluster_setup::secrets` (`Scope::Operator` for the CLI, `Scope::Studio { owner }`); the CLI's output and tests are unchanged. `--variable` writes `NAME = "openbao:<kv>/agents/<agent>/<key>#value"` into `[credentials.variables]` of `ahornblatt-config`; **it does not restart the pod** (the pod reads its configuration at start; the next deploy sees the changed configuration and rolls it), so the studio says "with the next Deploy". The studio's delete also removes the mappings to the deleted secret (the CLI does not).
- **API:** `GET /workspaces/{id}/harnesses/{path}/secrets`, `PUT …/secrets/{key}` (`{ value, variable? }`), `DELETE …/secrets/{key}`. A value is write-only and appears in no response, history, event, log or error (masked). Refusals: `409 no_openbao_token` ("store an OpenBao token in the deployment setup (step 4)"), `409 not_prepared`, `409 owned_elsewhere` (H12; no adopt), `422 variable_in_env`.
- **Which wins, a plain variable or a mapped one?** Neither: `CredentialEnv::start` fails when a mapped variable is also set in the environment, so the agent would not start. The studio therefore refuses the mapping while the harness's `env` has that name and the inspector warns.
- **Not done:** an assistant tool (the assistant never sees values; a read-only key list is possible later); a run against a real cluster.

## Implementation notes – live NetworkPolicy check (2026-11-22)

- **Decision (owner):** the doctor's warning "NetworkPolicy enforcement" gets a measured counterpart, run only on an explicit click or flag, because it is the one check that writes to the cluster (D1 still holds: nothing cluster-wide is installed).
- **Library** (`ahornblatt-cluster-setup`, `netpol_check`): `netpol_live_check(cluster, targets, options) -> LiveCheckResult`. Targets: deployed agents with the policy `ahornblatt-mtls-callers`. Writes: namespace `ahornblatt-netpol-check` (labels `app.kubernetes.io/managed-by=ahornblatt-k8-ops`, `ahornblatt.io/component=netpol-check`, restricted Pod Security, never an agent label, so no agent's policy admits it) and one Job (`backoffLimit 0`, `activeDeadlineSeconds 60`, `ttlSecondsAfterFinished 120`, a restricted-clean busybox pod running `nc -z -w 3`; the image is configurable, default `busybox:1.36`). The log lines `PROBE <namespace> <port> open|closed` are judged per agent: mTLS closed and http open = enforced, mTLS open = not enforced, anything else = inconclusive. Job and namespace are deleted whatever happened (unless `keep`); a namespace of that name without both labels is refused and never touched.
- **CLI:** `ahornblatt-k8-ops doctor --live [--keep] [--probe-image <image>]` replaces the warning row; a not-enforced result fails the doctor (exit code 1).
- **Studio:** `POST /workspaces/{id}/deployment/doctor:live` answers synchronously (90 s at most) in a spawned task, so the cleanup survives a closed connection; refusals `no_kubeconfig`, `cluster_unreachable`. The cluster check step's row has the button with a confirm; the result is kept in `store/setupStore.ts` until run again (`rowView` in `lib/setup-doctor.ts`).
- **Not verified:** a run against a real cluster (the tests use `FakeCluster`): in particular that the busybox `nc` of the pinned image accepts `-z` and that the Job's pod is admitted in the restricted namespace.
