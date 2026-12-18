//! The prepared agent tree (ADR-0115) as a library below the apps: a spec and the specs of its
//! sub-agents, read and checked once with one set of rules, then resolved (git skills, tool
//! packages, code tools) and, for an image, copied. The host and `ahornblatt-tools` both use it, so
//! `spec validate`, `run`, `generate` and `tools lock` agree on what a tree is (ADR-0118).
//!
//! Checks that need more than this crate knows are options of the read phase ([`ReadOptions`]):
//! the model providers the program supports, and whether local skill directories are checked.

mod build;
mod harness;
mod harness_links;
mod harness_types;
mod network_policy;
mod pod_policy;
mod skills;
mod spec_file;
mod tree;
mod worker_source;
mod worker_spec;

pub use ahornblatt_generator::CompanionKind;
pub use build::build_tools;
pub use harness::{HarnessConfig, check_cache_size, harness_config, harness_registry};
pub use harness_links::{HarnessLink, HarnessLinks, harness_references, workspace_root};
pub use harness_types::{HarnessTypeProblem, TypeSeverity, check_harness_types};
pub use network_policy::{check_spec as check_network_policy, load_policy as load_network_policy};
pub use pod_policy::{POD_POLICY_FILE, POD_SIGNERS_FILE, PodPolicy, nearest_policy_file};
pub use skills::{check_local, replace_with_dir};
pub use spec_file::{
    FileReference, ReferenceKind, file_references, read_spec, resolve_code_file,
    resolve_file_references, warning_lines,
};
pub use tree::{
    APP_TOOL_CACHE, AgentNode, AgentTree, Child, ReadErrors, ReadOptions, Resolution,
    ResolveOptions, ResolvedSkill,
};
pub use worker_source::{WorkerSource, WorkerSourceMember, worker_source};
pub use worker_spec::check_worker_specs;
