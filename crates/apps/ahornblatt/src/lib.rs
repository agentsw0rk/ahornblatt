//! ahornblatt – facade: re-exports the sub-crates and the composition root `ahornblatt-host` under the
//! same module paths (ADR-0108, stage 4a), and `chat_api`, `observations` and `service` of `ahornblatt-server` (stage 4c).
//! Cargo features (all on by default): `macros`, `ollama`, `openai`, `anthropic`, `gemini`, `bedrock`,
//! `sandbox`, `packages` (tool packages from OCI registries, ADR-0107; implies `sandbox`), `mcp`, `builtin` (light built-in tools: files, key-value, user I/O, think, to-do), `git` (git tools), `fetch` (the `fetch` tool), `atlassian` (Jira and Confluence tools; ADR-0108), `sql`, `pgvector` (PostgreSQL with pgvector for knowledge and long-term memory, ADR-0106), `otel`, `a2a`, `systemone`; `service` (generated crates as HTTP services; implies `mcp`); `loader` needs `mcp`, `builtin`, `sandbox` and `a2a` (tool packages in it need `packages`).

pub use ahornblatt_agents as agents;
pub use ahornblatt_builder_agent as builder_agent;
pub use ahornblatt_graph as graph;
pub use ahornblatt_interpreter as interpreter;
pub use ahornblatt_llm as llm;
/// Tools from functions (`#[ahornblatt::tool]`) and from `impl` blocks (`#[ahornblatt::toolset]`);
/// the generated code only needs this crate (ADR-0003 addendum).
#[cfg(feature = "macros")]
pub use ahornblatt_macros::{facade_tool as tool, facade_toolset as toolset};
pub use ahornblatt_prompt as prompt;
pub use ahornblatt_rag as rag;
pub use ahornblatt_spec as spec;
pub use ahornblatt_toolbuild as toolbuild;
pub use ahornblatt_tools as tools;

#[cfg(feature = "anthropic")]
pub use ahornblatt_anthropic as anthropic;
#[cfg(feature = "bedrock")]
pub use ahornblatt_bedrock as bedrock;
#[cfg(feature = "gemini")]
pub use ahornblatt_gemini as gemini;
#[cfg(feature = "ollama")]
pub use ahornblatt_ollama as ollama;
#[cfg(feature = "openai")]
pub use ahornblatt_openai as openai;
#[cfg(feature = "sandbox")]
pub use ahornblatt_sandbox as sandbox;
#[cfg(feature = "packages")]
pub use ahornblatt_toolpkg as toolpkg;

#[cfg(feature = "builtin")]
pub use ahornblatt_host::builtin;
#[cfg(all(
    feature = "mcp",
    feature = "builtin",
    feature = "sandbox",
    feature = "a2a"
))]
pub use ahornblatt_host::loader;
#[cfg(feature = "mcp")]
pub use ahornblatt_host::mcp;
#[cfg(feature = "otel")]
pub use ahornblatt_host::otel;
#[cfg(feature = "packages")]
pub use ahornblatt_host::packages;
#[cfg(feature = "pgvector")]
pub use ahornblatt_host::pgvector;
#[cfg(feature = "systemone")]
pub use ahornblatt_host::systemone;
pub use ahornblatt_host::{app, attachments, builder, cache, checkpoints, config, env, features};
pub use ahornblatt_host::{memory, providers, provisioning, runtime, spec_schema};
#[cfg(feature = "sandbox")]
pub use ahornblatt_host::{self_tools, tool_network, tools_dir};

#[cfg(feature = "service")]
pub use ahornblatt_server::service;
pub use ahornblatt_server::{chat_api, observations};

/// Everyday imports in one line: `use ahornblatt::prelude::*;` – the spec with its extension trait
/// `AgentSpecExt` (`from_json`, `validate`, `warnings`; ADR-0108 stage 6), the interpreter, the loader,
/// providers, configuration, prompts, tools and the tool macros.
pub mod prelude {
    pub use ahornblatt_agents::{AgentContext, Budget};
    pub use ahornblatt_host::config::{Config, Env, MapEnv, ProcessEnv};
    #[cfg(all(
        feature = "mcp",
        feature = "builtin",
        feature = "sandbox",
        feature = "a2a"
    ))]
    pub use ahornblatt_host::loader::{AgentLoader, load_spec};
    pub use ahornblatt_host::providers::executor_from_env;
    pub use ahornblatt_interpreter::Interpreter;
    pub use ahornblatt_llm::PromptExecutor;
    pub use ahornblatt_prompt::{LlModel, Message, Prices, Prompt, ToolDescriptor, Usage};
    pub use ahornblatt_spec::{AgentSpec, AgentSpecExt};
    pub use ahornblatt_tools::{DynTool, ToolError, ToolRegistry};

    #[cfg(feature = "macros")]
    pub use crate::{tool, toolset};
}
