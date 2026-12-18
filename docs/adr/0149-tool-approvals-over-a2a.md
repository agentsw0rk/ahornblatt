# ADR-0149: Per-tool approvals for served agents – `approval.tools` in the spec, a run that waits in its checkpoint, `INPUT_REQUIRED` over A2A

- **Status:** Accepted (owner, 2026-12-13: channel A2A `INPUT_REQUIRED`, marking by a list in the spec)
- **Date:** 2026-12-13
- **Related:** ADR-0061 (approval of tool calls, SSE), ADR-0077 (checkpointed runs), ADR-0093 (generated service), ADR-0119 (generated code parity), ADR-0127 (MCP tool names), ADR-0143 stage 5 (`blocked`, `continue_with`, A2A mapping), ADR-0147 Q33 (F09.24).

## Context
A served agent with write tools (for example a Jira agent with `jira_create_issue`) needs a person to agree before such a tool runs. Today:
- `spec serve --confirm-tools` offers approvals only over `/run/stream` with an open SSE connection (ADR-0061); A2A, `/run` and MCP reject approval-requiring tools.
- Which tools need approval is decided outside the spec (CLI flag) or by two special cases (`self_tools.confirm`, shell mode `approve_each_call`, `AgentSpec::approval_tools`).
- A run that ends `blocked` can wait in its checkpoint and continue with a decision (ADR-0143 stage 5), but only for the model's own escalation.

## Decision (owner decisions 2026-12-13, D1 and D2)

### D1 – Channel: a run that waits in its checkpoint, A2A `INPUT_REQUIRED`
A run that reaches a tool needing approval, with no interactive approver, **stops and waits in its checkpoint** (state `approval_pending`). Over A2A the task is `TASK_STATE_INPUT_REQUIRED`; a message with the `taskId` and a data part with the decision continues it. No SSE, no open connection, and the state is in the checkpoint store (`--runs-dir`/`--runs-db`), so it survives a restart. The SSE approvals of `spec serve --confirm-tools` stay as they are.

### D2 – Marking: the spec section `approval`
```json
"approval": { "tools": ["jira_create_issue", "jira_transition_*", "run_command"] }
```
- `tools` is a list of tool names, MCP tools and tools of packages included. An entry with `*` is a **pattern**: `*` matches any run of characters (also none) and nothing else is special, so `jira_*` and `*_delete_*` work; `*` alone is every tool.
- There is no `mcp:<server>/*` form in stage 1: MCP tools carry their own names at run time (not the server name), and the tools of a `"*"` server are only known when the run lists them (ADR-0147 Q27). Use a common prefix as a pattern, or list the names. A server form can follow when the gate knows which server a tool belongs to.
- One list: `AgentSpec::approval_tools()` returns the list of the section **plus** the special cases (`self_tools.tool` with `confirm`, `run_command` in shell mode with `approve_each_call`), without duplicates. The interpreter, the generated code, `spec serve --confirm-tools` and the studio all read it.
- Visible in the spec; there is no per-tool flag in the catalogs.

### D3 – Validation
- The entries must be non-empty text. A pattern is always valid.
- An **exact** name that no tool of the spec has is an **error** at `/approval/tools/<index>` (`UnknownApprovalTool`): a typo would leave a write tool ungated, so the check fails closed. The names of the tool namespace count (own tools, named MCP tools, resource tools, built-in tools, skill tools, `agent_tools`, package tools whose names are known, `self_tools.tool`).
- Names that cannot be known before the run do not make an error: a spec with an MCP server with `"*"` (or without `tools`), or a tool package whose tool names are not listed, accepts any exact name.

### D4 – What pauses a run, what does not
- The pause applies to a run with **checkpoints and no approver**. A run with an approver (the console of `spec run`, `/run/stream` of `spec serve --confirm-tools`, the studio) asks it, as before (ADR-0061). A run with neither (plain `/run`, MCP, sub-agent runs, a plain A2A service without a checkpoint store) **rejects** the tool as before and tells the model why. This supersedes the sentence of the ADR-0077 addendum that checkpointed runs reject the listed tools without an approver.
- A service offers the pause when it has a checkpoint store: `spec serve --runs-dir`/`--runs-db` (ADR-0143 stage 5) and, for generated services, the same through environment variables (D9).

### D5 – What the checkpoint holds
The nodes `execute_tool`, `execute_multiple_tools` and the sequential variant check the calls **before running any of them**. If a listed call has no decision, the node
1. stores the pending calls (`id`, `tool`, `args`) under the agent storage key `ahornblatt.approval.pending`, together with the decisions already given under `ahornblatt.approval.decisions`,
2. saves that context under the checkpoint taken before the node (progress save, ADR-0052),
3. emits the event `tool_approval_pending { calls }` and ends the run with the error `approval pending`; the lifecycle reports `agent_failed` as for any ended run (the event before it tells why).

