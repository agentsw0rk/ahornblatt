# ADR-0133: Bounded retries of A2A calls

- **Status:** Accepted (User, 2026-11-24: retries in the A2A client, bounded, not aggressive, never endless)
- **Date:** 2026-11-24

## Context
In the cluster an A2A call from one agent to another failed with "A2A over HTTP: …/a2a: error decoding response body" because the called pod was replaced by a rollout at that moment; the next call worked. ADR-0065 decided that MCP and A2A do not retry after a timeout, because a tool call may have side effects. `SendMessage` is not idempotent: the server does not remove duplicates (the client's `messageId` is `ahornblatt-<counter>`, only unique within one client), so a retry after the remote agent ran would run it twice.

## Decision
The client (`ahornblatt-a2a`) retries a call **only when the request most likely did not run on the server**:

| Case | Retried | Why |
|---|---|---|
| connection refused, DNS failure, connect timeout | yes | nothing was sent |
| TLS handshake refused | yes | nothing was sent |
| HTTP 502, 503, 504 | yes | a gateway or a pod that is not ready answered; the agent did no work (a gateway that gives up on a slow agent with 504 is the residual risk; the client's own read timeout is much longer than usual gateway timeouts) |
| HTTP 429 | yes | the request was refused |
| other 4xx, 500, JSON-RPC errors, task states | no | the agent answered; a 500 may come after work was done |
| read timeout, connection closed or reset after the request was sent, body cut after the headers | no | the agent may be working or have finished (this is the rollout case: "error decoding response body") |

The cut body cannot be made safe: without the task id (it is in the lost answer), `GetTask` cannot find the run, and the server does not deduplicate `messageId`. The error says so: "the agent closed the connection while answering (was it restarting?) - not retried because the call may already have run".

Bounds, one policy for `SendMessage` and `SendStreamingMessage` (the same code for the plain and the SPIFFE/mTLS client; a stream is retried only until its response started):
- At most 3 attempts (the first and two retries).
- Waits 0.5 s, then 1.5 s, each with +-20 % jitter.
- All waits of one call together at most 5 s. A `Retry-After` (seconds) of a 429 or 503 replaces the backoff; if it does not fit into the 5 s, the call ends at once with "not retried: waiting … would exceed the limit".
- After the third attempt the error names it: "…; gave up after 3 attempts".
- No configuration knob.
- Every retry is a line on stderr: `ahornblatt a2a: <url>: attempt 1/3 failed (<reason>); retrying in 0.5 s`.
- The wait is behind the trait `Pause` (`A2aClient::with_pause`), so tests do not sleep.
- Loading the agent card at `connect` is not retried.

## Server side (the cause of the rollout failures)
- Findings: the generated service (`ahornblatt_server::service::serve`) already shut down gracefully on SIGTERM/SIGINT for the HTTP, the A2A and the mTLS listener (`axum::serve(...).with_graceful_shutdown`; test `tests/spiffe_drain.rs` shows that a request in flight on the mTLS port still gets its answer). `ahornblatt spec serve` was the exception: it handled only Ctrl+C, no SIGTERM, and aborted the mTLS listener, which dropped its requests. It now uses the same `shutdown_signal` and waits for the mTLS listener.
- The race: the endpoint of a stopping pod leaves the Service at about the time SIGTERM arrives, so new connections still come for a moment and meet a closed listener. The usual `preStop` sleep does not work here (the image is distroless, no `sleep`), so after SIGTERM the service keeps accepting for `DRAIN_DELAY` = 5 s and only then starts the graceful shutdown (Ctrl+C does not wait; test `tests/drain_delay.rs`).
- The Deployment sets `terminationGracePeriodSeconds: 120` (default 30 s would cut runs that take minutes); the readiness probe on `/health` already existed (a new pod gets traffic only when ready). With one replica the strategy was `Recreate`, so a rollout had a gap without any pod; the client's retries cover only a short one (closed by the addendum below).

## Consequences
- A short unavailability of the called agent (a pod that is not ready, a gateway error) no longer fails a call; a longer one still does, after at most about 2 s of waiting plus the attempts.
- A call that was cut while the agent answered still fails (the model sees the clear message and can decide).

## Addendum 2026-11-24: no gap when an agent pod is replaced
Owner's request: A2A callers hit a terminating pod during a rollout. The drain delay and the grace period (above) only help when a second pod is serving meanwhile, so the strategy changes.

1. **Strategy.** The Deployment is `RollingUpdate` with `maxSurge: 1` and `maxUnavailable: 0`, also with one replica (`objects::strategy_of`): the new pod starts first, the old one keeps serving until the new one is Ready on `/health`, and is only then stopped (SIGTERM, 5 s drain delay, up to 120 s grace).
2. **With a data volume it stays `Recreate`.** `data_size` makes a PersistentVolumeClaim with access mode ReadWriteOnce. Two pods may mount it on one node, but on several nodes the new pod can hang in `ContainerCreating` (Multi-Attach error) while the old one waits for it, and the rollout never completes. A gap is the lesser evil, so `Recreate` is kept and the deploy says so: `recreate: the data volume is ReadWriteOnce, so the old pod stops before the new one starts (a short gap)` (`objects::strategy_note`; printed by `agent deploy` and in the studio's Deploy log). No opt-in field was added: whether the storage class could attach the volume twice is not known to `ahornblatt`, and a wrong guess hangs a rollout; a harness that must not have a gap does without `data_size`. Rejected: an opt-in `rollout: surge` field, to be revisited with a ReadWriteMany claim.
3. **The conversation file store (`conversations_dir`, `FileChatHistoryStore`) with two pods.** It writes a conversation as a whole file with a temporary file and a rename: no torn files, but no lock either, so two pods writing the same conversation at once would lose one update (last writer wins). Different conversations are safe. This does not arise with the strategy above: the store is only persistent on the data volume, which means `Recreate`; without a volume it is in the pod's `emptyDir` and every pod has its own (and loses it when replaced), as before.
4. **Readiness means: can serve A2A over mTLS too.** The SVID is fetched before anything is bound (`SpiffeInbound::start` in `service::main`). The generated service bound the HTTP listener first and the mTLS listener in the same `join!`, so `/health` could answer before the mTLS port was bound. With `AHORNBLATT_SPIFFE=1`, `/health` on the main port now answers 503 until `serve` has bound the mTLS listener (`ServiceRouters::mtls_up`); other routes are not gated. `ahornblatt spec serve` binds the mTLS listener before the HTTP one and needed no change. The probes stay on the HTTP port.
5. **The rollout wait** (`rollout::rolled_out`: `observedGeneration`, `updatedReplicas` and `readyReplicas` at least the wanted count, `replicas` equal to `updatedReplicas`) already needs the old pod gone, so it works unchanged with `RollingUpdate`; a test now plays the status transitions of a surge. The apply path fixes both directions of the switch (`rollingUpdate` parameters are removed before `Recreate`; `RollingUpdate` with parameters is applied over `Recreate`).
