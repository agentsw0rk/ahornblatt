# ADR-0144: Delegation probe and runs as the signed-in person – testing the delegation chain end to end from ahornblatt studio

- **Status:** Accepted (owner, 2026-12-08: open questions decided as recommended; Part 1 first)
- **Date:** 2026-12-08
- **Related:** ADR-0109 (callers by SPIFFE ID), ADR-0110 (SPIRE, OpenBao, egress), ADR-0111 (delegation with Txn-Tokens; addendum 2026-12-08 "Studio sign-in", F14.53), ADR-0118/ADR-0120 (lean programs, `ahornblatt-k8-ops`), ADR-0126 (ahornblatt studio), ADR-0128 (harness), ADR-0135 (network for tools), ADR-0137 (studio in Kubernetes, F14.46), ADR-0141 (package `fetch`, `auth` in network grants).

## Context
The owner (2026-12-08): "I want to test the delegation workflow end to end from the studio. I create an agent with a harness, give it the package tool `fetch`, and point it at a probe app in Kubernetes. Then I run it and expect my Entra ID account to arrive and work in the probe app." The probe has nothing to do with a model: it is a plain service that shows, call by call, whether the caller's workload identity and the person's Txn-Token are valid.

What exists today (checked in the code):

| Piece | State | Where |
|---|---|---|
| `auth` in a package grant | `grant_with_auth` turns `network.auth.<host>.spiffe` into a `ClientAuth`; `GuardedToolHttp` installs the `Identity` hop hook for those hosts | ahornblatt-host `tool_network.rs`, ahornblatt-http-guard `tool_http.rs` |
| Txn-Token on a tool request | `Identity::on_hop` adds `ahornblatt_tools::delegation_header()` **only for a host with an `auth` entry** (after mTLS/JWT-SVID, https only); other hosts get nothing | ahornblatt-http-guard `identity.rs` |
| Scope of the token | `with_delegation` is a thread-local scope that holds for the polled future; the server wraps every run in it (`run_agent`, ahornblatt-server `lib.rs`); the sandbox runs a v2 tool with `call_async` on a fiber of the same thread, and the interpreter spawns no tasks, so the host import `http_request` sees the scope | ahornblatt-tools `delegation.rs`, ahornblatt-sandbox `lib.rs` |
| A test of that path | **none.** The host's slow test `package_network` checks the JWT-SVID of a package tool, not the `Txn-Token`; the delegation tests cover A2A and MCP only | ahornblatt-host `tests/package_network.rs`, ahornblatt-server `tests/delegation.rs` |
| Private address of a cluster host | allowed because the grant lists the host exactly; egress derives a cluster host with any port of its Service | ahornblatt-http-guard `guard.rs`, ahornblatt-egress `derive.rs` |
| Verifying a Txn-Token | `IdentityClient::verify`: signature from the cached JWKS, `typ`, `aud` = own trust domain, `exp`; **`iss` is not checked** (`check(.., None, now)`) | ahornblatt-identity `agent.rs`, `txn.rs` |
| Test call as the person | the studio sends the person's Entra access token to the **deployed** agent; the agent exchanges it (entry) | ADR-0111 addendum, studio `test_call.rs` |
| Studio Deploy and the identity service | `render_harness` sets `identity: None`: an agent deployed by the studio has no `AHORNBLATT_IDENTITY_URL`, so the test call as the person is refused; only `ahornblatt-k8-ops agent deploy --identity` sets it | ahornblatt-agent-deploy `harness.rs` |
| Studio Run | runs the spec in the studio process (`work` in studio `runs.rs`, inside two `tokio::spawn`), without `with_delegation` | studio `runs.rs` |
| Studio pod identity | the studio's Deployment has no CSI volume `csi.spiffe.io`, no `SPIFFE_ENDPOINT_SOCKET`, no ClusterSPIFFEID: **the studio has no SVID**; the studio in Kubernetes (F14.46) is not yet tried in a real cluster | ahornblatt-agent-deploy `studio.rs` |
| Who may enter | the identity service's policy `callers` (SPIFFE ID or prefix); `identity allow` names agents or triggers only; the service's mTLS port admits only namespaces labelled `ahornblatt.io/agent` | ahornblatt-k8-ops-app `identity.rs` |

So the chain works in code up to the agent; missing are the probe, a test of the Txn-Token on a package tool request, the identity setting for the studio's Deploy, and a Run that acts for the person.

## Decision

### Part 1 – the probe

