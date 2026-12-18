//! The envelopes of a worker harness as a ConfigMap (ADR-0142 stage 3, F09.14): what the pod of
//! `ahornblatt worker serve` reads. Pure like the rest of `render`.
//!
//! One ConfigMap `ahornblatt-worker` holds, per served envelope, `<name>.envelope.json` (a worker
//! harness shaped document the CLI reads) and `<name>.ahornblatt.lock` (the lock of the envelope's
//! tool packages). They are mounted as single files below `/etc/ahornblatt-worker/<name>/`, a
//! folder of its own per envelope (the tool policy of the workspace travels there too, as
//! `<name>.ahornblatt.toml` and its key files, ADR-0142 gaps part 3): the CLI carries the `ahornblatt.lock` next to an envelope into
//! its task directories, and `/etc/ahornblatt` (the agent's `ahornblatt.toml`, the credential
//! sources) must not be copied there.

use ahornblatt_spec::WorkerEnvelope;
use serde_json::{Value, json};

use crate::agent_files::MAX_BYTES;
use crate::names::{MANAGED_BY, MANAGER};

/// The ConfigMap with the envelopes.
pub const WORKER_MAP: &str = "ahornblatt-worker";
/// The volume of that ConfigMap in the pod.
pub const WORKER_VOLUME: &str = "worker";
/// Where the envelopes are mounted (a folder per envelope).
pub const WORKER_DIR: &str = "/etc/ahornblatt-worker";
/// The parent of the task directories: an `emptyDir` of the pod, deleted with it.
pub const WORK_DIR: &str = "/work";
/// The size limit of [`WORK_DIR`]; a pod that fills it is evicted instead of filling the node.
pub const WORK_SIZE_LIMIT: &str = "1Gi";

/// One envelope a pod serves: its name (the harness name), the envelope and the text of the
/// lockfile of its tool packages.
#[derive(Debug, Clone)]
pub struct WorkerMember<'a> {
    pub name: &'a str,
    pub envelope: &'a WorkerEnvelope,
    pub lock: Option<&'a str>,
    /// The allowed-signers file with the keys the envelope's catalogs name (`<key name> <key>` per
    /// line, the studio-wide trusted keys; `allowed_signers` next to the harness file).
    pub signers: Option<&'a str>,
    /// The files of the tool policy the pod carries next to the envelope (`ahornblatt.toml` with
    /// the `[tool_packages]` rules and the key files it names), as `(file name, text)`.
    pub policy: &'a [(String, String)],
}

/// What `render` needs of the envelopes.
#[derive(Debug, Clone)]
pub struct WorkerDeploy {
    /// The ConfigMap [`WORKER_MAP`].
    pub object: Value,
    /// The `subPath` mounts of its files.
    pub mounts: Vec<Value>,
    /// The envelope files in the container, in the order of the members (`--envelope`).
    pub envelope_paths: Vec<String>,
    /// `sandbox.runtime_class` of the envelopes (one class for the pod).
    pub runtime_class: Option<String>,
}

/// The ConfigMap, mounts and arguments for `members`. An error when the pod could not serve them:
/// no members, a package lock missing, envelopes that ask for different sandbox classes (a pod has
/// one `runtimeClassName`), or more than a ConfigMap holds.
pub fn worker_deploy(namespace: &str, members: &[WorkerMember]) -> Result<WorkerDeploy, String> {
    if members.is_empty() {
        return Err("a worker pod serves at least one envelope".to_owned());
    }
    let class_of = |member: &WorkerMember| {
        member
            .envelope
            .sandbox
            .as_ref()
            .map(|sandbox| sandbox.runtime_class.trim().to_owned())
    };
    let runtime_class = class_of(&members[0]);
    if let Some(other) = members[1..]
        .iter()
        .find(|member| class_of(member) != runtime_class)
    {
        return Err(format!(
            "the envelopes '{}' and '{}' ask for different sandbox classes: the pods of a pool have one `runtimeClassName`; serve them from separate pools",
            members[0].name, other.name
        ));
    }
    let mut data = serde_json::Map::new();
    let mut mounts = Vec::new();
    let mut envelope_paths = Vec::new();
    let mut size = 0;
    for member in members {
        let document = json!({ "version": 1, "name": member.name, "mode": "worker",
            "worker": member.envelope });
        let text = serde_json::to_string_pretty(&document).map_err(|error| error.to_string())?;
        let folder = format!("{WORKER_DIR}/{}", member.name);
        let mut files = vec![(
            "envelope.json",
            format!("{}.envelope.json", member.name),
            text,
        )];
        match (member.envelope.tool_packages.is_empty(), member.lock) {
            (false, None) => {
                return Err(format!(
                    "the envelope '{}' lists tool_packages, which the worker resolves `--locked` at start: put their ahornblatt.lock next to the harness file (`ahornblatt tools lock` on a spec that lists the same packages)",
                    member.name
                ));
            }
            (_, Some(lock)) if !member.envelope.tool_packages.is_empty() => files.push((
                "ahornblatt.lock",
                format!("{}.ahornblatt.lock", member.name),
                lock.to_owned(),
            )),
            _ => {}
        }
        if !member.envelope.package_catalogs.is_empty() {
            let Some(signers) = member.signers else {
                return Err(format!(
                    "the envelope '{}' lists package_catalogs, whose tags the worker verifies against trusted keys: put the file `allowed_signers` (one `<key name> <ssh public key>` line per key, the names the catalogs list under `signers`) next to the harness file",
                    member.name
                ));
            };
            let known = signer_names(signers);
            for (index, catalog) in member.envelope.package_catalogs.iter().enumerate() {
                if let Some(missing) = catalog.signers.iter().find(|name| !known.contains(*name)) {
                    return Err(format!(
                        "the envelope '{}': /package_catalogs/{index}/signers: no key named '{missing}' in `allowed_signers` (it has: {})",
                        member.name,
                        known.iter().cloned().collect::<Vec<_>>().join(", ")
                    ));
                }
            }
            files.push((
                "allowed_signers",
                format!("{}.allowed_signers", member.name),
                signers.to_owned(),
            ));
        }
        for (file, text) in member.policy {
            files.push((
                file.as_str(),
                format!("{}.{file}", member.name),
                text.clone(),
            ));
        }
        for (file, key, text) in files {
            size += text.len();
            mounts.push(
                json!({"name": WORKER_VOLUME, "mountPath": format!("{folder}/{file}"),
                "subPath": key, "readOnly": true}),
            );
            data.insert(key, json!(text));
        }
        envelope_paths.push(format!("{folder}/envelope.json"));
    }
    if size > MAX_BYTES {
        return Err(format!(
            "the envelopes are {} KiB: a ConfigMap holds about 1 MiB at most",
            size.div_ceil(1024)
        ));
    }
    let object = json!({"apiVersion": "v1", "kind": "ConfigMap",
        "metadata": {"name": WORKER_MAP, "namespace": namespace, "labels": {MANAGED_BY: MANAGER}},
        "data": data});
    Ok(WorkerDeploy {
        object,
        mounts,
        envelope_paths,
        runtime_class: runtime_class.filter(|class| !class.is_empty()),
    })
}

