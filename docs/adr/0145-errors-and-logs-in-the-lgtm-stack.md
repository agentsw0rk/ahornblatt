# ADR-0145: Errors and logs of the studio, the agents and the cluster services in the LGTM stack

- **Status:** Accepted (owner, 2026-12-08: open questions decided as recommended; stage 1 starts)
- **Date:** 2026-12-08
- **Related:** ADR-0049 (OpenTelemetry), ADR-0110 (egress), ADR-0111 (Txn-Tokens never in logs), ADR-0120/ADR-0121 (`ahornblatt-k8-ops`, `agent deploy --otel`), ADR-0123 (traces across agents), ADR-0126 (ahornblatt studio), ADR-0128 H15 (`observability` of the harness, F14.36), ADR-0137 (studio in Kubernetes, Cloudflare tunnel), ADR-0144 (delegation probe). Features F14.57–F14.62.

## Context
The owner (2026-12-08): errors of the studio, the agents, the identity service and the delegation probe should land in the LGTM stack that already runs in his cluster, so that he **and the assistant** (which works in a dev container without cluster rights) can see which errors happened when.

Trigger: a test call from the studio failed with `502`. Cloudflare, in front of the studio, replaced the body with its own page, and the studio logged nothing, so neither the owner nor the assistant could see the reason. Commit `4c98beb1` fixed that one place (`424` and a stderr line in `test_call.rs`); the other places still answer `502` without a log line.

### The cluster (owner, 2026-12-08; not all verified)
- Namespace `lgtm` with one pod `lgtm`, very likely the all-in-one image `grafana/otel-lgtm`: Grafana on 3000, an OpenTelemetry collector with OTLP gRPC 4317 and OTLP/HTTP 4318, and Loki, Tempo and Prometheus inside. **Not verified:** the image, the ports of the Service, whether the data is on a volume.
- Namespace `monitoring`: `prometheus-agent-server` (agent mode, remote_write target unknown, probably `lgtm`), `kube-state-metrics`, `node-exporter`. Observed: the last two restart about every 8 hours (31 times in 10 days). Out of scope here; worth its own look.
- **No collector for pod logs.** Whatever a pod writes to stderr is gone when the pod goes.
- Cloudflare (tunnel `cloudflared`, ADR-0137) is the only way in to the studio.
- The assistant has no kubectl and must not get cluster rights.

### What the code does today
| Piece | State | Where |
|---|---|---|
| Agent traces | `OtelFeature` turns agent events into GenAI spans; `spec serve --otel` / `AHORNBLATT_OTEL=1` export via OTLP/HTTP to `OTEL_EXPORTER_OTLP_ENDPOINT`; `--otel-content` adds prompts and answers | ahornblatt-otel `src/lib.rs`; ahornblatt-host `src/config.rs:250-316`; ahornblatt-server `src/service.rs:168-194` |
| Deploy switches | `agent deploy --otel [--otel-endpoint] [--otel-content]`, default endpoint `http://lgtm.lgtm.svc:4318`; the harness's `observability` carries the same (H15) | ahornblatt-k8-ops-app `src/cli.rs:425-439`, `src/agent.rs:194-357`; ahornblatt-spec-model `src/harness.rs:93` (`DEFAULT_OTEL_ENDPOINT`); ahornblatt-agent-deploy `src/harness.rs:277-287` (`otel_of`), `src/objects.rs:104-113` (the env of the pod), `src/names.rs:32-43` (reserved names) |
| Egress for OTLP | with `--otel` the endpoint is a destination (`OpenTelemetry (OTLP)`); a `<svc>.<ns>.svc` host is allowed by namespace and the pod port read from its Service, so `lgtm.lgtm.svc:4318` works across namespaces without more | ahornblatt-egress `src/derive.rs:75-82`; ahornblatt-agent-deploy `src/egress.rs:1-15`, `:749-775`, test at `:868` |
| Workspace default endpoint | missing: F14.36 lists `[harness] otel_endpoint` as not done; every harness must switch `observability.otel` itself | E14 F14.36 |
| Agent events | `AHORNBLATT_EVENTS` writes every event as a JSON line to stderr | ahornblatt-host `src/config.rs:253`; ahornblatt-server `src/service.rs:64-81` |
| Studio logs | a few free-text `eprintln!`: the start line (`lib.rs:395`), a failed assistant answer (`assistant.rs:1220`), the failed test call (`test_call.rs`, since `4c98beb1`) | ahornblatt-studio |
| Studio API errors | one type `ApiError { status, code, message, … }` and one `IntoResponse` (`error.rs`); 24 places answer `502`, one `503`, one `504`, one `424` (18 files) – none of them is logged | ahornblatt-studio `src/error.rs` |
| Studio router | `Router::new()` with `/health`, `.nest("/api/v1", api::routes(..))`, MCP; no middleware, no request id | ahornblatt-studio `src/lib.rs:352-358`, `src/api.rs:717` |
| Studio and OTLP | the studio links `ahornblatt-host` with feature `otel` (`Cargo.toml:31`) but starts no exporter; Runs in the studio export nothing | ahornblatt-studio |
| Identity service | free-text `eprintln!`: start, refused token, refused grant, policy reload, grant use | ahornblatt-server `src/identity.rs:107,157,236`; ahornblatt-identity `src/policy.rs:172`, `src/service_grants.rs:119,153,238` |
| Delegation probe | one line per call (calling agent, `txn`, status), no token, no name | ahornblatt-server `src/probe.rs:196`, start `:405` |

