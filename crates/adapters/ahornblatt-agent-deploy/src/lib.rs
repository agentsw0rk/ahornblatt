//! The objects of `ahornblatt-k8-ops agent deploy` as a library below the apps (ADR-0128 addendum
//! H11): [`render`] makes them from a [`DeployInput`], the `gather` functions and the readers of
//! the agent tree, the callers and the egress destinations make the input.

pub mod agent_files;
pub mod apply;
pub mod callers;
pub mod config;
pub mod egress;
pub mod env;
pub mod gather;
pub mod harness;
pub mod identity;
pub mod names;
pub mod objects;
pub mod ollama;
pub mod owner;
mod render;
pub mod rights;
pub mod rollout;
pub mod schedules;
pub mod studio;
pub mod users;
pub mod worker;
pub mod yaml;

pub use render::{DeployInput, DeploySettings, OtelSettings, render};
