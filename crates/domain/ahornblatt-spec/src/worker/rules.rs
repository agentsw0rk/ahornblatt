//! The rule table of the admission check (ADR-0142): one row per property of the `AgentSpec`
//! schema, named `<Type>.<property>` after its schema definition. A property without a row is
//! refused at run time and fails the guard test.

/// A switch of the envelope that lifts a refusal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Flag {
    /// `allow.code`.
    Code,
    /// `allow.self_tools`.
    SelfTools,
}

/// What the admission check does with a property.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Class {
    /// Allowed as it is (its content is checked by other rows or by the normal validation).
    Allow,
    /// Part of a section that is judged as a whole by its parent's row; no rule of its own.
    Covered,
    /// Refused whenever it is set; the text says what to change.
    Refuse(&'static str),
    /// Refused unless the envelope allows the feature.
    Unless(Flag, &'static str),
    /// Allowed, but a typed rule in `admit.rs` checks the content (models, hosts, packages, …);
    /// the table names it so a reader finds it.
    Checked(&'static str),
    /// Allowed; the value is clamped to the envelope's ceiling.
    Clamp,
}

use Class::{Allow, Checked, Clamp, Covered, Refuse, Unless};

/// The table. Keep it sorted by type; the guard test (`guard.rs`) lists what is missing.
pub(crate) const RULES: &[(&str, Class)] = &[
    // The spec itself.
    ("AgentSpec.spec_version", Allow),
    ("AgentSpec.name", Allow),
    (
        "AgentSpec.model",
        Checked("models: provider:id against the envelope's patterns"),
    ),
    ("AgentSpec.system_prompt", Allow),
    ("AgentSpec.definition", Allow),
    ("AgentSpec.types", Allow),
    ("AgentSpec.input", Allow),
    ("AgentSpec.output", Allow),
    (
        "AgentSpec.tools",
        Unless(
            Flag::Code,
            "inline tool code is not allowed at this worker (allow.code); use a tool package of the envelope or a catalog instead",
        ),
    ),
    (
        "AgentSpec.tool_packages",
        Checked("equal to an envelope entry, or a tagged catalog reference inside the allow-list"),
    ),
    (
        "AgentSpec.skills",
        Checked("git sources of catalog repositories with a tag; directories refused"),
    ),
    (
        "AgentSpec.mcp_servers",
        Checked("https hosts inside network.allowed_hosts; stdio only with allow.mcp_stdio"),
    ),
    (
        "AgentSpec.agent_tools",
        Checked("url equal to an envelope target; local specs refused"),
    ),
    (
        "AgentSpec.builtin_tools",
        Checked("groups inside the envelope's builtin_tools"),
    ),
    (
        "AgentSpec.knowledge",
        Refuse("`knowledge` indexes documents per task and is not allowed at a worker; remove it"),
    ),
    (
        "AgentSpec.long_term_memory",
        Refuse("a worker keeps nothing between tasks (ADR-0142 D7); remove `long_term_memory`"),
    ),
    (
        "AgentSpec.tools_dir",
        Refuse("`tools_dir` is a local directory and does not exist at a worker; remove it"),
    ),
    ("AgentSpec.limits", Clamp),
    (
        "AgentSpec.approval",
        Refuse("approvals need a human and there is no human at a worker; remove `approval`"),
    ),
    (
        "AgentSpec.self_tools",
        Unless(
            Flag::SelfTools,
            "`self_tools` lets the agent build tools; the envelope does not allow it (allow.self_tools)",
        ),
    ),
    ("AgentSpec.subgraphs", Allow),
    ("AgentSpec.strategy", Allow),
    ("AgentSpec.graph", Allow),
    // Models.
    ("ModelSpec.provider", Covered),
    ("ModelSpec.id", Covered),
    ("ModelSpec.fallbacks", Covered),
    ("ModelSpec.temperature", Allow),
    ("ModelSpec.think", Allow),
    (
        "ModelSpec.allowed",
        Checked("every entry is checked like the model itself"),
    ),
    ("FallbackModelSpec.provider", Covered),
    ("FallbackModelSpec.id", Covered),
    ("FallbackModelSpec.temperature", Allow),
    ("FallbackModelSpec.think", Allow),
    // Definition (prompt text and the result contract).
    ("DefinitionSpec.schema_version", Allow),
    ("DefinitionSpec.id", Allow),
    ("DefinitionSpec.version", Allow),
    ("DefinitionSpec.role", Allow),
    ("DefinitionSpec.goal", Allow),
    ("DefinitionSpec.backstory", Allow),
    ("DefinitionSpec.working_principles", Allow),
    ("DefinitionSpec.autonomy", Allow),
    ("DefinitionSpec.result", Allow),
    ("AutonomySpec.independent_decisions", Allow),
    ("AutonomySpec.escalation_triggers", Allow),
    ("AutonomySpec.escalation_report", Allow),
    ("ResultSpec.required_fields", Allow),
    ("ResultSpec.allowed_statuses", Allow),
    // Inline tools and network grants.
    ("ToolSpec.name", Covered),
    ("ToolSpec.description", Covered),
    ("ToolSpec.args", Covered),
    ("ToolSpec.code", Covered),
    (
        "ToolSpec.network",
        Checked("grant hosts inside network.allowed_hosts"),
    ),
    (
        "NetworkGrantSpec.allowed_hosts",
        Checked("every host covered by network.allowed_hosts"),
    ),
    ("NetworkGrantSpec.methods", Allow),
    ("NetworkGrantSpec.headers", Allow),
    (
        "NetworkGrantSpec.auth",
        Refuse("a task cannot present the worker's workload identity; remove `auth`"),
    ),
    ("NetworkGrantSpec.insecure_http", Allow),
    ("NetworkGrantSpec.max_response_bytes", Allow),
    ("NetworkGrantSpec.request_timeout_ms", Allow),
    ("AuthSpec.spiffe", Covered),
    ("SpiffeAuthSpec.mode", Covered),
    ("SpiffeAuthSpec.id", Covered),
    ("SpiffeAuthSpec.ids", Covered),
    ("SpiffeAuthSpec.trust_domain", Covered),
    ("SpiffeAuthSpec.id_path", Covered),
    ("SpiffeAuthSpec.audience", Covered),
    // Tool packages and skills.
    (
        "ToolPackageSpec.oci",
        Checked("must equal an envelope entry"),
    ),
    (
        "ToolPackageSpec.git",
        Checked("envelope entry or catalog repository"),
    ),
    (
        "ToolPackageSpec.path",
        Checked("folder of the package named by the tag"),
    ),
    (
        "ToolPackageSpec.rev",
        Checked("refused for catalog packages (tag only)"),
    ),
    (
        "ToolPackageSpec.tag",
        Checked("`<package>-vX.Y.Z` inside the catalog's allow-list"),
    ),
    (
        "ToolPackageSpec.branch",
        Checked("refused for catalog packages (tag only)"),
    ),
    ("ToolPackageSpec.tools", Allow),
    ("ToolPackageSpec.as", Allow),
    (
        "ToolPackageSpec.network",
        Checked("grant hosts inside network.allowed_hosts"),
    ),
    ("ToolPackageSpec.config", Allow),
    (
        "SkillSourceSpec.dir",
        Refuse(
            "a local skill directory does not exist at a worker; use a `git` source from a catalog",
        ),
    ),
    ("SkillSourceSpec.git", Checked("catalog repository")),
    ("SkillSourceSpec.path", Allow),
    ("SkillSourceSpec.rev", Checked("refused (tag only)")),
    ("SkillSourceSpec.tag", Checked("required")),
    ("SkillSourceSpec.branch", Checked("refused (tag only)")),
    ("SkillSourceSpec.names", Allow),
    // MCP servers and sub-agents.
    (
        "McpServerSpec.command",
        Checked("only with allow.mcp_stdio"),
    ),
    ("McpServerSpec.args", Covered),
    (
        "McpServerSpec.url",
        Checked("https, host inside network.allowed_hosts"),
    ),
    ("McpServerSpec.transport", Allow),
    ("McpServerSpec.headers", Allow),
    ("McpServerSpec.tools", Allow),
    ("McpServerSpec.resources", Allow),
    (
        "McpServerSpec.auth",
        Refuse(
            "a task cannot present the worker's workload identity to an MCP server; remove `auth`",
        ),
    ),
    (
        "McpServerSpec.workload_api",
        Refuse(
            "a task cannot hand the worker's workload identity to a process; remove `workload_api`",
        ),
    ),
    ("McpServerSpec.timeout", Allow),
    (
        "AgentToolSpec.spec",
        Refuse(
            "a local sub-agent file does not exist at a worker; call an envelope target by `url`",
        ),
    ),
    (
        "AgentToolSpec.url",
        Checked("equal to an envelope agent_tools target"),
    ),
    ("AgentToolSpec.headers", Allow),
    ("AgentToolSpec.description", Allow),
    ("AgentToolSpec.auth", Allow),
    ("AgentToolSpec.timeout", Allow),
    (
        "AgentToolSpec.worker_spec",
        Refuse(
            "a task has no spec files to send on and a worker does not start workers; call an envelope target by `url`",
        ),
    ),
    (
        "AgentToolSpec.envelope",
        Refuse("`envelope` belongs to `worker_spec`, which a task spec cannot use"),
    ),
    // Built-in tools.
    (
        "BuiltinToolsSpec.tools",
        Checked("groups inside the envelope; `user` refused; `command` needs allow.command"),
    ),
    (
        "BuiltinToolsSpec.root",
        Refuse("the worker sets the root (the task's temporary directory); remove `root`"),
    ),
    (
        "BuiltinToolsSpec.git",
        Checked(
            "repository host inside network.allowed_hosts; use_token needs GIT_TOKEN in credentials",
        ),
    ),
    (
        "BuiltinToolsSpec.command",
        Checked("env names inside credentials"),
    ),
    ("CommandSpec.allowed", Allow),
    (
        "CommandSpec.shell",
        Refuse("shell mode needs a human's approval; use an allow-list of programs instead"),
    ),
    (
        "CommandSpec.i_understand_shell",
        Refuse("shell mode needs a human's approval; use an allow-list of programs instead"),
    ),
    ("CommandSpec.approve_each_call", Allow),
    ("CommandSpec.timeout_secs", Allow),
    ("CommandSpec.max_output_bytes", Allow),
    (
        "CommandSpec.env",
        Checked("names inside credentials (or PATH)"),
    ),
    (
        "CommandSpec.workload_api",
        Refuse(
            "a task cannot hand the worker's workload identity to a program; remove `workload_api`",
        ),
    ),
    (
        "GitSpec.repo_url",
        Checked("host inside network.allowed_hosts"),
    ),
    ("GitSpec.directory", Allow),
    ("GitSpec.push_policy", Allow),
    (
        "GitSpec.use_token",
        Checked("needs GIT_TOKEN in credentials"),
    ),
    (
        "GitSpec.auth",
        Refuse("a task cannot present the worker's workload identity to a git host; remove `auth`"),
    ),
    // Knowledge and memory (refused as a whole).
    ("KnowledgeSpec.sources", Covered),
    ("KnowledgeSpec.urls", Covered),
    ("KnowledgeSpec.embedding_model", Covered),
    ("KnowledgeSpec.tool", Covered),
    ("KnowledgeSpec.top_k", Covered),
    ("KnowledgeSpec.chunk_size", Covered),
    ("KnowledgeSpec.min_similarity", Covered),
    ("KnowledgeSpec.inject", Covered),
    ("KnowledgeSpec.tool_enabled", Covered),
    ("KnowledgeSpec.index", Covered),
    ("KnowledgeSpec.store", Covered),
    ("KnowledgeStoreSpec.kind", Covered),
    ("KnowledgeStoreSpec.url_env", Covered),
    ("LongTermMemorySpec.store", Covered),
    ("LongTermMemorySpec.vector_store", Covered),
    ("LongTermMemorySpec.embedding_model", Covered),
    ("LongTermMemorySpec.remember_tool", Covered),
    ("LongTermMemorySpec.recall_tool", Covered),
    ("LongTermMemorySpec.top_k", Covered),
    ("LongTermMemorySpec.auto_recall", Covered),
    ("LongTermMemorySpec.auto_remember", Covered),
    ("LongTermMemorySpec.tools", Covered),
    ("LongTermMemorySpec.remember_compressed", Covered),
    ("MemoryVectorStoreSpec.kind", Covered),
    ("MemoryVectorStoreSpec.url_env", Covered),
    ("MemoryVectorStoreSpec.ttl_days", Covered),
    ("MemoryVectorStoreSpec.min_similarity", Covered),
    // Limits, approval, self tools.
    ("LimitsSpec.max_steps", Clamp),
    ("LimitsSpec.max_tool_calls", Clamp),
    ("LimitsSpec.max_tokens", Clamp),
    ("LimitsSpec.max_cost", Clamp),
    ("LimitsSpec.max_prompt_tokens", Clamp),
    ("ApprovalSpec.tools", Covered),
    ("SelfToolsSpec.enabled", Covered),
    ("SelfToolsSpec.tool", Covered),
    ("SelfToolsSpec.max_tools", Covered),
    ("SelfToolsSpec.max_code_bytes", Covered),
    (
        "SelfToolsSpec.confirm",
        Checked("must be false: no human confirms at a worker"),
    ),
    (
        "SelfToolsSpec.save",
        Refuse(
            "saving tools needs `tools_dir`, which does not exist at a worker; set `save` to false",
        ),
    ),
    (
        "SelfToolsSpec.network",
        Checked("grant hosts inside network.allowed_hosts"),
    ),
    // Graphs.
    ("SubgraphSpec.input", Allow),
    ("SubgraphSpec.output", Allow),
    ("SubgraphSpec.tools", Allow),
    (
        "SubgraphSpec.self_tools",
        Unless(
            Flag::SelfTools,
            "`self_tools` lets the agent build tools; the envelope does not allow it (allow.self_tools)",
        ),
    ),
    (
        "SubgraphSpec.model",
        Checked("models: provider:id against the envelope's patterns"),
    ),
    ("SubgraphSpec.graph", Allow),
    ("StrategySpec.kind", Allow),
    ("StrategySpec.params", Allow),
    (
        "GraphSpec.nodes",
        Checked("node kinds from the allowed list; `code` needs allow.code"),
    ),
    (
        "GraphSpec.edges",
        Checked("conditions from the allowed list; `on_code` needs allow.code"),
    ),
    ("EdgeSpec.from", Allow),
    ("EdgeSpec.to", Allow),
    (
        "EdgeSpec.when",
        Checked("condition kinds from the allowed list"),
    ),
    (
        "EdgeSpec.transform",
        Unless(
            Flag::Code,
            "an edge `transform` runs inline code; the envelope does not allow code (allow.code)",
        ),
    ),
    ("TransformSpec.input", Covered),
    ("TransformSpec.output", Covered),
    ("TransformSpec.code", Covered),
    ("ConditionSpec.kind", Checked("allowed condition kinds")),
    ("ConditionSpec.params", Allow),
    ("NodeSpec.id", Allow),
    ("NodeSpec.kind", Checked("allowed node kinds")),
    ("NodeSpec.params", Allow),
];

/// The rule of a schema property, or `None` if it has none (then it is refused).
pub(crate) fn class(key: &str) -> Option<&'static Class> {
    RULES
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, class)| class)
}

