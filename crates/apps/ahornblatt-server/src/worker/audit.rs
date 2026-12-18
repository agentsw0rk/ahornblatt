//! The audit line of a task (ADR-0142 "Callers, secrets, observability"): one JSON line per task
//! with time, caller, envelope, spec hash, the `admit` verdict by pointer, packages, cost and
//! outcome. The spec itself is not in it unless the envelope says `log_specs`.

use std::sync::Arc;

use serde_json::{Value, json};

use super::Origin;

/// Where the audit lines go; one call per line (no trailing newline).
pub type AuditSink = Arc<dyn Fn(&str) + Send + Sync>;

/// What is known about a task as it goes through the checks.
pub(super) struct Audit {
    pub(super) time: String,
    pub(super) task_id: String,
    pub(super) caller: String,
    pub(super) envelope: String,
    pub(super) spec_sha256: Option<String>,
    /// Only with `log_specs: true`.
    pub(super) spec: Option<Value>,
    /// `not_checked`, `admitted` or `refused`.
    pub(super) admit: &'static str,
    /// Pointers of the violations.
    pub(super) violations: Vec<String>,
    pub(super) packages: Vec<String>,
    /// Per-task packages from a catalog: where, commit, module digests, signer (stage 4).
    pub(super) released: Vec<Value>,
}

impl Audit {
    pub(super) fn start(envelope: &str, origin: &Origin) -> Self {
        Self {
            time: crate::a2a::timestamp(),
            task_id: origin.task_id.clone(),
            caller: origin.caller.clone(),
            envelope: envelope.to_owned(),
            spec_sha256: None,
            spec: None,
            admit: "not_checked",
            violations: Vec::new(),
            packages: Vec::new(),
            released: Vec::new(),
        }
    }
}

/// The audit line of a finished task.
pub(super) struct AuditRecord<'a> {
    pub(super) audit: &'a Audit,
    pub(super) outcome: &'static str,
    pub(super) code: Option<&'a str>,
    pub(super) cost: Option<f64>,
}

impl AuditRecord<'_> {
    pub(super) fn to_line(&self) -> String {
        let audit = self.audit;
        let mut line = json!({
            "event": "worker_task",
            "time": audit.time,
            "task_id": audit.task_id,
            "caller": audit.caller,
            "envelope": audit.envelope,
            "spec_sha256": audit.spec_sha256,
            "admit": { "verdict": audit.admit, "violations": audit.violations },
            "packages": audit.packages,
            "released": audit.released,
            "cost": self.cost,
            "outcome": self.outcome,
        });
        if let Some(code) = self.code {
            line["code"] = json!(code);
        }
        if let Some(spec) = &audit.spec {
            line["spec"] = spec.clone();
        }
        line.to_string()
    }
}