The checkpoint before the node holds the node's input and the history including the model's answer with the tool calls, so a resume starts at the same node. Nothing of the batch ran, so nothing runs twice.

### D6 – The decision
A decision is `{ "approved": true|false, "reason"?: text, "call_id"?: text }`:
- `call_id` names a pending call; without it the decision applies to **all** calls pending at that moment (one call is the usual case).
- A decision for a call that is not pending is refused.
- **No edited arguments in stage 1**: approve or reject what the model asked for.
- The decisions are written into the storage of the checkpoint (`ahornblatt.approval.decisions`, `{ call_id: { approved, reason } }`) and the run resumes at the node (`resume`, ADR-0034). The node finds a decision for each listed call and runs the batch: an approved call runs, a rejected call becomes the tool result `tool '<name>' was rejected: <reason>` (like the rejections of ADR-0061), so the model sees it and continues.
- If calls remain without a decision, the run pauses again at once (still nothing ran); decisions already given are kept.
- A call id is unique per model answer, so decisions never apply to a later call.

### D7 – Parallel tool calls
All calls of one model answer are judged together (D5). One pause lists every listed call of the batch; unlisted calls of the batch wait with them and run after the decisions. Sequential and concurrent batches behave the same.

### D8 – Interplay with `blocked`, `budget_exceeded`, limits
- `blocked` is the model's own escalation (a result with status `blocked`, continued with a decision text, `--continue`); `approval_pending` is the runtime's pause on a tool call (an error, continued with an approval decision). A run waits for one at a time; a task in `INPUT_REQUIRED` is continued with a text for `blocked` and with a data part decision for an approval; the wrong kind is refused with a message that says which is expected.
- The pause costs no budget: usage, cost and tool calls are in the checkpoint and count on after the continuation. A runtime stop (`budget_exceeded`) after the continuation is as for any run. The tool call limit is checked when the call runs, not when it is approved.
- Time spent waiting is not counted by the budget; there is **no expiry** in stage 1: the run waits in the store until it is decided (retention of checkpoint stores is the operator's job). An `approval.expires` setting is an open point.

### D9 – A2A and the generated service
- A2A: `SendMessage` of a task that paused returns a task with `status.state = TASK_STATE_INPUT_REQUIRED` and `status.message.parts` = a text part that names the tool and a data part `{ "approval": { "pending": [ { "id", "tool", "args" } ] } }`. A message with the `taskId` and a data part `{ "approval": { "approved": …, "reason"?, "call_id"? } }` continues it; the answer is the task again, in whatever state the continued run ends (completed, `INPUT_REQUIRED` for the next pause or a `blocked` result, failed).
- Who may decide: the owner of the task – the same user as the run, as ADR-0061 (a foreign task is "not found"). A second decision for a task that no longer waits is refused.
- After a restart the task registry of A2A (in memory, as for `blocked`) is empty: a message with the `taskId` finds the pending run in the checkpoint store and continues it for an **ownerless** service (shared token or none). For a per-user service the owner is not in the checkpoint yet, so the task stays undecidable after a restart (open point: persist the owner).
- Generated services (ADR-0093) take part with the same code: `RunHandles` pause the same way (`RunHandles::context` gets the patterns), and `RunOptions` carry decisions; the service gets a checkpoint store by `AHORNBLATT_RUNS_DIR` like `spec serve --runs-dir`.

### D10 – Events
Two events, in the interpreter and in generated code alike: `tool_approval_pending { calls }` when a run pauses, and `tool_approval_decided { id, tool, approved, reason? }` for every decision applied after the continuation.

### D11 – Stage 1 and later
Stage 1: this ADR, the spec section and validation, the runtime pause in the interpreter and generated code (equivalence case), A2A, the CLI (`spec run --run-id` pauses without a console approver; `--continue-approval`), the docs. Left for later: buttons for approvals in the studio chat and runs UI (the studio's own approvals, ADR-0147 Q31/Q33, stay as they are), edited arguments, an expiry, persisting the owner, the `mcp:<server>/*` form, approvals in MCP calls.

## Consequences
- A spec states in one place which tools need a person; the same list works for the CLI console, SSE approvals and A2A.
- A served agent with a runs store can be used by clients that cannot hold an SSE connection.
- Without a runs store nothing changes: listed tools are rejected as before.
- A paused run ends its process run; the continuation is a second run on the same checkpoint (two `agent_starting` events for one task).
- Checkpoint stores hold paused runs until decided; they grow if nobody decides.

## Addendum 2026-12-14 – stage 2: approvals in the studio's test call (owner decision: the A2A route, a durable pause)
The studio's test call used `/run/stream`, which always has an SSE approver (D4): it never pauses, so it could only offer the 5-minute SSE approvals. Stage 2 makes the test call of an agent with `approval.tools` speak A2A to the pod, so the pause is the durable one of D1. Steps:
1. **Deploy gives the pod a checkpoint store** (this step). `studio deploy` and `ahornblatt-k8-ops agent deploy` set `--runs-dir /data/runs` (tree) or `AHORNBLATT_RUNS_DIR=/data/runs` (image) when the spec's `AgentSpec::approval_tools()` is not empty; agents without it are rendered byte for byte as before. The directory lies in the existing data volume: the claim of `data_size` when the harness has one (paused runs survive a pod restart), else the `emptyDir` (**a pod restart loses paused runs**; a PVC was not made the default because it needs a storage class and turns the rollout into `Recreate`, ADR-0133 addendum). No new cluster right is needed: the claim and the Deployment are objects the deploy already writes. One replica only (a paused task lives in one pod).
2. **The test call speaks A2A for such an agent** (`trial/a2a.rs`, `trial/cluster.rs`, `test_call.rs`). When the spec of the harness (the workspace's file) lists `approval.tools`, the call is `SendStreamingMessage` on `/a2a` over the same port-forward with the same server-token header, and the task's states become the events of the call: `task {id, state}`, `text`, `output` (completed; a `blocked` result is shown as the answer), `error` (failed), and `approval_pending {task_id, text, pending: [{id, tool, args}]}` at `INPUT_REQUIRED` with the data part of D9, after which the stream ends. Agents without `approval.tools` keep `/run/stream` and its events. The route `POST …/harnesses/{path}/test-call/{task}/approval` `{approved, reason?, call_id?}` sends the decision (a message with `taskId` and the data part of D6) and relays the continued run, which may finish, fail or pause again. The studio keeps the tasks of its test calls in memory (the last 200, per workspace, harness and task id): a decision is only taken for a task it started itself and that waits (`unknown_task` 404 otherwise, `not_waiting` 409 for a second decision; a decision whose send is refused leaves the task waiting); the reason is capped at 2000 characters and shown as text. The assistant's tool `test_deployed` reads the call to its result, so a pause is its error `approval_pending` ("decide it in the test call box").
   - **Owner (D9).** A2A has no `user_id`: the run of the server token is ownerless and the signed-in person's token makes her the owner. So the test call of such an agent refuses a typed `user` (`user_with_approvals`, 400); "run as the signed-in person" works, and the decision is sent with the same person. After a studio restart the studio forgets the tasks (a decision is `unknown_task`); the pod still holds the paused run (ownerless services continue it from the checkpoint by an A2A client; persisting the owner stays open).
   - **Not shown:** the agent's events (`agent_starting`, tool calls) are not on the A2A stream, only text, states and the pause.
   - **What stays open:** persisting the task owner (a per-user service cannot continue after a restart), an expiry, edited arguments, the `mcp:<server>/*` form, and a pod-side way to list pending tasks so that a restarted studio or another browser can decide them.
3. **The buttons** (`studio/web` `TestCallBox`, `lib/test-call.ts`, `store/testCallStore.ts`): one component serves the expert Access section and Test call tab and the light agent card. `approval_pending` becomes a card with each call's tool and arguments (pretty JSON, rendered as text), a reason field (2000 characters) and Approve / Reject; the decision goes to the route of step 2 and its events continue the same view (the earlier text stays, a second pause shows a new card); a decision that could not be sent keeps the buttons, a task the studio does not know drops them. **Not proven:** nothing was run against a real cluster, pod or model; the start smoke test and the light e2e cannot drive a test call (it needs a cluster and a deployed agent), so the card is covered by component and store tests and the studio route by `tests/test_call.rs` with a scripted A2A pod.

Stage 2 is done; what remains of D11 for later: persisting the task owner, an expiry, edited arguments, the `mcp:<server>/*` form, approvals in MCP calls, a pod-side list of pending tasks (so another browser or a restarted studio can decide), and a check that a replica count above one cannot be used with `approval.tools` (a paused task lives in one pod).

Review notes on stage 2 (2026-12-15), open points:
- **Who may decide.** Any studio user with access to the workspace can decide a waiting task of a test call, not only the person who started it. The task book keeps no starter; recording and checking it is open.
- **Spec drift.** Whether a test call uses A2A is read from the spec in the workspace, not from the deployed pod. If the file changed since the deploy, the call can choose the wrong channel (a pod without `approval.tools` never pauses; the reverse needs the pod's checkpoint store). Reading the gating from the running pod is open.
- A finished task whose continuation emits no `task` event stays in the book until the 200-task bound drops it.