/// Node kinds a task may use, besides `code` (which needs `allow.code`). A kind of the node
/// catalog or the structural kinds that is missing here is refused; the guard test fails until
/// someone has decided.
pub(crate) const ALLOWED_NODE_KINDS: &[&str] = &[
    "llm_request",
    "llm_request_best_of",
    "llm_request_only_tools",
    "llm_request_force_tool",
    "set_model",
    "store",
    "load",
    "decide",
    "agent",
    "llm_continue",
    "llm_reason",
    "llm_verify",
    "report_result",
    "llm_moderate",
    "get_field",
    "execute_tool",
    "llm_send_tool_result",
    "llm_request_streaming",
    "execute_multiple_tools",
    "llm_send_multiple_tool_results",
    "compress_history",
    "llm_request_structured",
    "subgraph",
    "plan",
    "goap",
    "parallel",
    "for_each",
];

/// Condition kinds a task may use, besides `on_code`.
pub(crate) const ALLOWED_CONDITION_KINDS: &[&str] = &[
    "on_assistant_message",
    "on_multiple_tool_calls",
    "on_tool_call",
    "on_field",
    "on_decision",
    "on_history_longer",
    "on_history_tokens_above",
];

/// The rule of a node kind: `Allow`, `Unless(Code, …)` for `code`, `None` for an unknown kind.
pub(crate) fn node_kind_class(kind: &str) -> Option<Class> {
    if kind == ahornblatt_spec_model::CODE_KIND {
        Some(Unless(Flag::Code, "node kind `code` runs inline code"))
    } else if ALLOWED_NODE_KINDS.contains(&kind) {
        Some(Allow)
    } else {
        None
    }
}