## Decision

### D1 Pod logs: one collector, apps keep writing to stderr
**Grafana Alloy as a DaemonSet** reads `/var/log/pods` of selected namespaces and sends the lines via OTLP/HTTP to `lgtm.lgtm.svc:4318`. Selected are namespaces with the label `ahornblatt.io/agent` or `ahornblatt.io/component` (studio, identity service, delegation probe – `ahornblatt-k8-ops` sets these labels already) plus `ahornblatt-builds`. Labels on each line: `namespace`, `pod`, `container`, `app` (the agent or component).

*Why not apps exporting OTLP logs themselves:* every binary would need an exporter and an endpoint; a panic, a failed start or a crash loop – the cases that matter most – are exactly the lines a process cannot send any more. stderr is already there, and `kubectl logs` keeps working.

*Why Alloy and not the collector's filelog receiver:* both work; Alloy has a maintained Helm chart with Kubernetes discovery and the needed RBAC, and it is the collector Grafana documents for Loki.

**Installed with the upstream Helm chart and a values file we keep in the docs** (next to the user-guide chapter, not under `docs/user-guide/examples/`, whose files are tested as specs), not with a new `ahornblatt-k8-ops observability install`. The owner prefers less own maintenance; a DaemonSet with hostPath mounts, RBAC and the Alloy configuration language is something its chart follows over versions, and we would have to follow it by hand. `ahornblatt-k8-ops` installs identity and probe because those objects encode our own rules (SPIFFE IDs, policies); a log collector does not. `ahornblatt-k8-ops doctor` gets one read-only line: "pod logs: an Alloy DaemonSet is running / none found" (F14.59).

### D2 One structured log line format
Studio, identity service and delegation probe write **one JSON object per line** to stderr; free text stays only in the start line. Fields:

```json
{"ts":"2026-12-08T14:25:04.123Z","level":"error","component":"studio","event":"api_error",
 "method":"POST","route":"/api/v1/workspaces/{id}/harnesses/test-call","status":424,
 "code":"agent_refused","workspace":"notes","request_id":"r-7f3a9c","cf_ray":"8f1c…-FRA",
 "msg":"the agent answered 401 Unauthorized: …"}
```

- `level`: `error` for 5xx and 424, `warn` for 401/403/409, `info` for other 4xx; `component`: `studio`, `identity`, `delegation-probe`, `agent`; `event`: a stable name (`api_error`, `token_refused`, `grant_used`, `probe_call`, …); `code`: the stable code the API already has.
- Agents keep the existing event lines (`AHORNBLATT_EVENTS`, JSON) and their traces; their own error lines (start, configuration) move to the same shape.
- A small writer per binary (`log_line(component, level, event, fields)` with `serde_json`), no logging framework: there are a dozen call sites, not hundreds.

**What may be in a line.** Never: tokens of any kind (access, refresh, Txn-Tokens, server tokens, MCP token), `Authorization`/`Cookie`/`Txn-Token` headers, secret values, request or response bodies, prompts, model answers, tool arguments and results (those only in spans and only with `--otel-content`). Allowed: the person's **`oid`** (a pseudonymous id, needed to say "this person's calls fail") and the `txn` id of a Txn-Token (an id, not the token); **not** names, UPNs or e-mail addresses – the probe's page may show them, its log line does not (as today). This follows ADR-0111 ("never shown to the model, never logged"). The writer masks anything that looks like a JWT (`eyJ…\.…\.…`) or `Bearer …` before it writes, as a second net behind messages that are clean by construction; a test feeds it such strings.

