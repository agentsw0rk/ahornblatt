# grauwolf-cluster-setup

**Layer:** `adapters` · **Status:** ADR-0131 decision 3, stage 2. What `grauwolf-k8-ops` and grauwolf studio share to get a cluster ready for agents: the reads of `doctor` and the writes of `agent add`, as library code with structured results. Nothing here prints; the callers (the CLI's `Io`, the studio's JSON and event streams) show the results.

## Why a crate of its own
`doctor` and `agent add` need three things at once: the objects of an agent (`grauwolf-agent-deploy`), the OpenBao calls with their transports (`grauwolf-openbao`, through the Kubernetes API service proxy or HTTP) and the cluster (`grauwolf-k8s`). `grauwolf-agent-deploy` is pure objects plus cluster reads and does not know OpenBao; adding the OpenBao client there would put it into the closure of everything that only renders objects. `grauwolf-openbao` must stay free of Kubernetes (agents use it for the login). So the code that needs both sits in this crate, the only one that depends on both.

## Purpose
- `Settings` (with the flags' defaults; the `clap` feature derives the flags for the CLI) and `Services` (cluster, OpenBao client with its token, `ProxyTransport` through the API server's service proxy, `AnyTransport`).
- `doctor::collect(&Services) -> Vec<Check>` (read-only): `Check { section: prerequisites|setup|agent, name, level: ok|warn|fail, message, fix }`; the checks of one agent are named `agent <name>: …` and have section `agent` (the CLI prints them under setup, as before). Cluster-wide setup items only name the command to run (`oidc install`, `openbao setup`), nothing here changes the cluster-wide setup.
- `add::add(&Services, &AddRequest, on_step)` (`agent add`): validates and refuses first (JWT auth method, namespace owner, agent elsewhere), then writes namespace (with owner), pull secret copy, service account, ClusterSPIFFEID, server token in OpenBao (kept if present), `grauwolf-config`, OpenBao policy and role. Every object is reported as `Step { kind, name, outcome: created|updated|unchanged|kept|info, line }` to the callback; `line` is the text `grauwolf-k8-ops` prints. The pure parts are `agent::{namespace_object, cluster_spiffe_id_object, render_config, token_mapping}` and `add::openbao_writes`. `ensure_token` and `copy_pull_secret` are shared with `agent deploy`.
- Readers: `spire` (trust domain, SPIRE versions and replicas), `hcl` (SPIRE configuration files), `callers` (callers and NetworkPolicy of an agent, read side), `caller_spec`, `workload` (rollout, tracing and events switches, identity service).

- `netpol_check` (ADR-0131 note "live NetworkPolicy check"): `live_check(cluster, &LiveOptions)` (= `targets` + `netpol_live_check`, what the CLI and the studio call), `targets(cluster)` (deployed agents with the policy `grauwolf-mtls-callers`, ports as the doctor finds them) and `netpol_live_check(cluster, targets, &LiveOptions) -> LiveCheckResult` replace the doctor's warning "NetworkPolicy enforcement" with a measurement, only when asked. **Cluster writes**: the namespace `grauwolf-netpol-check` (labels `app.kubernetes.io/managed-by=grauwolf-k8-ops`, `grauwolf.io/component=netpol-check`, restricted Pod Security, never an agent label) and one Job in it (busybox `nc -z -w 3` against `<service>.<namespace>.svc` for the http and the mTLS port of every target, a restricted-clean pod without service account token, `backoffLimit 0`, `activeDeadlineSeconds 60`, `ttlSecondsAfterFinished 120`; image `LiveOptions::image`, default `busybox:1.36`). The pod's log has one `PROBE <namespace> <port> open|closed` line per probe; verdict per target: mTLS closed and http open = enforced, mTLS open = not enforced, anything else = inconclusive; overall `Level` ok/fail/warn; `LiveCheckResult::to_check()` is the replacement row. The Job and the namespace are deleted whatever happened (unless `keep`); a namespace of that name without both labels is refused and never touched; no target means nothing is created. A kept or leftover probe namespace of ours is reused.

- `overview` (owner's request 2026-11-22, the studio's KUBERNETES tab): `list(cluster) -> Vec<AgentRow>` – every namespace with the agent labels (one being deleted left out) with owner annotation, creation time, the Deployment (`DeploymentRow`: image, digest from the reference or a pod's image ID, replicas wanted/ready/updated, strategy, `rolled_out`, the latest condition's message), the pods (`PodRow`: phase, ready, restarts, waiting or terminated reason, start time), the Service's ports, the Ingress (hosts, tls) and whether the NetworkPolicy `grauwolf-egress` exists; `find_agent(cluster, namespace)` (the agent and owner of a namespace with the agent labels, else `None` – the guard before anything is read or removed in a namespace); `logs`/`logs_stream` (a pod's log with a tail, `previous`, follow); `plan_undeploy`/`execute_undeploy`/`undeploy` – exactly what `agent undeploy` removes (Deployment, Service, Ingress, ConfigMap `grauwolf-agent`, NetworkPolicy `grauwolf-egress`, with `purge_data` the claim `<agent>-data`), steps `deleted` or `absent`; identity, OpenBao role and secrets, the namespace and the callers stay. `grauwolf-k8-ops agent undeploy` prints the plan and calls `execute_undeploy`; its tests are unchanged.
- Feature `testing` (`testing.rs`): a fake cluster with SPIRE installed and a fake OpenBao behind the service proxy (`fake_env`, `BaoState`, `bao_call`), shared by the tests of `grauwolf-k8-ops-app` and `grauwolf-studio`.

## Allowed dependencies
- grauwolf crates: grauwolf-agent-deploy, grauwolf-k8s, grauwolf-openbao
- External: serde_json, getrandom (the server token), tokio (time: the wait for the live check's Job), clap (optional, feature `clap`; dev: tokio)

## Invariants
- Nothing prints and nothing reads the environment, a file or the terminal; the caller hands in the settings and the OpenBao token.
- A token never appears in a result or an error.

## Tests
`tests/doctor.rs`, `tests/add.rs`, `tests/overview.rs` and `tests/netpol_check.rs` (feature `testing`) run the library against the fake; the CLI's output is guarded by the tests of `grauwolf-k8-ops-app`, which stay unchanged.

## Working on this crate
- TDD: one test case per cycle, test + implementation + docs in one commit.
- `cargo test -p grauwolf-cluster-setup`; before the commit `cargo fmt --all` and `cargo xtask check --affected`.
- Update this file when purpose, API, dependencies, or invariants change.
