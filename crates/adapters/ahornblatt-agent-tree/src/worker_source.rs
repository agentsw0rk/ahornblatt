//! The envelopes a worker harness serves (ADR-0142 stage 3): its own, or for a pool those of the
//! harnesses it names in the same workspace. Shared by `ahornblatt harness validate` and
//! `ahornblatt-k8-ops agent deploy`, so both apply the same pool rules.

use std::path::Path;

use ahornblatt_spec::{Harness, WorkerEnvelope, check_pool};

use crate::{HarnessLinks, PodPolicy, nearest_policy_file};

/// One envelope of a worker pod: the name of its harness, the envelope and the lockfile of its
/// tool packages (`ahornblatt.lock` in the folder of the harness file), if there is one.
#[derive(Debug, Clone)]
pub struct WorkerSourceMember {
    pub name: String,
    pub envelope: WorkerEnvelope,
    pub lock: Option<String>,
    /// The allowed-signers file next to the harness file (`allowed_signers`): the keys, by name,
    /// that the envelope's package catalogs list as `signers`.
    pub signers: Option<String>,
    /// The workspace's `[tool_packages]` policy (the nearest `ahornblatt.toml`) with the keys it
    /// names, to be carried into the pod next to the envelope; `None` without such rules.
    pub policy: Option<PodPolicy>,
}

/// What a worker harness serves.
#[derive(Debug, Clone)]
pub struct WorkerSource {
    /// In the order of `pool.envelopes`, or the harness's own envelope alone.
    pub members: Vec<WorkerSourceMember>,
    /// Things to look at but not to refuse (a pool whose envelopes differ in `credentials`).
    pub warnings: Vec<String>,
}

fn lock_next_to(file: &Path) -> Result<Option<String>, String> {
    read_next_to(file, "ahornblatt.lock")
}

fn signers_next_to(file: &Path) -> Result<Option<String>, String> {
    read_next_to(file, "allowed_signers")
}

fn policy_of(file: &Path) -> Result<Option<PodPolicy>, String> {
    match nearest_policy_file(file) {
        Some(policy_file) => PodPolicy::read(&policy_file),
        None => Ok(None),
    }
}

fn read_next_to(file: &Path, name: &str) -> Result<Option<String>, String> {
    let lock = file
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .join(name);
    match std::fs::read_to_string(&lock) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{}: {error}", lock.display())),
    }
}

/// The envelopes `harness` (read from `file`) serves. Errors are lines
/// `<file>:<pointer>: <message>`.
pub fn worker_source(
    file: &Path,
    harness: &Harness,
    links: &HarnessLinks,
) -> Result<WorkerSource, String> {
    let shown = file.display();
    if !harness.is_worker() {
        return Err(format!(
            "{shown}: '{}' is not a worker harness (`mode` is not \"worker\")",
            harness.name
        ));
    }
    if let Some(envelope) = &harness.worker {
        return Ok(WorkerSource {
            members: vec![WorkerSourceMember {
                name: harness.name.clone(),
                envelope: envelope.clone(),
                lock: lock_next_to(file)?,
                signers: signers_next_to(file)?,
                policy: policy_of(file)?,
            }],
            warnings: Vec::new(),
        });
    }
    let Some(pool) = &harness.pool else {
        return Err(format!("{shown}:/worker: missing required field"));
    };
    let mut found: Vec<Option<&(std::path::PathBuf, Harness)>> = Vec::new();
    let mut ambiguous = Vec::new();
    for (index, name) in pool.envelopes.iter().enumerate() {
        let mut matches = links
            .harnesses()
            .iter()
            .filter(|(_, other)| other.name == *name);
        let first = matches.next();
        if first.is_some() && matches.next().is_some() {
            ambiguous.push(format!(
                "{shown}:/pool/envelopes/{index}: more than one harness file is named '{name}'"
            ));
        }
        found.push(first);
    }
    if !ambiguous.is_empty() {
        return Err(ambiguous.join("\n"));
    }
    let members: Vec<Option<&Harness>> = found
        .iter()
        .map(|entry| entry.map(|(_, harness)| harness))
        .collect();
    let report = check_pool(pool, &members);
    if !report.errors.is_empty() {
        return Err(report
            .errors
            .iter()
            .map(|(pointer, message)| format!("{shown}:{pointer}: {message}"))
            .collect::<Vec<_>>()
            .join("\n"));
    }
    let mut source = Vec::new();
    for entry in found.into_iter().flatten() {
        let (member_file, member) = entry;
        let envelope = member
            .worker
            .clone()
            .ok_or_else(|| format!("{shown}:/pool/envelopes: '{}' has no envelope", member.name))?;
        source.push(WorkerSourceMember {
            name: member.name.clone(),
            envelope,
            lock: lock_next_to(member_file)?,
            signers: signers_next_to(member_file)?,
            policy: policy_of(member_file)?,
        });
    }
    Ok(WorkerSource {
        members: source,
        warnings: report
            .warnings
            .into_iter()
            .map(|warning| format!("{shown}: {warning}"))
            .collect(),
    })
}
