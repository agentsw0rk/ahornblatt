//! The objects of `ahornblatt-k8-ops agent deploy`, rendered from one input.
//!
//! [`render`] is pure: everything it needs is in [`DeployInput`], read beforehand (the harness
//! settings, the cluster's facts, the agent tree, the callers). It returns the namespaced
//! Kubernetes objects in the order `agent deploy` applies them.

use serde_json::Value;

use crate::agent_files::TreeMap;
use crate::callers::{self, Callers};
use crate::objects::{
    Plan, RUNS_DIR, claim_object, config_map_object, deployment_object, ingress_object,
    service_account_object, service_object,
};
use crate::users::{self, Users};
use crate::worker::WorkerDeploy;

/// `--otel`: where the traces go and whether contents are recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OtelSettings {
    pub endpoint: String,
    pub content: bool,
}

/// What the harness (or the flags) decide about the pod and what it is reached by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeploySettings {
    /// The image, by tag or by digest (`repository@sha256:…`).
    pub image: String,
    pub port: u16,
    pub mtls_port: u16,
    pub replicas: u32,
    pub cpu: Option<String>,
    pub memory: Option<String>,
    /// The size of the data volume claim; without it the data volume is an `emptyDir`.
    pub data_size: Option<String>,
    /// The Ingress's host; without it there is no Ingress.
    pub host: Option<String>,
    pub tls_issuer: Option<String>,
    pub ingress_class: Option<String>,
    pub otel: Option<OtelSettings>,
    pub events: bool,
    /// The agent's spec lists tools that need an approval (`approval.tools`, ADR-0149): the pod
    /// gets a checkpoint store in the data volume (`AHORNBLATT_RUNS_DIR`, `--runs-dir`), where a
    /// paused run waits for its decision.
    pub checkpoints: bool,
}

/// Everything [`render`] needs.
#[derive(Debug, Clone)]
pub struct DeployInput {
    pub agent: String,
    pub namespace: String,
    pub settings: DeploySettings,
    /// `--env`, checked: `(name, value)`, sorted by name.
    pub env: Vec<(String, String)>,
    /// The text of the agent's `ahornblatt.toml` as the pod will read it (with the mapping of the
    /// server token). It goes into the ConfigMap `ahornblatt-config` and into the pod hash.
    pub config: String,
    /// The agent tree (`--spec`); without it the pod runs the service of the image.
    pub tree: Option<TreeMap>,
    /// `(AHORNBLATT_IDENTITY_URL, AHORNBLATT_IDENTITY_SPIFFE_ID)` with `--identity`.
    pub identity: Option<(String, String)>,
    /// The current `ahornblatt-callers`; `None` when the ConfigMap does not exist yet. It is
    /// rendered **only then** (as `{}`): `agent allow` owns it and a deploy never replaces it.
    /// The NetworkPolicy of the mTLS port follows these callers.
    pub callers: Option<Callers>,
    /// The current `ahornblatt-users` (F11.12); `None` when the ConfigMap does not exist yet. Like the
    /// callers it is rendered **only then** (as `{}`): `agent user` owns it. Not part of the pod hash.
    pub users: Option<Users>,
    /// The name of an image pull Secret of the namespace (copied there by `agent deploy
    /// --pull-secret`; the Secret itself is never rendered): the service account names it.
    pub pull_secret: Option<String>,
    /// The NetworkPolicy `ahornblatt-egress` (`egress::plan`), with `--egress`.
    pub egress_policy: Option<Value>,
    /// The envelopes of a worker harness (ADR-0142): the pod runs `ahornblatt worker serve`
    /// instead of the service of the image or of a tree; never together with `tree`.
    pub worker: Option<WorkerDeploy>,
}

/// The objects, in the order they are applied: the service account (only with a pull secret), the
/// ConfigMaps `ahornblatt-config`, `ahornblatt-callers` (only if it does not exist) and
/// `ahornblatt-agent` (with a tree), the claim (with `data_size`), the Deployment, the Service, the
/// Ingress (with a host) and the NetworkPolicies `ahornblatt-mtls-callers` and `ahornblatt-egress`
/// (with a policy). No Secret, no Namespace, no OpenBao or SPIRE object: those are `agent add`.
pub fn render(input: &DeployInput) -> Vec<Value> {
    let agent = input.agent.as_str();
    let namespace = input.namespace.as_str();
    let settings = &input.settings;
    let mut objects = Vec::new();
    if let Some(secret) = &input.pull_secret {
        objects.push(service_account_object(agent, namespace, Some(secret)));
    }
    objects.push(config_map_object(namespace, &input.config));
    if input.callers.is_none() {
        objects.push(callers::callers_object(namespace, &Callers::new()));
    }
    if input.users.is_none() {
        objects.push(users::users_object(namespace, &Users::new()));
    }
    if let Some(tree) = &input.tree {
        objects.push(tree.object.clone());
    }
    if let Some(worker) = &input.worker {
        objects.push(worker.object.clone());
    }
    if let Some(size) = &settings.data_size {
        objects.push(claim_object(agent, namespace, size));
    }
    let serve = match (&input.tree, &input.worker) {
        (Some(tree), _) => Some(vec![
            "spec".to_owned(),
            "serve".to_owned(),
            tree.root_path.clone(),
        ]),
        (None, Some(worker)) => {
            let mut serve = vec!["worker".to_owned(), "serve".to_owned()];
            for path in &worker.envelope_paths {
                serve.push("--envelope".to_owned());
                serve.push(path.clone());
            }
            serve.push("--work-dir".to_owned());
            serve.push(crate::worker::WORK_DIR.to_owned());
            Some(serve)
        }
        (None, None) => None,
    };
    let command = serve.map(|serve| {
        let mut command = vec!["ahornblatt".to_owned()];
        command.extend(serve);
        command.extend([
            "--addr".to_owned(),
            format!("0.0.0.0:{}", settings.port),
            // `spec serve` reads the users from a flag, a generated service from the variable.
            "--users".to_owned(),
            format!("{}/{}", users::USERS_DIR, users::USERS_KEY),
        ]);
        if let Some(otel) = &settings.otel {
            command.push("--otel".to_owned());
            if otel.content {
                command.push("--otel-content".to_owned());
            }
        }
        if settings.events {
            command.push("--events".to_owned());
        }
        if settings.checkpoints {
            command.push("--runs-dir".to_owned());
            command.push(RUNS_DIR.to_owned());
        }
        command
    });
    let plan = Plan {
        agent,
        namespace,
        settings,
        command,
        env: input.env.clone(),
        mounts: input
            .tree
            .as_ref()
            .map(|tree| tree.mounts.clone())
            .unwrap_or_default(),
        writable: input
            .tree
            .as_ref()
            .map(|tree| tree.writable.clone())
            .unwrap_or_default(),
        has_agent_map: input.tree.is_some() || input.worker.is_some(),
        worker: input.worker.as_ref(),
        identity: input.identity.clone(),
    };
    objects.push(deployment_object(
        &plan,
        &input.config,
        input
            .tree
            .as_ref()
            .map(|tree| &tree.object)
            .or(input.worker.as_ref().map(|worker| &worker.object)),
    ));
    objects.push(service_object(
        agent,
        namespace,
        settings.port,
        settings.mtls_port,
    ));
    if let Some(host) = &settings.host {
        objects.push(ingress_object(agent, namespace, settings, host));
    }
    objects.push(callers::policy_object(
        agent,
        namespace,
        settings.port,
        settings.mtls_port,
        &input.callers.clone().unwrap_or_default(),
    ));
    objects.extend(input.egress_policy.clone());
    objects
}
