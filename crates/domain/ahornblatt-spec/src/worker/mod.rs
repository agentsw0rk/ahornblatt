//! Worker envelopes at the spec level (ADR-0142, F09.12): the admission check `admit`.
//!
//! Every property of the `AgentSpec` schema has a rule in `rules.rs`; a guard test walks the
//! schema and fails for a property without one, and a property without a rule is refused at run
//! time too.

mod admit;
mod rules;
mod schema;

use ahornblatt_spec_model::WorkerEnvelope;

pub use admit::{admit, catalog_of, host_covered};
use rules::Flag;

/// One reason a task spec is not admitted: where, and what to change.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Violation {
    /// JSON pointer (RFC 6901) of the place in the task spec; empty for the whole spec.
    pub pointer: String,
    /// What is wrong and what to change.
    pub message: String,
}

impl std::fmt::Display for Violation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.pointer, self.message)
    }
}

fn flag_allowed(envelope: &WorkerEnvelope, flag: Flag) -> bool {
    match flag {
        Flag::Code => envelope.allow.code,
        Flag::SelfTools => envelope.allow.self_tools,
    }
}

#[cfg(test)]
mod guard;
