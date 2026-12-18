# Chapter 17: Agent definitions

> Prerequisites: [chapter 4](04-flows.md) (flows) and [chapter 5](05-structured-data.md) (your own
> types). The complete field list is in the [spec reference](reference-spec.md#definition); this
> chapter shows how to use it. Decision record: [ADR-0143](../adr/0143-agent-definitions.md).

A `system_prompt` is one block of text. That is enough for a chat agent. An agent that works on its
own for a long time – changes code, upgrades a dependency, prepares a report – needs more:

- **Who it is and how it works**, the same in every run: the *agent definition*.
- **What it shall do now**: the *work order*, the input of one run.
- **What it may do**: model, tools, permissions and limits, the *execution configuration*.
- **How it ends**: a result whose structure and status the runtime checks.

ahornblatt keeps these four apart. The definition is the optional spec section `definition`; the
work order is the input of the spec; the execution configuration is what you already know. A spec
without `definition` behaves exactly as before.

## When to use `definition`

Use it when

- the agent works autonomously and you want to read, review and version *who it is* on its own;
- several runs with different work orders share one identity;
- the run must end with a typed result (`completed`, `blocked`, `budget_exceeded`) that a caller or
  another agent can act on instead of free text;
- a run must be able to stop and ask for a decision, and be continued.

Stay with `system_prompt` for chat and simple one-shot agents.

**The definition grants nothing.** `backstory`, `working_principles` and `autonomy` are instructions
to the model. They change no tool, permission or limit; whatever the agent may do is decided only
by the execution configuration. If a `git push` must be impossible, say so there (the `git` tool
group with its push policy or the egress policy), not in the definition.

## Writing a definition

The definition has a role, a goal and optional parts:

| Field | Write |
|---|---|
| `id`, `version` | A snake_case name and a version. Both show in every run (`agent_starting`) and in traces; change `version` when you change the text. |
| `role` | One sentence: who the agent is. |
| `goal` | What the agent is for, in general – not the task of one run. |
| `backstory` | The working context: where it works, what a reviewer expects. |
| `working_principles` | One rule per entry, e.g. "Read the code you change and its tests first." |
| `autonomy.independent_decisions` | What it may decide alone. |
| `autonomy.escalation_triggers` | When it must stop and report instead of going on. |
| `autonomy.escalation_report` | What the report contains. |
| `result` | The result contract, see below. |

Be concrete in the escalation triggers (the model needs a test it can apply: "a check still fails
after two attempts", not "if things are hard"). Keep principles short and checkable. Blank texts,
unknown fields and an unknown status are refused when the spec is validated, with a pointer such
as `/definition/goal`.

The agent's prompt is built from the framework rules and your limits, the definition, the task and a
running status of steps and tokens used. The definition and the task stay in the prompt after
history compression and after a resume. The [spec reference](reference-spec.md#definition)
describes the four sections.

### Entering it in ahornblatt studio

You do not have to write the JSON by hand. In **expert mode**, select the agent (the spec, not a
node) and open the group **Definition** in the inspector: *Add a definition* starts from the agent's
name as `id` and version `1.0.0`. The fields are `id`, `version`, `role`, `goal` and `backstory`
(the required ones carry a `*`), the working principles (one rule per line), the three autonomy
lists (one entry per line) and the result contract (a checkbox, the allowed statuses and the
required fields as checkboxes; `completed` is always allowed). Every field is one undo step, and
the validator's message for a field (for example `/definition/goal`: *must not be blank*) shows
under it. A spec that keeps its definition in `definition_file` shows the file name read only: edit
that file in the workspace (Explorer).

In **light mode**, the card of the selected agent has a **Definition** section: the role, the goal
and the rules in words, and *Edit* (or *Add a definition*) opens a form with the same content in
plain wording (*Who is the agent?*, *What is it for?*, *How it should work*, *It stops and asks a
person when*, ...; the name and the version are under *Name and version*). *Save* checks the
definition first: if something is wrong, nothing is written and the field is marked; otherwise it is
saved to the agent's file (not published; you publish as usual). You can also ask the assistant
(*make this agent a careful support assistant that hands over when it is unsure*): it reads the
definition with `get_definition` and changes it with `set_definition`, which asks first and shows the
change of the file.

#### Working it out by chatting

Instead of filling in the form you can talk it through: *help me work out the definition of this
agent*. The assistant loads a short guide (`get_definition` hands it out while the agent has no
definition, or on request), then asks about the topics in the form's own words, two or three
questions at a time: *Who is the agent?*, *What is it for?*, the background, *How it should work*,
what it *decides on its own*, *when it stops and asks a person*, what its *hand-over report
contains* and, only if you want a fixed-format report, the result contract. It derives the values
from your answers, keeps a running draft and refines it on request (*make it stricter*). When the
draft is complete it shows it in plain words and, once you agree, writes **all fields in one
`set_definition` call**, so you are asked to approve once, with the change of the file; a later
tweak is one more small call. Every write asks first, and nothing is published. The definition is
text for the model and gives the agent no extra rights; the assistant is told not to invent facts
about your systems and to ask instead of guessing. Whether a model really follows the guide is
shown by trying it; the studio's tests use a scripted model stand-in and prove only the plumbing
(guide delivered, one call with all fields validated and written, one approval, the form shows it).

### The file form: `definition_file`

Recommended: write the definition once as `<id>.agent.json` and reference it. The same file then
serves every spec that uses this identity.

```json
{ "spec_version": 1, "name": "developer", "definition_file": "developer.agent.json", "...": "..." }
```

The file holds the definition object without a wrapper. It is resolved before validation; an error
in it names the file and the pointer (`/definition_file: developer.agent.json:/goal: missing
required field`). A spec with both `definition` and `definition_file` is refused. Generated crates
and workers get the resolved definition, so nothing reads the file at run time.

Example: [developer.agent.json](examples/15-definition/developer.agent.json) with the spec
[developer.json](examples/15-definition/developer.json) and a work order,
[developer.input.json](examples/15-definition/developer.input.json). An inline definition is shown
in [upgrader.json](examples/15-definition/upgrader.json).

## The work order and `goal`

The input of the spec is the work order. Give it a named type ([chapter 5](05-structured-data.md)).
These fields are known to the runtime:

| Field | Type | Rendered as |
|---|---|---|
| `goal` | text | `Goal:`; also the first message of the run when the spec has a `strategy` |
| `inputs` | list of text | `Inputs:` |
| `acceptance_criteria` | list of text | `Acceptance criteria:`, numbered from 1 |
| `constraints` | list of text | `Constraints:` |
| `deliverable` | text | `Expected delivery:` |

Other fields appear as `<field>: <value>`. A text input is used as it is. If you declare
`acceptance_criteria`, it must be a list of text (validation checks this). The numbers matter: a
`completed` result must name the criteria it met by number.

## The result contract

With `definition.result` the run does not end with free text but with an `AgentResult`:

```json
"result": {
  "required_fields": ["status", "summary", "changes", "verification", "open_issues"],
  "allowed_statuses": ["completed", "blocked", "budget_exceeded"]
}
```

The runtime adds the type `AgentResult` and a node that asks the model for it before the run ends
(with a `strategy`; with your own `graph` you place the `report_result` node yourself, see the
[reference](reference-spec.md#definition)). The type has these fields: `status`, `summary`,
`changes`, `verification`, `verification_calls`, `criteria_met`, `open_issues`, `escalation` and,
written by the runtime only, `progress`. `required_fields` chooses which of them must be present.

The runtime then **checks** the answer:

- all required fields are present and `status` is one of `allowed_statuses`;
- with `completed`: `criteria_met` lists every acceptance criterion of the work order, and every ID
  in `verification_calls` is a tool call of this run that ended without error. The runtime keeps a
  ledger of the calls that really ran; a sentence like "tests passed" is no evidence;
- with `blocked`: `escalation` is not empty.

A failed check goes back to the model with the problems (up to two retries). If the result stays
invalid, the run ends with `agent_failed` and the list of problems – an invalid result is never
passed on as valid and never downgraded to `blocked`. Whether a criterion is *really* met remains
the model's judgement unless a cited check proves it.

### The statuses

| Status | Who sets it | Meaning |
|---|---|---|
| `completed` | the model | The work order is done; the evidence is checked as above. |
| `blocked` | the model | An escalation trigger applies or the task contradicts the definition. `escalation` says what blocks it and what the options are. |
| `budget_exceeded` | the runtime | A limit stopped the run. |

`allowed_statuses` must contain `completed`. You may leave out `budget_exceeded` (validation warns),
but the runtime still produces it.

## Stopped by a limit: `budget_exceeded`

When a run with a result contract reaches `max_steps` or the budget of tokens, cost or request
size, it does not end with a bare error. The runtime itself builds a result: `status:
"budget_exceeded"`, `summary: "Stopped by the runtime: <reason>"`, `progress` with what it counted
(successful tool calls, done and open todo items) and `open_issues` with the open todo items. No
model call is made, and nothing is claimed that the model did not record: `changes`,
`verification` and `criteria_met` stay empty. The run emits `result_checked` with `source:
"runtime"` and `agent_completed` with this result.

Example: [upgrader-budget.json](examples/15-definition/upgrader-budget.json) has `"max_steps": 1`.
With a model stand-in that only says "still working", a run ends with `budget_exceeded` (the test
`the_upgrader_budget_example_ends_with_a_runtime_built_budget_exceeded_result` in
`crates/apps/ahornblatt-host/tests/docs_examples.rs` does exactly that). The limit of tool calls
(`max_tool_calls`) is no stop: further calls get an answer text. Any other error stays an
`agent_failed`, as does a limit stop in a spec without `result`.

## Blocked: report, decide, continue

An agent that meets an escalation trigger ends with `status: "blocked"` and an `escalation` that
says what blocks it, with the options and a recommendation – the content you asked for in
`escalation_report`. This works everywhere a run can end: CLI, service, A2A and worker agents.

To go on, a person (or a calling agent) decides and the run **continues from its last checkpoint**.
The saved state holds the history with the definition and the task, the todo list, the tool ledger
and the tokens used; limits count on. The decision becomes the next user message, and the agent
works on in the same run. If it blocks again, you can decide again.

How to continue, depending on how the agent runs:

| Runs as | Continue with |
|---|---|
| `ahornblatt spec run` | `ahornblatt spec run <file> --continue <run-id> --decision "<text>"` with the same `--runs-dir`/`--runs-db` as the run, which needs `--run-id <run-id>` |
| Interpreter in your Rust program | `InterpretedAgent::continue_with(store, run_id, decision)` after a run started with `run_checkpointed` |
| Generated crate | `continue_provisioned(…)` ([chapter 11](11-code-generation.md)) |
| A2A server with checkpoints | a `SendMessage` with the `taskId` of the waiting task and the decision as text |

Only a run that really ended `blocked` can be continued. Without a checkpoint store, start a new run
whose work order contains the decision.

On the command line, a run needs `--run-id` to be continued. When such a run ends `blocked`,
`spec run` prints the result as usual and, on stderr, the run ID with the exact command:

```text
blocked: run up-1 waits for a decision. Continue it with:
  ahornblatt spec run upgrader.json --continue up-1 --decision "<decision>" --runs-dir runs
```

Without `--run-id` it says that the run was not checkpointed and cannot be continued. The continued
run prints its final result like any run and can block again. It fails with a clear message when
the run did not end `blocked`, when no checkpoint exists under the ID, when the spec has no
`definition.result`, or when its input is neither text nor a work order with a text field `goal`
(the decision replaces `goal`). Generated crates use `continue_provisioned` instead.

Example: [upgrader.json](examples/15-definition/upgrader.json) with
[upgrader.input.json](examples/15-definition/upgrader.input.json). The test
`the_upgrader_example_blocks_with_a_report_and_continues_with_a_decision` runs it against a model
stand-in: first `blocked` with an escalation, then `completed` after the decision "Use serde_json
1.0.200 only."

### A2A: `INPUT_REQUIRED`

An agent with a result contract served over A2A (`ahornblatt spec serve`) maps the result to the
task state:

| Result | Task state |
|---|---|
| `completed` | `TASK_STATE_COMPLETED` |
| `blocked` | `TASK_STATE_INPUT_REQUIRED` when the server keeps checkpoints (`--runs-dir <dir>` or `--runs-db <url>`), otherwise `TASK_STATE_COMPLETED` with the result |
| `budget_exceeded` | `TASK_STATE_FAILED` |

The `AgentResult` is the artifact (a data part) of the task in every case, so a failed task still
shows the progress. A `SendMessage` with the `taskId` of a waiting task continues it; a task that
does not wait answers `-32602`, an unknown one `-32001`.

## Tools that need an approval (`approval`)

A tool with side effects, such as `jira_create_issue`, can need a person's agreement before every call. List it in the spec:

```json
"approval": { "tools": ["jira_create_issue", "jira_transition_*"] }
```

An entry is a tool name (MCP and package tools included) or a pattern with `*` (`jira_*`, `*_delete_*`). A misspelled exact name is a validation error (`UnknownApprovalTool`), because a typo would leave the tool unguarded; with an MCP server with `"tools": "*"` the names are only known at run time and any exact name is accepted. The list also holds the tools that the special cases mark (`self_tools.confirm`, `run_command` in shell mode).

Who answers depends on how the agent runs:

| Run | What happens at a listed tool |
|---|---|
| `spec run` in a terminal, `spec serve --confirm-tools` over `/run/stream`, the studio | the approver asks, the run waits for the answer |
| a run with checkpoints and no approver (`spec run --run-id`, a service with `--runs-dir`/`--runs-db` over A2A) | the run **pauses** and waits in its checkpoint |
| a run without either (plain `/run`, MCP) | the call is rejected and the model is told why |

### Answering a paused run

A paused run ends with the error `approval pending: <tools>`; its checkpoint holds the pending calls (id, tool, arguments) and the model is not asked again until someone decides.

On the command line, `spec run --run-id r1` prints the calls, the run id and the command that continues it:

```
ahornblatt spec run agent.json --continue-approval r1 --approve
ahornblatt spec run agent.json --continue-approval r1 --reject --reason "not today"
```

`--call-id <id>` decides one call; without it the decision covers all pending calls. A rejection reaches the model as the tool result `tool '<name>' was rejected: <reason>`.

Over A2A (a service started with `--runs-dir`/`--runs-db`, or a generated service with `AHORNBLATT_RUNS_DIR`) the task goes to `TASK_STATE_INPUT_REQUIRED`. Its status message holds a text and a data part:

```json
{ "data": { "approval": { "pending": [ { "id": "call-1", "tool": "jira_create_issue", "args": { "summary": "…" } } ] } } }
```

A message with the `taskId` and a data part continues the task:

```json
{ "data": { "approval": { "approved": true, "reason": "ok", "call_id": "call-1" } } }
```

`reason` and `call_id` are optional. A text answer does not decide an approval (the task keeps waiting; error -32602), and a data part does not continue a `blocked` task. The wait has no expiry and survives a restart of the service; after a restart a service without per-user tokens still finds the task in the checkpoint store (the owner of a task is not stored, so a per-user service does not). The events `tool_approval_pending` and `tool_approval_decided` report both steps.

**In ahornblatt studio** the *Test call* box (chapter 16) decides these approvals with buttons for an agent deployed from the studio: *Approve* and *Reject* with an optional reason, for every pending call. `studio deploy` and `ahornblatt-k8-ops agent deploy` give an agent with `approval.tools` the checkpoint directory `/data/runs` in its data volume (`--runs-dir` with `--spec`, `AHORNBLATT_RUNS_DIR` in a generated image); without `data_size` that volume is an `emptyDir` and a pod restart loses paused runs. Run such an agent with one replica.

## Seeing it in operation

`agent_starting` carries `definition { id, version, sha256 }`; the hash covers the whole section,
so a changed definition under the same `version` is visible. The event `result_checked { status,
source, problems }` comes before `agent_completed`. With OpenTelemetry the agent span has
`ahornblatt.definition.id`, `.version`, `.sha256` and `ahornblatt.result.status`
([chapter 9](09-operations.md)).

## Pitfalls

- Putting permissions into the definition: it grants nothing. Restrict in the execution
  configuration.
- A goal that is a task: `definition.goal` is the lasting purpose; the task of one run belongs in
  the work order.
- Acceptance criteria that cannot be decided ("good quality"): the model can only meet what it can
  check. Name a check ("`cargo test -p x` passes").
- An escalation trigger the agent cannot recognise: the agent will not report `blocked`, it will
  guess.
- Hand-written `graph` without a `report_result` node: the result contract is then not checked.

Next: the [spec reference](reference-spec.md#definition) lists every field, and the
[developer guide](../developer-guide/01-architecture.md) describes the internals.