### D3 The studio: one central place for every error
- `ApiError::into_response` adds a small extension (`ErrorLog { code, message }`) to the response. A middleware on `api::routes` (added with `route_layer`, so axum's `MatchedPath` gives the route **template**, not the path with names) writes one D2 line for every response with status 400 or above that carries the extension, with method, route, status, code, the workspace id from the path, the message, a request id and Cloudflare's `cf-ray` header if present. Responses without the extension (static files, MCP) are not logged by it. The `eprintln!` in `test_call.rs` goes away.
- **Request id:** generated per request (8 random hex characters), sent back as `x-request-id` and added to the error body (`error.request_id`), so the box in the UI can show "request r-7f3a9c" and the owner or the assistant can search for it. `cf_ray` connects a Cloudflare error page (it shows the Ray ID) to the line.
- **Status mapping for upstream failures: `502`, `503` and `504` become `424 Failed Dependency`** in `ApiError::into_response`, the one place every error passes (an upstream status is answered as 424; the code says what failed). *Why 424 and not "keep 502 and log":* the log helps the owner and the assistant, but the person at the browser still sees Cloudflare's page instead of the reason; Cloudflare replaces the body of some 5xx answers of the origin (observed for 502) and passes 4xx bodies through unchanged. 424 is what `4c98beb1` already chose, the UI already treats it as an error with a message, and the codes stay stable. `500` stays `500` (a bug in the studio; to be checked whether Cloudflare passes its body, open question Q3). The OpenAPI descriptions of the changed routes are updated in the same commit.

### D4 Traces: a workspace default for every harness
- `[harness] otel_endpoint` in `ahornblatt.toml` (the gap F14.36 names) replaces `DEFAULT_OTEL_ENDPOINT` for harnesses of the workspace, and `[harness] otel = true` switches traces on for every harness **without an `observability` section**; a harness that has one is taken as it is (no tri-state field needed). `otel_content` never has a workspace default. Studio Deploy, `k8s/` and `agent deploy --harness` read it through the same function as `ollama_host` (`ahornblatt_agent_tree`), so the Deployment and the egress policy agree. The Deploy dialog shows "traces: on (workspace default)".
- **Studio spans are optional and later** (F14.61): the studio could start `OtelTracing` (it links the feature already) for its own Runs and one span per API request with the request id; not needed for the goal, because the error line already has what the owner asked for. The studio's own egress is not limited today, so nothing else is needed then.

### D5 Access for the assistant: read-only Grafana token, Grafana behind Cloudflare Access
- The owner creates a Grafana **service account with role Viewer** and a token, and stores it in `/workspace/.env` as `GRAFANA_TOKEN` (with `GRAFANA_URL`). **The token can read every log and trace in the stack** – all namespaces the collector reads, not only ahornblatt's. That is acceptable because D2 keeps secrets and content out of the lines; it is still the owner's decision.
- **Reachability: a hostname for Grafana in the existing Cloudflare tunnel, protected by Cloudflare Access** with a service token (`CF_ACCESS_CLIENT_ID`/`CF_ACCESS_CLIENT_SECRET` in the same `.env`). *Why not a port-forward:* it needs the owner's terminal open and a path from the dev container to the owner's localhost; Access works from anywhere and is how the studio is already reached. Loki, Tempo and the OTLP ports stay reachable **only inside the cluster**; only Grafana's UI/API gets a hostname. A port-forward stays the fallback for a first try.
- **Helper `scripts/grafana-query.sh`** (no cluster access, independent of `ahornblatt-k8-ops`): `grafana-query.sh loki '<logql>' [--since 1h] [--limit 200]`, `grafana-query.sh tempo <trace id>`, `grafana-query.sh errors [--since 1h]` (shortcut for `{component=~".+"} | json | level="error"`). It reads `.env` itself, finds the datasources by type via `/api/datasources`, and calls Grafana's datasource proxy (`/api/datasources/proxy/uid/<uid>/loki/api/v1/query_range`, `…/api/traces/<id>`). The headers go to curl on stdin (`-H @-`), never as arguments (visible in `ps`) or in output; `set -x` is refused. Output: one compact line per log entry (time, component, level, code, msg), raw JSON with `--json`.
- A line in `CLAUDE.md` (Environment) tells future sessions the helper exists.

### D6 Retention and persistence
If the `lgtm` pod keeps its data only in the container, every restart loses it. Recommended: a PVC of 10 GiB for the image's data directory and a retention of **7 days** for logs and traces (enough to look back over a week of work; the owner's cluster is small). For a dev stack "lost on restart" is acceptable as a first stage, but then the assistant cannot look back over a restart of `lgtm` – the owner decides after verifying (Q1).

