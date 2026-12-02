# ADR-0134: Improving a harness from its own runs (recursive harness improvement)

- **Status:** Proposed (User, 2026-11-24: "ja entwirf die ADR" - after reading about self-improving agent harnesses)
- **Date:** 2026-11-24

## Context
An agent's behaviour depends less on the model than on what surrounds it: in ahornblatt that is the **spec** (system prompt, flow graph, `agent_tools` and sub-agents, built-in tools, approvals, types, memory) and, for a deployed agent, its **harness file** (ADR-0128). Today a person improves a spec by hand or with the studio assistant (ADR-0132): run it, look at the events, change a prompt or a node, run again.

Recent work on self-improving harnesses automates this loop with a fixed model: record a baseline run, let an editor propose changes from the trace, verify each candidate on the same tasks against the baseline, merge the changes that proved themselves, and keep the lessons ("experience") for the next round. Model weights never change; what improves is the environment.

ahornblatt already has most parts:
- a declarative, validated spec that a program can change precisely (JSON pointers, the assistant's in-process MCP tools with diffs and approvals, ADR-0132);
- a full event stream of every run (agent, nodes, model calls with usage, tool calls; `--events`, ADR-0084) and OpenTelemetry traces (ADR-0123);
- the type check and validation (ADR-0101, ADR-0128 H13), git history of the project repository (ADR-0130) and the studio's run history.

What is missing: **tasks with expectations** (ahornblatt has no test cases for a spec), a **runner** that executes them and keeps the traces, the **improvement loop**, and a place for **experience**.

## Decision (proposed)
Three stages; each stage is useful on its own.

### Stage 1 - test cases and a test run per spec
- A spec gets test cases in a sibling file `<spec>.cases.json` (next to `agent.json`: `agent.cases.json`), versioned with the spec:
  ```json
  { "cases": [
      { "id": "short-sentence", "input": "Review: 'Wolves live in packs.'",
        "expect": { "contains": ["Approved"], "max_tool_calls": 3 } },
      { "id": "code-review", "input": "Review this function: ...",
        "judge": "The answer names the missing null check and suggests a fix." } ] }
  ```
  `expect` holds deterministic checks (typed output equals / matches a JSON schema, text contains / matches, tool called or not called, at most n tool calls or tokens, no error); `judge` is a criterion in words that a judge model scores 0-1 with a short reason (the judge model is configured, not the agent's own by default).
- `ahornblatt spec test <spec> [--case id] [--repeat n]` runs every case like `spec run` (local runs, ADR-0128 H13 local resolution), stores each run's events and the verdicts under `.ahornblatt/test-runs/<spec>/<timestamp>/` and prints a table; exit code 1 when a case fails. The studio gets a Tests tab with the cases, a run button and the result per case with its event stream.
- Side effects: test runs use the spec's tools as they are; tools marked as having side effects (approvals, ADR-0061) are refused in test runs unless the case allows them; a case can replace a tool by a fixed answer (`"mocks": {"tool": "answer"}`).

### Stage 2 - `improve`: candidates, verification, one diff
- `ahornblatt spec improve <spec> [--candidates k] [--budget …]` and an *Improve* action in the studio:
  1. **Baseline:** run the cases (stage 1), or reuse the latest test run of this spec version.
  2. **Proposals:** an editor agent (a built-in ahornblatt spec, like the assistant, with the spec-editing MCP tools but no other tools) reads the failing and weak cases with their event streams and proposes up to k candidates: general ones (tool errors, context, prompt structure) and one specific to the failures. Each candidate is a set of JSON-pointer edits with a one-line rationale.
  3. **Verification:** each candidate runs the same cases. It is compared with the baseline per case: fixed, still failing, newly failing, cost (tokens, tool calls, time). A candidate that breaks a passing case is dropped.
  4. **Synthesis:** the edits of the surviving candidates are merged (conflicting edits: the better candidate wins) and the merged spec is verified once more.
  5. **Result:** a report and ONE diff of the spec - applied only after the owner approves it (studio approval card as in ADR-0132; CLI writes `<spec>.improved.json` and the report, never overwrites the spec).
- Budgets are mandatory: maximum runs, tokens and wall time per improve call; defaults small (k = 2, cases x (k + 2) runs). The report states what was spent.
- The editor may change only the spec (and its cases file only when asked); it never builds, deploys or pushes. Nothing is applied automatically.

### Stage 3 - experience
- After each improve call a reflector (part of the editor spec) writes reusable lessons to `.ahornblatt/experience.md` in the workspace (per workspace, readable and editable by the owner): which kind of change helped for which kind of failure, which did not. The next improve call gives the editor this file. Old or contradicting lessons are merged by the reflector; the file has a size limit.
- Experience is knowledge for the editor, never applied as an edit by itself.

## Consequences
- Improvements become measurable and reproducible: every accepted change has evidence (baseline and candidate runs) in the test-run folder and in git.
- Cost grows with cases x candidates; budgets and small defaults keep it visible. Local models (Ollama) work but are slow; a stronger model for the editor and the judge is advisable.
- Without good cases the loop optimises the wrong thing; the cases are the owner's responsibility. A judge model's score is a signal, not proof.
- Test runs with real tools can have effects; the refusal of side-effect tools and mocks limit that.
- New public surface: the cases file format, `spec test`, `spec improve`, the studio Tests tab and Improve action; documented in the user guide and the spec reference.

## Open decisions (owner)
1. **Where cases live:** sibling file `<spec>.cases.json` (proposed) or a `tests` section inside the spec?
2. **Judge and editor model:** a fixed default model in `ahornblatt.toml` (`[improve] editor_model`, `judge_model`), the studio assistant's model, or the spec's own model?
3. **Default budget:** k = 2 candidates and at most ~30 runs per improve call - or smaller/larger?
4. **Side-effect tools in test runs:** refuse unless the case allows them (proposed), or always mock?
5. **CLI and studio from the start**, or studio first (CLI later)?
6. **Experience scope:** per workspace (proposed) or per spec?
7. **Order:** stage 1 alone first (useful on its own as regression tests), then decide on stages 2 and 3?