/// The key names of an allowed-signers file: the principals of its lines.
fn signer_names(text: &str) -> std::collections::BTreeSet<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter_map(|line| line.split_whitespace().next())
        .flat_map(|principals| principals.trim_matches('"').split(','))
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn envelope(value: Value) -> WorkerEnvelope {
        WorkerEnvelope::parse(&value.to_string()).unwrap()
    }

    fn member<'a>(
        name: &'a str,
        envelope: &'a WorkerEnvelope,
        lock: Option<&'a str>,
    ) -> WorkerMember<'a> {
        WorkerMember {
            name,
            envelope,
            lock,
            signers: None,
            policy: &[],
        }
    }

    #[test]
    fn an_envelope_is_a_file_of_its_own_folder_that_the_cli_reads_back() {
        let research = envelope(json!({ "models": ["anthropic:*"] }));

        let deploy = worker_deploy("ns", &[member("research", &research, None)]).unwrap();

        assert_eq!(
            deploy.envelope_paths,
            ["/etc/ahornblatt-worker/research/envelope.json"]
        );
        let text = deploy.object["data"]["research.envelope.json"]
            .as_str()
            .unwrap();
        let read = ahornblatt_spec::Harness::parse(text).unwrap();
        assert_eq!(
            (read.name.as_str(), read.worker.as_ref()),
            ("research", Some(&research))
        );
        assert_eq!(deploy.object["metadata"]["name"], WORKER_MAP);
        assert_eq!(deploy.mounts.len(), 1);
        assert_eq!(deploy.mounts[0]["subPath"], "research.envelope.json");
        assert_eq!(deploy.runtime_class, None);
    }

    #[test]
    fn the_lock_comes_along_only_with_tool_packages_and_is_required_for_them() {
        let packages = envelope(json!({
            "tool_packages": [{ "git": "https://github.com/acme/tools", "path": "fetch",
                                "tag": "fetch-v1.0.0" }]
        }));
        let plain = envelope(json!({}));

        let missing = worker_deploy("ns", &[member("p", &packages, None)]).unwrap_err();
        let with_lock = worker_deploy(
            "ns",
            &[member("p", &packages, Some("{\"lock_version\":1}"))],
        )
        .unwrap();
        let unused_lock =
            worker_deploy("ns", &[member("q", &plain, Some("{\"lock_version\":1}"))]).unwrap();

        assert!(missing.contains("ahornblatt.lock"), "{missing}");
        assert_eq!(with_lock.mounts.len(), 2);
        assert_eq!(
            with_lock.mounts[1]["mountPath"],
            "/etc/ahornblatt-worker/p/ahornblatt.lock"
        );
        assert_eq!(unused_lock.mounts.len(), 1);
    }

    #[test]
    fn a_pod_has_one_sandbox_class() {
        let gvisor = envelope(json!({ "sandbox": { "runtime_class": "gvisor" } }));
        let plain = envelope(json!({}));

        let one = worker_deploy("ns", &[member("a", &gvisor, None)]).unwrap();
        let both = worker_deploy(
            "ns",
            &[member("a", &gvisor, None), member("b", &gvisor, None)],
        )
        .unwrap();
        let mixed = worker_deploy(
            "ns",
            &[member("a", &gvisor, None), member("b", &plain, None)],
        );

        assert_eq!(one.runtime_class.as_deref(), Some("gvisor"));
        assert_eq!(both.runtime_class.as_deref(), Some("gvisor"));
        assert!(mixed.unwrap_err().contains("different sandbox classes"));
    }
}
