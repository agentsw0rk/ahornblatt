# ahornblatt

ahornblatt runs agents described by a spec – interpreted at run time or generated as Rust code – with
tools, knowledge, memory and sub-agents.

## Agent specs

**Agent tree**:
A spec file together with the specs of its sub-agents, recursively; a sub-agent reached over A2A is
a leaf.
_Avoid_: spec hierarchy, agent graph (the graph is inside one spec)

**Prepared agent tree**:
An agent tree whose sources are loaded and resolved – code files read, skills localised, tool
packages resolved against the lockfile – ready for provisioning.
_Avoid_: resolved spec, loaded bundle

## Running an agent

**Agent run**:
One run of an agent from its input to its result, opened by a start event and closed by a completed
or failed event; automatic memory and knowledge belong to it.
_Avoid_: execution, invocation, session

**Provisioning**:
Turning a loaded, resolved spec plus its environment into everything an agent needs to run: model
access, decider, tools from outside the graph and memory.
_Avoid_: setup, wiring, bootstrapping

**Provisioned agent**:
The result of provisioning one agent, built once per loaded agent and shared by all its runs.
_Avoid_: agent bundle, runtime kit

**Provisioned run**:
The view of a provisioned agent for one run and one user: the user's own tools and memory facts.
_Avoid_: session, user context

**Trial**:
One try of an agent from the studio: an input, a place and optionally the signed-in person; it yields the agent's events and one result (answer or error with code, missing variable, cost, duration, request id). A trial in the studio is an agent run; a trial in the cluster calls the deployed agent (ADR-0146).
_Avoid_: test run, test call (for the concept; they remain the names of the tool and the route)

**Place**:
Where a trial runs: in the studio, or deployed in the cluster.
_Avoid_: target, mode

**Assistant agent**:
The studio's assistant as an ahornblatt agent of its own, deployed from the assistant workspace; the
studio speaks to it over A2A and it calls the studio's tools over MCP; stateless between turns (ADR-0147).
_Avoid_: built-in assistant (the in-process assistant it replaced; removed in stage 3)

**Assistant workspace**:
The workspace `ahornblatt-assistant` with the assistant agent's spec and harness; created by the
studio from its template on first start, then the owner's (ADR-0147).
_Avoid_: assistant template (that is what the studio ships)

## Tools

**Tool namespace**:
The set of all tool names an agent offers, whatever their origin – own tools, MCP, knowledge,
memory, built-in groups, skills, sub-agents, packages, code pieces; every name occurs once.
_Avoid_: tool registry (that is the runtime collection), tool list

**Built-in tool group**:
A family of tools that ship with ahornblatt and are switched on together in `builtin_tools`, such as
the file tools, the key-value store or the git tools.
_Avoid_: builtin module, tool pack (a tool package is something else)

