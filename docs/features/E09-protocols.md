# E09 – Protocols: MCP, A2A, ACP


## Model Context Protocol (MCP)

| ID | Feature | Rust approach | Prio |
|----|---------|-------------|------|
| F09.1 | MCP client: register the tools of an MCP server as ahornblatt tools | Official Rust SDK `rmcp`; adapter MCP tool → `DynTool` | M2 |
| F09.2 | Transports stdio (start process) & SSE/Streamable HTTP | `rmcp` transports | M2 |
| F09.3 | MCP metadata (server info, attributes for OTel) | Struct + OTel attributes | M2 |
| F09.4 | MCP server: offer own tools as an MCP server | `rmcp` server with `ToolRegistry` bridge | M3 |

## Agent2Agent (A2A)

| ID | Feature | Rust approach | Prio |
|----|---------|-------------|------|
| F09.5 | A2A data model (AgentCard, Task, Message, Parts, Artifacts, Status) | serde structs following the A2A spec | M3 |
| F09.6 | JSON-RPC transport (HTTP, SSE streaming) | Server: axum; client: reqwest + `eventsource-stream` | M3 |
| F09.7 | A2A server (task store, push notifications, agent executor) | `trait AgentExecutor`, `TaskStore` (in-memory) | M3 |
| F09.8 | A2A client | `A2aClient` | M3 |
| F09.9 | Agent integration: agent as A2A server / A2A nodes in the graph | Feature + nodes | M3 |
| F09.10 | Conformance tests (TCK) | Run the TCK against our server | M3 |

## Agent Client Protocol (ACP)

| ID | Feature | Rust approach | Prio |
|----|---------|-------------|------|
| F09.11 | ACP-compatible agent (communication with editors/clients over stdio JSON-RPC) | Crate `agent-client-protocol` (Rust reference implementation by Zed) + message converter | M3 |

## Worker agents (ADR-0142)

| ID | Feature | Rust approach | Prio |
|----|---------|-------------|------|
| F09.12 | Worker envelope and admission check: a task spec may only narrow the envelope; guard test that every spec field has a rule | `WorkerEnvelope` in `ahornblatt-spec-model`, pure `admit()` in `ahornblatt-spec` (stage 1) | done |
| F09.13 | `ahornblatt worker serve`: spec per task from an A2A data part or `/run`, fresh session and temp directory per task, limits, concurrency, queue, audit line | Host loads a tree from memory; routes in `ahornblatt-server` (stage 2) | done (ADR-0142 stage 2) |
| F09.14 | Harness mode `worker` with deployment: replicas, egress from the envelope, shared worker pool (envelope named per task), optional sandbox class (`runtimeClassName`) | Harness parse in `ahornblatt-spec-model`, render in `ahornblatt-agent-deploy`, `agent deploy --harness` and `harness validate` (stage 3) | done (ADR-0142 stage 3) |
| F09.15 | Per-task signed tool packages from allowed git catalogs: signed tag, module digest from the tag annotation, per-pod cache keyed by commit | Package resolver and cache in the worker; release tool for package repositories (stage 4) | done |
| F09.16 | Callers: A2A edge with `worker_spec`, checked against the target envelope at validate/generate time | `AgentToolSpec` `worker_spec`/`envelope`, `ahornblatt-spec` validation and admit rows, `ahornblatt-agent-tree` read and envelope check, `ahornblatt-a2a` `worker_tool`, loader, `spec validate`, `harness generate` – [ADR-0142](../adr/0142-worker-agents.md) stage 5 | done |
| F09.17 | Studio: agent type *Worker*, envelope inspector, test task with violations at their pointers | Studio backend (`worker_api`, deploy, test call) and frontend (*Worker* in + Agent, envelope panel); worker edges (reference role `worker_spec`, worker node, used-by report) done 2026-12-16, trusted keys copied into `allowed_signers` by the studio deploy and the workspace tool policy carried into the pod (2026-12-16), tool policy see the ADR-0142 addendum "worker gaps" | done |
| F09.18 | Later: durable tasks and asynchronous `GetTask` across replicas, KEDA, Job per task, `run_on_worker`, signed specs | (stage 7) | later |
| F09.19 | **Run context on tool calls**: run id, W3C `traceparent`, and for a run started over A2A its `contextId`, `taskId` and message metadata, sent in `params._meta` of every MCP `tools/call` (keys under `ahornblatt.io/`) | run-scoped context like `with_delegation`, MCP client, A2A server – [ADR-0147](../adr/0147-the-studio-assistant-as-an-agent.md) Q24 – done (ahornblatt-tools `run_context`, ahornblatt-mcp, ahornblatt-server `a2a.rs`) | M3 |
| F09.20 | **Timeout per remote resource**: `timeout` on MCP server and A2A agent entries of a spec (slow tools, a person's approval); a stopped run ends its waiting calls | spec field, MCP and A2A clients – [ADR-0147](../adr/0147-the-studio-assistant-as-an-agent.md) Q24 – done (ahornblatt-spec-model `timeout`/`parse_timeout`, ahornblatt-spec validation, ahornblatt-host, ahornblatt-mcp `spawn_with_read_timeout`) | M3 |
| F09.21 | **Model per message**: `model.allowed` (list of `provider/id`) lets a caller pick the model of a run with the message metadata `ahornblatt.io/model`; outside the list the run is refused with the allowed models named | spec field and validation, interpreter run – [ADR-0147](../adr/0147-the-studio-assistant-as-an-agent.md) Q26 – done (ahornblatt-spec-model `ModelSpec.allowed`, ahornblatt-spec `check_allowed_models`, ahornblatt-interpreter `chosen_model`) | M3 |
| F09.22 | **Fresh tool list**: an MCP server entry with `"tools": "*"` (or without `tools`) offers all tools of the server, listed again for every run of a served agent | spec field (`McpServerSpec::all_tools`), host provisioning (`ProvisionedRun::mcp_tools`), server run tools – [ADR-0147](../adr/0147-the-studio-assistant-as-an-agent.md) Q27 – done | M3 |
| F09.23 | **Address from a variable**: `${VAR}` in the `url` of an MCP server or A2A agent, resolved from the environment when the agent starts; counted as a variable of the spec and as an address only the variable knows in the egress derivation | host `mcp::connect` and loader, `external_variables`, `ahornblatt-egress` – [ADR-0147](../adr/0147-the-studio-assistant-as-an-agent.md) Q28 – done | M3 |
| F09.24 | **Approvals over A2A for any served agent**: a tool of the spec that needs an approval answers `TASK_STATE_INPUT_REQUIRED` and a decision in a data part continues the task | A2A server (`ahornblatt-server` `a2a.rs`) – [ADR-0149](../adr/0149-tool-approvals-over-a2a.md), [ADR-0147](../adr/0147-the-studio-assistant-as-an-agent.md) Q33 – available (stage 1: `approval.tools`, pause in checkpoint, data-part decision; the studio's test call buttons are F14.76; persisted task owners are later) | later |