#### D1 Where it lives
- **Service:** `ahornblatt delegation-probe serve`, a command of the CLI image (like `ahornblatt identity serve`, ADR-0111). Code: a module `probe` in ahornblatt-server (it has the mTLS listener `SpiffeInbound`/`TlsListener`, the peer's SPIFFE ID and the identity client); the CLI only parses and starts it. No model, no spec, no tool code.
- **Install:** `ahornblatt-k8-ops delegation-probe install --image <cli image> [--namespace delegation-probe] | remove | status [--json]`, a module `probe` next to `identity` in ahornblatt-k8-ops-app (ADR-0120: the operator program installs cluster services; ADR-0118: no other app crate is pulled in). It writes, each `created|updated|unchanged`: namespace (restricted, labels `app.kubernetes.io/managed-by: ahornblatt-k8-ops`, `ahornblatt.io/component=delegation-probe`), ServiceAccount, ClusterSPIFFEID for `spiffe://<td>/ns/delegation-probe/sa/delegation-probe`, Deployment (one replica, restricted-PSS clean, CSI volume, `SPIFFE_ENDPOINT_SOCKET`, `AHORNBLATT_IDENTITY_URL` = the identity service's URL read from its install), Service (`https` 443 → container port `mtls` 8443; `http` 8080 for `/health` only), NetworkPolicy `ahornblatt-probe-ingress`. `install` refuses without an installed identity service and names `identity install`. `remove` deletes only a namespace with the probe's labels. `status` prints readiness, the probe's SPIFFE ID and the port-forward command of D4.

#### D2 The endpoint `POST|GET /whoami` (mTLS port only)
The TLS listener requires a client certificate of the own trust domain (the bundle from the Workload API); a handshake without one never reaches the handler. Each request is checked in this order, every check recorded with its result and reason:

1. **caller** – the peer's SPIFFE ID; must be in the own trust domain (D5).
2. **txn_token present** – the `Txn-Token` header.
3. **txn_token valid** – `IdentityClient::verify` (signature from the identity service's JWKS, `typ`, `aud` = trust domain, `exp`) plus **`iss`** equal to the identity service's issuer (new: `/api/identity/config` names `issuer`; the agents' verifier does not check it today, the probe does, and the agents may adopt it later).

Answer: `200` when all pass, else `401` (`403` for a caller of another trust domain), always JSON:
```json
{ "verified": true,
  "person": { "oid": "…", "name": "Anna Example", "upn": "anna@example.com" },
  "txn": "…", "purpose": null, "requested_by": "spiffe://agentswork.de/ns/notes/sa/notes",
  "calling_agent": "spiffe://agentswork.de/ns/notes/sa/notes",
  "expires_in": 812,
  "checks": [ { "check": "caller", "ok": true, "reason": "spiffe://… in agentswork.de" },
              { "check": "txn_token_present", "ok": true, "reason": "header Txn-Token" },
              { "check": "txn_token_valid", "ok": true, "reason": "signature, typ, iss, aud, exp" } ] }
```
`requested_by` is `req_wl` (the entry workload), `calling_agent` the peer of this hop; with the test call both are the agent, with a Run as the person (Part 2) both are the studio. The body of the request is ignored, so `fetch` with GET is enough. The answer is plain JSON so the agent's model can read it and repeat it.

#### D3 The page and the counter-checks
`GET /` lists the last 50 calls (in memory, newest first, lost on restart): time, calling agent, person (name, upn, oid), `txn`, each check green or red with its reason. Three buttons run self-tests against the **same verification function** the endpoint uses and show the status it would answer:
- **tampered:** the last verified token with one character of the payload changed → signature fails → `401`.
- **no token:** → `401 no Txn-Token`.
- **expired:** the last verified token checked with the clock set past `exp` plus the leeway (a `verify_at(token, now)` next to `verify`, so no second signing key and no waiting) → `401 expired`.

Tampered and expired need one real call first; before it the buttons say "make one call first". The last token is kept in memory only for these tests, replaced by the next one, never shown, logged or returned. **No token in any log line, answer or page**; log lines name the caller, the `txn` and the result.

#### D4 Who sees the page
The page shows names, UPNs and object IDs of people, so it is not on any network path: page and self-tests listen on `127.0.0.1:8081` inside the pod and are reached only by `kubectl port-forward -n delegation-probe deploy/delegation-probe 8081` (port-forward reaches the pod's loopback and needs the cluster rights of an operator). No Ingress, no route on the pod IP; `/health` on 8080 carries no data. Rejected: an Ingress behind the studio's protection (one more public host for a test tool, and the protection in front of the studio is the only guard there).

#### D5 Who may call
Any workload of the own trust domain: it is a probe, and the point is to see what arrives. The NetworkPolicy admits the mTLS port from namespaces labelled `ahornblatt.io/agent` and from the studio's namespace (`ahornblatt.io/component=studio`), nothing else. A list of allowed callers is not offered (open question 3).

#### D6 How the agent reaches it
The spec of the agent (the harness's root spec):
```json
"tool_packages": [
  { "git": "https://github.com/agentsw0rk/ahornblatt-tool-packages.git", "path": "fetch", "tag": "fetch-v0.1.0",
    "network": { "fetch": {
      "allowed_hosts": ["delegation-probe.delegation-probe.svc"],
      "auth": { "delegation-probe.delegation-probe.svc": {
        "spiffe": { "id": "spiffe://agentswork.de/ns/delegation-probe/sa/delegation-probe" } } } } } }
]
```
with a system prompt such as "Call https://delegation-probe.delegation-probe.svc/whoami with fetch and report the person and every check." `mode` stays `mtls` (the default): the agent presents its X.509-SVID and accepts the probe only with exactly that ID; `jwt` is not offered by the probe (it is for servers behind a TLS-terminating ingress). Because the host has an `auth` entry, the hop hook adds the run's `Txn-Token`; to a host without one it adds nothing (ADR-0111, ADR-0141 decision 8). **Egress:** with `egress: true` in the harness the policy gets the probe's Service pods on all their ports (cluster host, any port) and the identity service from `--identity`; nothing to write by hand.

#### D7 Identity in the harness, so the studio's Deploy can do it
A harness field `identity: true` (like `egress: true`, ADR-0128 H12): `render_harness` fills `DeployInput.identity` with the identity service's URL and SPIFFE ID (read like `agent deploy --identity` does; missing service: the Deploy is refused with `identity install` as the next step), and the egress policy gets the identity service as destination. `agent deploy --harness` reads the same field; `--identity` next to it is refused by `one_source`. Without this the test call as the person (F14.53) cannot work for an agent the studio deployed. The agent still needs `ahornblatt-k8-ops identity allow <agent>`; the studio shows that command when the test call answers `403`.

### Part 2 – Run as the signed-in person

#### D8 What the Run does
The Run dialog gets the same "Run as <name>" toggle as the test call (off by default, only when signed in). With it on, the studio:
1. takes the person's access token (`entra_signin`, refreshed as today),
2. exchanges it at the identity service's `/api/identity/token` as an **entry** with its own workload identity (`ahornblatt_host::identity::agent_client` from `AHORNBLATT_IDENTITY_URL`; `exchange`, purpose `studio-run`), getting a `TxnToken`,
3. runs the turn inside `with_delegation(RunDelegation)` – around `work` **inside** the inner `tokio::spawn` of `spawn_turn`, since a spawned task does not inherit the scope – and sets `extras.on_behalf_of`, so events and traces show the person,
4. renews the token near `exp` (`RunDelegation`, up to `chain_exp`, 8 h at most); a chat's next turn exchanges again.

Then `fetch` to the probe carries the **studio's** SVID and the Txn-Token; A2A and MCP hops of the run carry them too. The probe shows `calling_agent` = `requested_by` = the studio's SPIFFE ID.

#### D9 The studio's workload identity
`ahornblatt-k8-ops studio deploy` adds what agents have: a ClusterSPIFFEID for `spiffe://<td>/ns/<studio ns>/sa/ahornblatt-studio`, the CSI volume, `SPIFFE_ENDPOINT_SOCKET`, `SPIFFE_FETCH_TIMEOUT`, and with `--identity` the variables `AHORNBLATT_IDENTITY_URL` / `AHORNBLATT_IDENTITY_SPIFFE_ID`. The identity service's ingress policy admits the studio's namespace on the mTLS port (one more `from` entry, written by `identity install` when a studio exists and by `studio deploy --identity`). `identity allow --studio` writes the studio's SPIFFE ID into the policy's `callers` with the purpose `studio-run` (`deny --studio` removes it). The run environment of the studio passes `SPIFFE_ENDPOINT_SOCKET` on, so a spec with `auth` loads in the studio pod.

#### D10 When it does not work, the UI says why
The toggle is disabled with one reason, in this order: not signed in; **the studio runs outside the cluster** (no `SPIFFE_ENDPOINT_SOCKET`: "Run as a person needs the studio in the cluster with a workload identity; use the test call of the deployed agent"); no identity service configured (`AHORNBLATT_IDENTITY_URL`); the identity service refuses (`403`: "allow the studio: ahornblatt-k8-ops identity allow --studio"). Honestly: on a studio started on a laptop Part 2 is unavailable, and so is any Run of a spec whose grant has `auth` – loading fails before the run with `tool_packages.fetch.network.auth.<host>: … SPIFFE_ENDPOINT_SOCKET`. There the walkthrough uses Deploy and the test call (D7), which needs no SVID in the studio.

#### D11 Security
- The per-instance limit of the studio sign-in (ADR-0111 addendum, point 5) **widens**: today whoever reaches the studio can call deployed, reviewed agents as the signed-in person; with D8 they can run **any spec they edit** as that person, and every internal host with an `auth` grant receives her Txn-Token. Mitigations: the toggle is off per run; the studio is an entry only after the operator runs `identity allow --studio` (off by default, revocable with `deny --studio`); the purpose `studio-run` lets services refuse studio chains; the Txn-Token lives 15 minutes; every such run has `on_behalf_of` in its events and the identity service logs the entry. A real fix is a studio login per browser, which the owner decided against (protection stays in front of the studio); this ADR does not reopen it.
- The probe holds no secret but the last token in memory (D3), shows people's data only on loopback (D4), and logs no token.

## Walkthrough (what the owner does)
1. `ahornblatt-k8-ops delegation-probe install --image <cli image>`; `… status` says ready and prints the port-forward command.
2. `kubectl port-forward -n delegation-probe deploy/delegation-probe 8081`, open `http://localhost:8081`: an empty list.
3. In the studio: Settings → Sign in with Entra (device code); status shows the name.
4. Create a harness and agent `probe-caller`, `egress: true`, `identity: true` (D7).
5. Add the package `fetch` from the catalog with the grant of D6; the system prompt asks to call `/whoami` and report.
6. `ahornblatt-k8-ops agent add --harness …` (once), Deploy in the studio, `ahornblatt-k8-ops identity allow probe-caller`.
7. Test call with "Run as <name>", input "Who am I?". Expected answer: the person's name and UPN and three green checks.
8. The probe page shows the call: calling agent `…/ns/probe-caller/sa/probe-caller`, the person, `txn`, green checks. The buttons give `401` for tampered, no token and expired.
9. Counter-check without the person: test call without "Run as" → the probe shows a red `txn_token_present` (no person reached it).
10. Only with Part 2 and the studio in the cluster: `identity allow --studio`, Run with "Run as <name>"; the probe shows the studio's SPIFFE ID as caller and requester.

## Stages
1. **Txn-Token on package tool requests, tested** (1 commit): a test in ahornblatt-http-guard `tests/tool_http.rs` (`identity` module) that a request through `GuardedToolHttp` inside `with_delegation` carries `Txn-Token` to the `auth` host and not to a host without one; a slow host test with a v2 tool through the sandbox. This settles the one link that is reasoned, not tested.
2. **Probe service** (4–5 commits): verifier with checks and `iss` (`verify_at`), the `/whoami` handler, the call log and page on loopback, the self-tests, `ahornblatt delegation-probe serve`.
3. **Probe install** (3 commits): objects (golden file), `install|remove|status`, NetworkPolicy; docs (guide chapter 13 section "Testing delegation", developer guide, README line).
4. **`identity: true` in the harness** (2 commits): `render_harness`/`agent deploy --harness`, the studio's hint on `403`.
5. **Studio workload identity** (2–3 commits, D9): studio objects, `identity allow|deny --studio`, the ingress rule.
6. **Run as the person** (3–4 commits, D8, D10): API field `as_signed_in` on run start, exchange and scope in `runs.rs`, the toggle and its reasons in the frontend, the guide chapter 14.

Part 1 (stages 1–4) is enough for the walkthrough's steps 1–9 and come first.

## Tests
- **Verifier (unit):** tokens from `MemorySigner` and a JWKS on wiremock: valid → all green; one payload character changed → `401` signature; `exp` past (`verify_at`) → `401` expired; other `aud`, other `iss`, `alg: none` → `401` with the reason; no header → `401`.
- **Probe (integration):** the probe's router behind the mTLS listener of the SPIFFE test kit, a fake identity service (wiremock: `config`, `jwks.json`): a call with a client SVID and a valid token → `200` and the JSON of D2; foreign trust domain → `403`; the log holds no token (the test searches the page and the captured log for it).
- **Install:** golden objects, idempotence (`unchanged`), `remove` refuses a foreign namespace (`FakeCluster`).
- **Studio:** a run with the toggle on a fake identity client sees `delegation_header()` inside a tool; the reasons of D10 as API errors; the smoke and light e2e as usual.
- **Live:** the owner's walkthrough. No live test in CI.

## Decisions of the owner (2026-12-08)
All four recommendations accepted; Part 1 (stages 1-4) starts now:
1. No probe page in the studio; port-forward by hand.
2. `iss` is checked in every agent as a small follow-up in ahornblatt-identity, once the probe has shown it on a live chain.
3. No callers list for the probe; any workload of the trust domain, the NetworkPolicy limits the namespaces.
4. Part 2 starts after F14.46 (the studio in Kubernetes) has been tried live.

## Consequences
- The delegation chain gets a visible end point outside any agent, and the one untested link (Txn-Token on package tool requests) gets a test.
- The harness gains `identity`; the studio gains a workload identity and becomes an entry agent when the operator allows it – a deliberate widening of the per-instance sign-in, off until `identity allow --studio`.
- The probe is core code (CLI and operator program), so it is part of the public distribution; only the Run toggle and the studio's API are studio code.

## Implementation notes (Part 1, 2026-12-08)

- Stages 1-4 are done; Part 2 (stages 5-6) is not.
- The probe runs from the existing CLI image; there is no image workflow of its own.
- Deviations: the walkthrough's probe-side checks (`iss`, `aud`, `exp`) are made by `IdentityClient::verify_strict`, a new strict variant, so the existing `verify` is unchanged. `ahornblatt-k8-ops` shares the identity lookup with the studio through `ahornblatt_cluster_setup::workload::identity_endpoint` (the app crates may not depend on each other). `agent deploy --identity` next to a harness with `identity` is refused like `--egress`.
- The studio's hint on `403` of the test call (stage 4) is not built; a missing identity service is refused at Deploy with `identity install` as the next step.
- Not tested live: the whole walkthrough (cluster, Entra, real SPIRE).

## Implementation notes (Part 2, 2026-12-10)

- Stages 5 and 6 are done (F14.56). Stage 5: `studio deploy` renders the ClusterSPIFFEID `ahornblatt-studio`, the CSI volume and `SPIFFE_ENDPOINT_SOCKET`/`SPIFFE_FETCH_TIMEOUT`; `--identity` adds `AHORNBLATT_IDENTITY_URL`/`_SPIFFE_ID` and the NetworkPolicy `identity-from-<studio namespace>` in namespace `identity` (removed by `undeploy --identity`; the namespace gets no agent label); `identity allow|deny --studio` writes or removes the studio's SPIFFE ID in the policy callers with the purpose `studio-run`; `identity status` names it. Stage 6: `as_signed_in` on `POST …/runs` (`run_identity.rs`), the order of D10 as API errors (`not_signed_in`, `studio_outside_cluster`, `no_identity_service` as 409; `identity_refused` 409 with the `identity allow --studio` hint; `identity_unavailable` 424), `run_as_blocked` in `GET /settings/entra/status` for the toggle, the Trial place `Studio` with the person (light *Test as <name>*, the assistant's `run_test` with `as_signed_in`, approval asked as for `test_deployed`), and the toggle *Run as <name>* in the RUN panel.
- Deviations: `IdentityClient::exchange` has no purpose parameter (the entry exchange sends none), so `studio-run` is only the policy entry and restricts nothing by itself. `identity_refused` is a 409, not the identity service's 403, so a proxy does not mistake it for the studio's own authorization. The run reports the person as a `notice` event (`acting for <name>`); no token is in any event. A chat run exchanges again every turn.
- The studio's `ProcessEnv` already passes `SPIFFE_ENDPOINT_SOCKET` to runs (test `the_run_environment_passes_the_workload_identity_on…`), so specs with `auth` load in the pod.
- Not tested: that `delegation_header()` reaches a tool inside a real run (needs a workload identity), and everything live (cluster, SPIRE, Entra).
- Live walkthrough 2026-12-08, found: the identity service's `ahornblatt-identity-ingress` admits its mTLS port only from namespaces with `ahornblatt.io/agent`, so the probe could not fetch `/api/identity/config`. `delegation-probe install` now writes the NetworkPolicy `identity-from-<probe namespace>` in namespace `identity` (pod selector of the identity service, the probe's namespace by `kubernetes.io/metadata.name`, the mTLS port of the identity URL); `remove` deletes it, `status` reports it. The probe's namespace stays without the agent label. Test: `tests/probe.rs` checks that the policy admits the port of `AHORNBLATT_IDENTITY_URL`.