### D7 The studio UI (optional, later)
Next to a failed Run, test call or Deploy: "Open in Grafana" with the time range (±5 minutes) and the labels (`namespace`, `request_id`) filled into an Explore link, shown only when the workspace sets `[studio] grafana_url` (F14.62). Not needed for the goal; useful once the owner works from the UI.

## Stages
1. **Studio error log and status mapping** (no cluster change, helps at once): writer with masking and its test; `ErrorLog` extension and the middleware with route template, workspace, request id, `cf_ray`; upstream 5xx → 424 with the OpenAPI and UI updates; `error.request_id` in the box. About 4 commits.
2. **Identity service and probe** in the D2 format (start lines stay text). About 2 commits.
3. **Collector**: values file, the user-guide section "Logs in Grafana" (and the developer guide), `doctor` line. About 2 commits; the owner installs.
4. **Workspace OTLP default** (`[harness] otel`, `[harness] otel_endpoint`) in Deploy, `k8s/` and `agent deploy --harness`, F14.36 updated. About 3 commits.
5. **Grafana helper** for the assistant plus the `CLAUDE.md` line. About 2 commits; the owner creates token and Access.
6. Later: studio spans (F14.61), "Open in Grafana" (F14.62).

## Owner's walkthrough
1. Verify the stack: `kubectl -n lgtm get pod lgtm -o jsonpath='{.spec.containers[*].image}'`, `kubectl -n lgtm get svc -o wide`, `kubectl -n lgtm get pod lgtm -o jsonpath='{.spec.volumes}'` – tell the assistant image, ports, volume.
2. If there is no volume: add a PVC (D6) or accept data loss on restart.
3. Install Alloy with the values file of stage 3 (`helm install alloy grafana/alloy -n lgtm -f …`); check in Grafana Explore that `{k8s_namespace_name="ahornblatt-studio"}` shows lines.
4. Set `[harness] otel = true` (and `otel_endpoint` if the Service differs) in the workspace's `ahornblatt.toml`; redeploy the agents.
5. In Grafana: service account `assistant`, role Viewer, token; a tunnel hostname for Grafana with a Cloudflare Access policy and a service token; put `GRAFANA_URL`, `GRAFANA_TOKEN`, `CF_ACCESS_CLIENT_ID`, `CF_ACCESS_CLIENT_SECRET` into `/workspace/.env`.
6. The assistant runs `scripts/grafana-query.sh errors --since 1h` and reads the failures itself.

## Implementation notes (stage 1, 2026-12-08)
- `log.rs` (`format_line`, `log_line`, `mask`, `Sink`): the writer; masking covers JWTs, `Bearer` words, the value of `Authorization`/`Cookie`/`Txn-Token` headers and known token prefixes (`hvs.`, `ghp_`, …). The sink is `StudioConfig::log_sink` (stderr; tests capture).
- `error::log_api_errors` is the middleware (`route_layer` on `/api/v1`); the request id lives in a task-local, so `ApiError::into_response` puts it into the body without access to the request. The `ErrorLog` extension carries code and message. The `eprintln!` of the test call is gone.
- The mapping 502/503/504 to 424 is in `ApiError::into_response`; the `utoipa` responses, `openapi.json`, `schema.d.ts` and the tests follow. The frontend appends `(request <id>)` to the message in `unwrap` and in the test call box.
- Not done in stage 1: `/health` and MCP answers are not logged (no `ApiError`); the start line and the assistant's `eprintln!` stay free text.

## Implementation notes (stage 2, 2026-12-10)
- The writer moved from the studio to `ahornblatt-identity::log` (the lowest crate the identity service, the probe and the studio all use; re-exported as `ahornblatt_server::log`, the studio's `log` is that re-export). One writer, no copy.
- Identity service: `IdentityService::log`/`with_log_sink`; events `token_refused` (caller SPIFFE ID, status, message), `grant_refused`, `grant_created`, `grant_used` (oid, grant, agent, trigger, txn), `grant_revoked`; the policy reload lines (`policy_reloaded`, `policy_not_reloaded`) go to stderr directly. Probe: `probe_call` (calling agent, txn, status; component `probe`), `Probe::with_log_sink`. The start lines stay text.

## Implementation notes (stage 3, 2026-12-10)
- `docs/user-guide/alloy-values.yaml` for `grafana/alloy`: DaemonSet, each Alloy discovers the pods of its own node (`spec.nodeName` selector), keeps namespaces with the label `ahornblatt.io/agent`/`ahornblatt.io/component` or `ahornblatt-builds` (namespace labels via `attach_metadata`), reads the logs through the Kubernetes API (`loki.source.kubernetes`, so no hostPath mount) and sends OTLP/HTTP to `lgtm.lgtm.svc:4318`; labels `namespace`, `pod`, `container`, `app` through the hint `loki.attribute.labels`. **Not verified against a cluster:** the Alloy syntax of the file and the label mapping in the all-in-one image; step 3 of the walkthrough checks it in Explore.
- `doctor` (`cluster_setup::doctor::pod_logs_line`): ok without an Alloy DaemonSet (optional), ok when all pods are ready, warn otherwise.

## Implementation notes (stage 4, 2026-12-10)
- `HarnessConfig.otel`/`otel_endpoint` (`ahornblatt-agent-tree`); `ahornblatt_agent_deploy::harness::{with_workspace_traces, for_harness_file}` give the effective harness to the studio's Deploy, the egress view and the `k8s/` writer after a build; the CLI (`agent deploy --harness`) applies the same rule in `agent.rs` (a flag `--otel` does not conflict with the workspace default). Not done: the Deploy dialog's text "traces: on (workspace default)".

## Implementation notes (stage 6, 2026-12-10)
- `OtelTracing::record_request` / `from_provider` (`ahornblatt-host`); the middleware `error::log_api_errors` records one server span per API request (name `<method> <route template>`, `http.request.method`, `http.route`, `http.response.status_code`, `ahornblatt.request_id`; error for 5xx and 424). `StudioConfig::with_tracing`; `main` starts `OtelTracing::init(None)` only when `OTEL_EXPORTER_OTLP_ENDPOINT` or `…_TRACES_ENDPOINT` is set and shuts it down after `serve`.
- **Not done (left in this stage):** spans for the studio's own Runs (they use `ahornblatt-host` loaders without a tracing feature; hooking the `OtelFeature` into `Runs` is a separate change), and the studio's Deployment does not set the variable (use the Deployment's env by hand). "Open in Grafana" (F14.62 UI part) stays out.

## Implementation notes (stage 5, 2026-12-10)
- `scripts/grafana-query.sh` is **private** (in `.public-exclude` with its test, like `studio-update.sh`): it names the owner's `.env` keys and belongs to the assistant's working setup. `errors` is `{k8s_namespace_name=~".+"} | json | level="error"` (all components, the studio's `api_error` lines among them). Without `--json` one line per entry: time, component, level, code or event, message; the data sources are found by type through `/api/datasources`. Headers on curl's stdin (`-H @-`), `GRAFANA_ENV_FILE` overrides the `.env` path (tests). Test `xtask/tests/grafana_query_script.rs` with a fake `curl`.
- The CLAUDE.md line is in Environment. **Not done:** "Open in Grafana" in the studio UI (D7, F14.62's later part), as agreed.

## Tests
- Writer: field set and order, every level; masking of a JWT, `Bearer …`, a header-shaped string; an `oid` passes, nothing else from the person.
- Studio: an integration test per status class through the real router (a route answering 404, 409, 424, 500) checks the captured line (route template, not the path; workspace; `request_id` equal to the header and the body); an upstream `502` from a fake agent arrives as `424` with its code; no token of the test call fixture appears in the line (extends `tests/test_call.rs`). The writer takes a sink so tests capture instead of reading stderr.
- Identity/probe: refused token and probe call produce one D2 line without token and without name/UPN.
- Workspace default: a harness without `observability` gets the env and the egress destination; one with `observability.otel: false` does not; `otel_content` never by default.
- Helper: a test script with a fake `curl` first on `PATH` that records arguments and stdin: the token never appears in the arguments or the output; a missing `.env` value fails with its name.
- The collector itself is checked by the owner (walkthrough 3), not in CI.

## Consequences
- The owner and the assistant see failures of the studio, the agents and the identity services with time, route and reason, also when Cloudflare hides the body; the assistant needs no cluster rights.
- Clients that expected `502` from the studio API now get `424` (the studio's own frontend only; no external client is known).
- A third-party component (Alloy) runs in the cluster; its upgrades are the chart's.
- The viewer token is a read key to all logs of the cluster; losing `.env` means rotating it.

## Decisions of the owner (2026-12-08)
- **Q1** stays a check: the three commands of walkthrough 1 before stage 3.
- **Q2** Alloy runs in namespace `lgtm`.
- **Q3** stays a check: watch the first real `500` behind Cloudflare after stage 1.
- **Q4** Grafana through Cloudflare Access, not a port-forward (D5).
- **Q5** 7 days on a 10 GiB PVC.
- **Q6** `oid` may appear in logs; names and UPNs never (D2).
- **Q7** Metrics and the restarts of `kube-state-metrics`/`node-exporter` are a separate topic.

