//! `doctor` (read-only): first the prerequisites that ahornblatt-k8-ops does not install, then the
//! setup that it does, as a list of [`Check`]s: ok, warn or fail, with the reason and, where one
//! exists, the next step. The CLI prints the list, the studio shows it (ADR-0131).

use std::collections::BTreeMap;

use ahornblatt_agent_deploy::agent_files::AGENT_MAP;
use ahornblatt_agent_deploy::egress;
use ahornblatt_agent_deploy::rights::{OPENBAO_PROXY, REQUIRED_RIGHTS};
use ahornblatt_k8s::{Cluster, kinds};
use ahornblatt_openbao::{jwt_role, kv_read_policy};
use serde_json::Value;

use crate::agent::{self, CLUSTER_SPIFFE_ID, CONFIG_MAP};
use crate::caller_spec;
use crate::callers::{self, CALLERS_MAP, NETWORK_POLICY, PolicyState};
use crate::services::Services;
use crate::settings::{OPERATOR_POLICY, Settings};
use crate::spire::{self, OIDC_NAME, service_host};
use crate::workload;

const NO_SPIRE: &str = "SPIRE is not installed - ahornblatt-k8-ops does not install SPIRE";
const PREREQUISITES: Section = Section::Prerequisites;
const SETUP: Section = Section::Setup;

/// Where a check belongs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    /// What `ahornblatt-k8-ops` does not install: the cluster, SPIRE, OpenBao, the rights.
    Prerequisites,
    /// What `ahornblatt-k8-ops` sets up for all agents: OIDC provider, JWT auth, KV mount, trust domain.
    Setup,
    /// The state of one agent (its checks are named `agent <name>: …`).
    Agent,
}

impl Section {
    pub fn as_str(self) -> &'static str {
        match self {
            Section::Prerequisites => "prerequisites",
            Section::Setup => "setup",
            Section::Agent => "agent",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Ok,
    Warn,
    Fail,
}

impl Level {
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Ok => "ok",
            Level::Warn => "warn",
            Level::Fail => "fail",
        }
    }
}

/// One line of the report.
#[derive(Debug, Clone)]
pub struct Check {
    pub section: Section,
    pub name: String,
    pub level: Level,
    pub message: String,
    /// The next step, where one exists.
    pub fix: Option<String>,
}

#[derive(Default)]
struct Report(Vec<Check>);

impl Report {
    fn add(
        &mut self,
        section: Section,
        name: &str,
        level: Level,
        message: impl Into<String>,
        fix: Option<&str>,
    ) {
        // The checks of one agent are made in the setup, named `agent <name>: …`.
        let section =
            if section == Section::Setup && name.starts_with("agent ") && name.contains(": ") {
                Section::Agent
            } else {
                section
            };
        self.0.push(Check {
            section,
            name: name.to_owned(),
            level,
            message: message.into(),
            fix: fix.map(str::to_owned),
        });
    }

    fn ok(&mut self, section: Section, check: &str, reason: impl Into<String>) {
        self.add(section, check, Level::Ok, reason, None);
    }

    fn warn(&mut self, section: Section, check: &str, reason: impl Into<String>, hint: &str) {
        self.add(section, check, Level::Warn, reason, Some(hint));
    }

    fn fail(&mut self, section: Section, check: &str, reason: impl Into<String>, hint: &str) {
        self.add(section, check, Level::Fail, reason, Some(hint));
    }
}

/// Runs every check; the cluster must be reachable for most of them (a failed first check ends
/// the list). Reads only.
pub async fn collect(services: &Services) -> Vec<Check> {
    let mut report = Report::default();
    if prerequisites(services, &mut report).await {
        setup(services, &mut report).await;
    }
    report.0
}

/// `false` if the cluster cannot be reached at all (the rest cannot be checked).
async fn prerequisites(services: &Services, report: &mut Report) -> bool {
    let cluster = &services.cluster;
    let settings = &services.settings;
    let spire_ns = settings.spire_namespace.as_str();

    let version = match cluster.version().await {
        Ok(version) => {
            report.ok(
                PREREQUISITES,
                "cluster",
                format!("reachable, Kubernetes {version}, {}", cluster.describe()),
            );
            version
        }
        Err(error) => {
            report.fail(
                PREREQUISITES,
                "cluster",
                format!("not reachable: {error}"),
                "check the kubeconfig (--kubeconfig, KUBECONFIG) and the network",
            );
            return false;
        }
    };

    for right in REQUIRED_RIGHTS {
        let mut missing = Vec::new();
        let mut failure = None;
        for verb in right.verbs {
            match cluster.can_i(verb, right.group, right.resource, None).await {
                Ok(true) => {}
                Ok(false) => missing.push(*verb),
                Err(error) => {
                    failure = Some(error.to_string());
                    break;
                }
            }
        }
        let check = format!("rights on {}", right.resource);
        match (failure, missing.is_empty()) {
            (Some(error), _) => report.fail(
                PREREQUISITES,
                &check,
                format!("cannot ask the API server: {error}"),
                "check the kubeconfig's rights to create SelfSubjectAccessReviews",
            ),
            (None, true) => report.ok(
                PREREQUISITES,
                &check,
                format!("{} allowed ({})", right.verbs.join(", "), right.why),
            ),
            (None, false) => report.fail(
                PREREQUISITES,
                &check,
                format!(
                    "not allowed: {} (needed for {})",
                    missing.join(", "),
                    right.why
                ),
                "ask the cluster administrator to grant these rights to the kubeconfig's user",
            ),
        }
    }
    if services.settings.openbao_addr.is_none() {
        let namespace = settings.openbao_namespace.as_str();
        let mut missing = Vec::new();
        for verb in OPENBAO_PROXY.verbs.iter().copied() {
            if !cluster
                .can_i(verb, "", "services/proxy", Some(namespace))
                .await
                .unwrap_or(false)
            {
                missing.push(verb);
            }
        }
        if missing.is_empty() {
            report.ok(PREREQUISITES, "rights on services/proxy", format!("get, create, update, delete allowed in {namespace} (OpenBao through the API server)"));
        } else {
            report.fail(
                PREREQUISITES,
                "rights on services/proxy",
                format!("not allowed in {namespace}: {}", missing.join(", ")),
                "grant these rights, or reach OpenBao directly with --openbao-addr",
            );
        }
    }

    match cluster
        .get(&kinds::STATEFUL_SET, Some(spire_ns), "spire-server")
        .await
    {
        Ok(Some(server)) => {
            let (wanted, ready) = spire::replicas(&server);
            if wanted > 0 && ready == wanted {
                report.ok(
                    PREREQUISITES,
                    "SPIRE server",
                    format!("StatefulSet {spire_ns}/spire-server ready ({ready}/{wanted})"),
                );
            } else {
                report.fail(
                    PREREQUISITES,
                    "SPIRE server",
                    format!("StatefulSet {spire_ns}/spire-server not ready ({ready}/{wanted})"),
                    &format!("look at the pods in {spire_ns}"),
                );
            }
        }
        Ok(None) => report.fail(
            PREREQUISITES,
            "SPIRE server",
            format!("StatefulSet {spire_ns}/spire-server not found"),
            NO_SPIRE,
        ),
        Err(error) => report.fail(
            PREREQUISITES,
            "SPIRE server",
            error.to_string(),
            "check the rights on statefulsets",
        ),
    }

    let nodes = cluster
        .list(&kinds::NODE, None, None)
        .await
        .map(|nodes| nodes.len());
    match cluster
        .get(&kinds::DAEMON_SET, Some(spire_ns), "spire-agent")
        .await
    {
        Ok(Some(agents)) => {
            let (wanted, ready) = spire::replicas(&agents);
            let nodes = nodes.unwrap_or(wanted as usize) as u64;
            if wanted > 0 && wanted == ready && ready == nodes {
                report.ok(
                    PREREQUISITES,
                    "SPIRE agents",
                    format!("DaemonSet {spire_ns}/spire-agent ready on all {nodes} node(s)"),
                );
            } else {
                report.fail(PREREQUISITES, "SPIRE agents", format!("DaemonSet {spire_ns}/spire-agent: {ready} ready of {wanted} wanted, {nodes} node(s)"), "every node needs a ready SPIRE agent: look at the DaemonSet's pods");
            }
        }
        Ok(None) => report.fail(
            PREREQUISITES,
            "SPIRE agents",
            format!("DaemonSet {spire_ns}/spire-agent not found"),
            NO_SPIRE,
        ),
        Err(error) => report.fail(
            PREREQUISITES,
            "SPIRE agents",
            error.to_string(),
            "check the rights on daemonsets",
        ),
    }

    match cluster.get(&kinds::CSI_DRIVER, None, "csi.spiffe.io").await {
        Ok(Some(_)) => report.ok(PREREQUISITES, "SPIFFE CSI driver", "CSIDriver csi.spiffe.io exists"),
        Ok(None) => report.fail(PREREQUISITES, "SPIFFE CSI driver", "CSIDriver csi.spiffe.io not found", "install the SPIFFE CSI driver (pods get the Workload API socket through it); ahornblatt-k8-ops does not install it"),
        Err(error) => report.fail(PREREQUISITES, "SPIFFE CSI driver", error.to_string(), "check the rights on csidrivers"),
    }

    match cluster
        .get(&kinds::CRD, None, "clusterspiffeids.spire.spiffe.io")
        .await
    {
        Ok(Some(_)) => report.ok(
            PREREQUISITES,
            "ClusterSPIFFEID CRD",
            "clusterspiffeids.spire.spiffe.io is installed",
        ),
        Ok(None) => report.fail(
            PREREQUISITES,
            "ClusterSPIFFEID CRD",
            "clusterspiffeids.spire.spiffe.io not found",
            NO_SPIRE,
        ),
        Err(error) => report.fail(
            PREREQUISITES,
            "ClusterSPIFFEID CRD",
            error.to_string(),
            "check the rights on customresourcedefinitions",
        ),
    }

    controller_manager(cluster, spire_ns, report).await;

    openbao_prerequisites(services, report).await;

    let minor = version
        .trim_start_matches('v')
        .split('.')
        .nth(1)
        .and_then(|minor| minor.parse::<u32>().ok());
    match minor {
        Some(minor) if minor >= 25 => report.ok(PREREQUISITES, "Pod Security Admission", format!("built into Kubernetes {version} (since 1.25); `agent check` shows whether pods that break the restricted standard are refused")),
        _ => report.warn(PREREQUISITES, "Pod Security Admission", format!("Kubernetes {version}: cannot tell whether the restricted standard is enforced"), "enable the PodSecurity admission plugin; otherwise the label on the agent namespaces has no effect"),
    }
    true
}

async fn controller_manager(cluster: &Cluster, spire_ns: &str, report: &mut Report) {
    // The Helm chart runs it as a container of the SPIRE server's pod; it can also be a
    // Deployment of its own.
    let deployment = cluster
        .get(
            &kinds::DEPLOYMENT,
            Some(spire_ns),
            "spire-controller-manager",
        )
        .await;
    if let Ok(Some(deployment)) = &deployment {
        let (wanted, ready) = spire::replicas(deployment);
        if wanted > 0 && ready == wanted {
            report.ok(
                PREREQUISITES,
                "spire-controller-manager",
                format!("Deployment {spire_ns}/spire-controller-manager ready"),
            );
        } else {
            report.fail(
                PREREQUISITES,
                "spire-controller-manager",
                format!(
                    "Deployment {spire_ns}/spire-controller-manager not ready ({ready}/{wanted})"
                ),
                &format!("look at its pods in {spire_ns}"),
            );
        }
        return;
    }
    if let Ok(Some(server)) = cluster
        .get(&kinds::STATEFUL_SET, Some(spire_ns), "spire-server")
        .await
    {
        let sidecar = server["spec"]["template"]["spec"]["containers"]
            .as_array()
            .is_some_and(|containers| {
                containers.iter().any(|c| {
                    c["name"]
                        .as_str()
                        .is_some_and(|name| name.contains("controller-manager"))
                })
            });
        let (wanted, ready) = spire::replicas(&server);
        if sidecar && wanted > 0 && ready == wanted {
            report.ok(
                PREREQUISITES,
                "spire-controller-manager",
                "runs as a container of the spire-server pod",
            );
            return;
        }
    }
    report.fail(
        PREREQUISITES,
        "spire-controller-manager",
        "not running (no ready Deployment, no container in the spire-server pod)",
        "SPIRE is not complete - ahornblatt-k8-ops does not install spire-controller-manager",
    );
}

/// What the policies of the OpenBao token say: a root token works but is warned about, the
/// restricted token of `ahornblatt-k8-ops openbao token` is what is recommended. Level, message and
/// the fix (shared with the studio's token check).
pub fn token_policy_check(policies: &[String]) -> (Level, String, Option<String>) {
    if policies.iter().any(|policy| policy == "root") {
        (
            Level::Warn,
            "working with the root token".to_owned(),
            Some("create a restricted one with `ahornblatt-k8-ops openbao token`".to_owned()),
        )
    } else if policies.iter().any(|policy| policy == OPERATOR_POLICY) {
        (
            Level::Ok,
            format!("the token has the policy {OPERATOR_POLICY}"),
            None,
        )
    } else {
        (
            Level::Ok,
            format!("the token has the policies {}", policies.join(", ")),
            None,
        )
    }
}

/// One required capability group: any of the names.
type Group = &'static [&'static str];

async fn openbao_prerequisites(services: &Services, report: &mut Report) {
    let settings = &services.settings;
    let reach_hint = "check --openbao-namespace and --openbao-service, or pass --openbao-addr";
    match services.bao.health().await {
        Ok(health) if health.sealed => report.fail(
            PREREQUISITES,
            "OpenBao",
            "reachable but sealed",
            "unseal OpenBao (`bao operator unseal`)",
        ),
        Ok(health) if !health.initialized => report.fail(
            PREREQUISITES,
            "OpenBao",
            "reachable but not initialized",
            "initialize OpenBao (`bao operator init`); ahornblatt-k8-ops does not install it",
        ),
        Ok(health) => report.ok(
            PREREQUISITES,
            "OpenBao",
            format!(
                "reachable, initialized, unsealed (version {})",
                health.version.as_deref().unwrap_or("unknown")
            ),
        ),
        Err(error) => {
            report.fail(
                PREREQUISITES,
                "OpenBao",
                format!("not reachable: {error}"),
                reach_hint,
            );
            return;
        }
    }
    if !services.has_token {
        report.warn(
            PREREQUISITES,
            "OpenBao token",
            "no token given, the OpenBao checks that need one are skipped",
            "set OPENBAO_TOKEN or pass --token-file",
        );
        return;
    }
    let jwt = settings.jwt_mount.as_str();
    let kv = settings.kv_mount.as_str();
    if let Ok(policies) = services.bao.token_policies().await {
        let (level, message, fix) = token_policy_check(&policies);
        report.add(
            PREREQUISITES,
            "OpenBao token policy",
            level,
            message,
            fix.as_deref(),
        );
    }
    // An invalid token is reported by the capabilities check below.
    let paths: Vec<(String, Vec<Group>)> = vec![
        (
            format!("sys/auth/{jwt}"),
            vec![&["sudo"], &["create", "update"]],
        ),
        (format!("sys/mounts/{kv}"), vec![&["create", "update"]]),
        (
            "sys/policies/acl/agent-doctor".to_owned(),
            vec![&["create", "update"]],
        ),
        (
            format!("auth/{jwt}/role/agent-doctor"),
            vec![&["create", "update"]],
        ),
        (
            format!("{kv}/data/agents/doctor"),
            vec![&["create", "update"]],
        ),
    ];
    let names: Vec<&str> = paths.iter().map(|(path, _)| path.as_str()).collect();
    let capabilities = match services.bao.capabilities_self(&names).await {
        Ok(capabilities) => capabilities,
        Err(error) => {
            report.fail(PREREQUISITES, "OpenBao token", format!("not valid: {error}"), "use a valid token (OPENBAO_TOKEN or --token-file) with the policies the setup needs");
            return;
        }
    };
    let mut lacking = Vec::new();
    for (path, groups) in &paths {
        let have = &capabilities[path];
        let root = have.iter().any(|capability| capability == "root");
        for group in groups {
            if !root
                && !group
                    .iter()
                    .any(|needed| have.iter().any(|capability| capability == needed))
            {
                lacking.push(format!("{path} ({})", group.join(" or ")));
            }
        }
    }
    if lacking.is_empty() {
        report.ok(
            PREREQUISITES,
            "OpenBao token",
            "valid; may configure the auth method, mount, policies, roles and agent secrets",
        );
    } else {
        report.fail(
            PREREQUISITES,
            "OpenBao token",
            format!("valid, but lacks: {}", lacking.join(", ")),
            "use a token whose policies grant these capabilities (an admin token for the setup)",
        );
    }
}

async fn setup(services: &Services, report: &mut Report) {
    let settings = &services.settings;
    let cluster = &services.cluster;
    let install_oidc = "run `ahornblatt-k8-ops oidc install`";
    let run_setup = "run `ahornblatt-k8-ops openbao setup`";
    let oidc_ns = settings.oidc_namespace.as_str();

    match cluster
        .get(&kinds::DEPLOYMENT, Some(oidc_ns), OIDC_NAME)
        .await
    {
        Ok(Some(provider)) => {
            let (wanted, ready) = spire::replicas(&provider);
            if wanted > 0 && ready == wanted {
                report.ok(
                    SETUP,
                    "OIDC discovery provider",
                    format!("Deployment {oidc_ns}/{OIDC_NAME} ready"),
                );
            } else {
                report.fail(SETUP, "OIDC discovery provider", format!("Deployment {oidc_ns}/{OIDC_NAME} not ready ({ready}/{wanted})"), &format!("look at its pods in {oidc_ns}; the pod needs a SPIFFE ID, so {oidc_ns} must not be in ignoreNamespaces of spire-controller-manager"));
            }
        }
        Ok(None) => report.fail(
            SETUP,
            "OIDC discovery provider",
            format!("Deployment {oidc_ns}/{OIDC_NAME} not found"),
            install_oidc,
        ),
        Err(error) => report.fail(
            SETUP,
            "OIDC discovery provider",
            error.to_string(),
            "check the rights on deployments",
        ),
    }
    let keys_path = format!("/api/v1/namespaces/{oidc_ns}/services/http:{OIDC_NAME}:80/proxy/keys");
    match cluster.raw("GET", &keys_path, &[], None).await {
        Ok((200, body)) => {
            let keys = serde_json::from_str::<Value>(&body)
                .ok()
                .and_then(|body| body["keys"].as_array().map(Vec::len))
                .unwrap_or(0);
            if keys > 0 {
                report.ok(
                    SETUP,
                    "OIDC provider keys",
                    format!("{keys} signing key(s) at /keys"),
                );
            } else {
                report.fail(SETUP, "OIDC provider keys", "the provider serves no keys", "the provider has no SPIFFE identity yet: check its ClusterSPIFFEID and the SPIRE agents");
            }
        }
        Ok((status, _)) => report.fail(
            SETUP,
            "OIDC provider keys",
            format!("/keys answers HTTP {status}"),
            install_oidc,
        ),
        Err(error) => report.fail(SETUP, "OIDC provider keys", error.to_string(), install_oidc),
    }
    match cluster
        .get(&kinds::CLUSTER_SPIFFE_ID, None, OIDC_NAME)
        .await
    {
        Ok(Some(_)) => report.ok(
            SETUP,
            "OIDC provider ClusterSPIFFEID",
            format!("{OIDC_NAME} exists"),
        ),
        Ok(None) => report.fail(
            SETUP,
            "OIDC provider ClusterSPIFFEID",
            format!("{OIDC_NAME} not found"),
            install_oidc,
        ),
        Err(error) => report.fail(
            SETUP,
            "OIDC provider ClusterSPIFFEID",
            error.to_string(),
            "check the rights on clusterspiffeids",
        ),
    }

    let agents = match agent::agents(cluster).await {
        Ok(agents) => agents,
        Err(error) => {
            report.fail(SETUP, "agents", error, "check the rights on namespaces");
            Vec::new()
        }
    };
    match cluster
        .get(&kinds::CLUSTER_SPIFFE_ID, None, CLUSTER_SPIFFE_ID)
        .await
    {
        Ok(Some(_)) => report.ok(
            SETUP,
            "agent ClusterSPIFFEID",
            format!("{CLUSTER_SPIFFE_ID} exists"),
        ),
        Ok(None) if agents.is_empty() => report.warn(
            SETUP,
            "agent ClusterSPIFFEID",
            format!("{CLUSTER_SPIFFE_ID} not found; no agent exists yet"),
            "`ahornblatt-k8-ops agent add <name>` creates it",
        ),
        Ok(None) => report.fail(
            SETUP,
            "agent ClusterSPIFFEID",
            format!("{CLUSTER_SPIFFE_ID} not found, but agents exist"),
            "run `ahornblatt-k8-ops agent add <name>` for an agent again",
        ),
        Err(error) => report.fail(
            SETUP,
            "agent ClusterSPIFFEID",
            error.to_string(),
            "check the rights on clusterspiffeids",
        ),
    }

    identity_line(cluster, report, &agents).await;
    pod_logs_line(cluster, report).await;

    // OpenBao side: needs a token.
    let token_hint = "set OPENBAO_TOKEN or pass --token-file";
    let mut bao_ready = services.has_token;
    let jwt = settings.jwt_mount.as_str();
    let kv = settings.kv_mount.as_str();
    if bao_ready {
        let expected = format!("http://{}/keys", service_host(oidc_ns));
        match services.bao.auth_methods().await {
            Ok(methods) if methods.get(jwt).map(String::as_str) == Some("jwt") => {
                match services.bao.jwt_config(jwt).await {
                    Ok(Some(config)) if config["jwks_url"].as_str() == Some(expected.as_str()) => {
                        report.ok(
                            SETUP,
                            "JWT auth method",
                            format!("auth/{jwt}/ trusts {expected}"),
                        )
                    }
                    Ok(config) => {
                        let current = config
                            .as_ref()
                            .and_then(|config| config["jwks_url"].as_str())
                            .unwrap_or("none")
                            .to_owned();
                        report.fail(
                            SETUP,
                            "JWT auth method",
                            format!("auth/{jwt}/ has jwks_url {current}, expected {expected}"),
                            run_setup,
                        );
                    }
                    Err(error) => {
                        report.fail(SETUP, "JWT auth method", error.to_string(), token_hint)
                    }
                }
            }
            Ok(_) => report.fail(
                SETUP,
                "JWT auth method",
                format!("auth/{jwt}/ is not enabled"),
                run_setup,
            ),
            Err(error) => {
                report.fail(SETUP, "JWT auth method", error.to_string(), token_hint);
                bao_ready = false;
            }
        }
        match services.bao.mounts().await {
            Ok(mounts) => match mounts.get(kv) {
                Some((kind, version)) if kind == "kv" && version.as_deref() == Some("2") => {
                    report.ok(SETUP, "KV v2 mount", format!("{kv}/ is a KV v2 mount"))
                }
                Some((kind, _)) => report.fail(
                    SETUP,
                    "KV v2 mount",
                    format!("{kv}/ exists as '{kind}', not as KV v2"),
                    "use another mount with --kv-mount",
                ),
                None => report.fail(
                    SETUP,
                    "KV v2 mount",
                    format!("{kv}/ is not mounted"),
                    run_setup,
                ),
            },
            Err(error) => report.fail(SETUP, "KV v2 mount", error.to_string(), token_hint),
        }
    } else {
        report.warn(
            SETUP,
            "JWT auth method",
            "no token, not checked",
            token_hint,
        );
        report.warn(SETUP, "KV v2 mount", "no token, not checked", token_hint);
    }

    // Trust domain, everywhere it appears.
    let mut domains: Vec<(String, String)> = Vec::new();
    let mut unread = Vec::new();
    for source in spire::trust_domain_sources(cluster, settings).await {
        match source.domain {
            Ok(domain) => domains.push((source.label.to_owned(), domain)),
            Err(error) => unread.push(format!("{}: {error}", source.label)),
        }
    }

    // Per agent.
    let trust_domain = domains
        .first()
        .filter(|(label, _)| label == "SPIRE server")
        .map(|(_, domain)| domain.clone());
    let mut policies_seen = false;
    for (name, namespace) in &agents {
        let fix = format!("run `ahornblatt-k8-ops agent add {name}`");
        let check = |what: &str| format!("agent {name}: {what}");
        match cluster.get(&kinds::NAMESPACE, None, namespace).await {
            Ok(Some(object))
                if object["metadata"]["labels"]["pod-security.kubernetes.io/enforce"]
                    == "restricted" =>
            {
                report.ok(
                    SETUP,
                    &check("namespace"),
                    format!("{namespace}, restricted Pod Security Standard enforced"),
                )
            }
            Ok(Some(_)) => report.fail(
                SETUP,
                &check("namespace"),
                format!("{namespace} does not enforce the restricted Pod Security Standard"),
                &fix,
            ),
            Ok(None) => report.fail(
                SETUP,
                &check("namespace"),
                format!("{namespace} not found"),
                &fix,
            ),
            Err(error) => report.fail(
                SETUP,
                &check("namespace"),
                error.to_string(),
                "check the rights on namespaces",
            ),
        }
        match cluster
            .get(&kinds::SERVICE_ACCOUNT, Some(namespace), name)
            .await
        {
            Ok(Some(_)) => report.ok(
                SETUP,
                &check("service account"),
                format!("{namespace}/{name} exists"),
            ),
            Ok(None) => report.fail(
                SETUP,
                &check("service account"),
                format!("{namespace}/{name} not found"),
                &fix,
            ),
            Err(error) => report.fail(
                SETUP,
                &check("service account"),
                error.to_string(),
                "check the rights on serviceaccounts",
            ),
        }
        match cluster
            .get(&kinds::CONFIG_MAP, Some(namespace), CONFIG_MAP)
            .await
        {
            Ok(Some(_)) => report.ok(
                SETUP,
                &check("ConfigMap"),
                format!("{namespace}/{CONFIG_MAP} exists"),
            ),
            Ok(None) => report.fail(
                SETUP,
                &check("ConfigMap"),
                format!("{namespace}/{CONFIG_MAP} not found"),
                &fix,
            ),
            Err(error) => report.fail(
                SETUP,
                &check("ConfigMap"),
                error.to_string(),
                "check the rights on configmaps",
            ),
        }
        // A deployed agent (ADR-0121); an agent that is not deployed has no line.
        match cluster.get(&kinds::DEPLOYMENT, Some(namespace), name).await {
            Ok(Some(deployment)) => {
                let (ready, image, why) = workload::readiness(&deployment);
                if let Some(tracing) = workload::tracing_of(&deployment) {
                    tracing_line(cluster, report, &check("tracing"), &tracing.endpoint).await;
                }
                if ready {
                    report.ok(
                        SETUP,
                        &check("deployment"),
                        format!("{namespace}/{name} ready, image {image}"),
                    );
                } else {
                    report.fail(
                        SETUP,
                        &check("deployment"),
                        format!("{namespace}/{name} not ready ({why}), image {image}"),
                        &format!(
                            "run `ahornblatt-k8-ops agent status {name}` and `agent logs {name}`"
                        ),
                    );
                }
            }
            Ok(None) => {}
            Err(error) => report.fail(
                SETUP,
                &check("deployment"),
                error.to_string(),
                "check the rights on deployments",
            ),
        }
        policies_seen |= agent_callers(
            cluster,
            settings,
            report,
            (name, namespace),
            &agents,
            trust_domain.as_deref(),
        )
        .await;
        if !bao_ready {
            report.warn(
                SETUP,
                &check("OpenBao role and policy"),
                "no token or OpenBao not readable, not checked",
                token_hint,
            );
            continue;
        }
        let role = agent::role_name(name);
        match services.bao.read_jwt_role(jwt, &role).await {
            Ok(Some(data)) => {
                let subject = data["bound_subject"].as_str().unwrap_or("").to_owned();
                if let Some(domain) = spire::domain_of_id(&subject) {
                    domains.push((format!("OpenBao role {role}"), domain.to_owned()));
                }
                match &trust_domain {
                    Some(domain) => {
                        let expected = jwt_role(&settings.audience, &spire::spiffe_id(domain, namespace, name), &role);
                        let matches = ["role_type", "user_claim", "bound_audiences", "bound_subject", "token_policies"].iter().all(|key| data[*key] == expected[*key]);
                        if matches {
                            report.ok(SETUP, &check("OpenBao role"), format!("{role} is bound to exactly {subject}"));
                        } else {
                            report.fail(SETUP, &check("OpenBao role"), format!("{role} is bound to '{subject}', expected '{}'", expected["bound_subject"].as_str().unwrap_or("")), &fix);
                        }
                    }
                    None => report.warn(SETUP, &check("OpenBao role"), format!("{role} exists (bound to {subject}); the trust domain is unknown, not compared"), "fix the SPIRE server configuration first"),
                }
            }
            Ok(None) => report.fail(
                SETUP,
                &check("OpenBao role"),
                format!("{role} not found"),
                &fix,
            ),
            Err(error) => report.fail(SETUP, &check("OpenBao role"), error.to_string(), token_hint),
        }
        let expected = kv_read_policy(kv, &agent::kv_prefix(name));
        match services.bao.read_policy(&role).await {
            Ok(Some(policy)) if policy.trim() == expected.trim() => report.ok(
                SETUP,
                &check("OpenBao policy"),
                format!("{role} reads only {kv}/data/{}/*", agent::kv_prefix(name)),
            ),
            Ok(Some(_)) => report.fail(
                SETUP,
                &check("OpenBao policy"),
                format!(
                    "{role} differs from the policy limited to {kv}/data/{}/*",
                    agent::kv_prefix(name)
                ),
                &fix,
            ),
            Ok(None) => report.fail(
                SETUP,
                &check("OpenBao policy"),
                format!("{role} not found"),
                &fix,
            ),
            Err(error) => report.fail(
                SETUP,
                &check("OpenBao policy"),
                error.to_string(),
                token_hint,
            ),
        }
    }

    if policies_seen {
        // The API cannot tell: a cluster whose network plugin ignores NetworkPolicies accepts them
        // without a word.
        report.warn(
            SETUP,
            "NetworkPolicy enforcement",
            format!("the API does not say whether the cluster enforces NetworkPolicies, so it is not known that {NETWORK_POLICY} keeps anybody out of the mTLS ports"),
            "measure it: run `ahornblatt-k8-ops doctor --live` (or the live check in ahornblatt studio), or start a pod in a namespace that is not allowed and try an mTLS port (`nc -zv -w 3 <agent>.<namespace>.svc 8443` must time out)",
        );
    }

    // The trust domain: one answer for all places.
    let distinct: BTreeMap<&str, Vec<&str>> =
        domains
            .iter()
            .fold(BTreeMap::new(), |mut map, (label, domain)| {
                map.entry(domain.as_str()).or_default().push(label.as_str());
                map
            });
    match (distinct.len(), trust_domain.is_some()) {
        (_, false) => report.fail(
            SETUP,
            "trust domain",
            unread
                .first()
                .cloned()
                .unwrap_or_else(|| "the SPIRE server's trust domain cannot be read".to_owned()),
            "fix the SPIRE server configuration (ConfigMap spire-server, key server.conf)",
        ),
        (1, true) => {
            let domain = distinct.keys().next().copied().unwrap_or("");
            let places = domains.len();
            if unread.is_empty() {
                report.ok(
                    SETUP,
                    "trust domain",
                    format!("{domain} in all {places} place(s) read"),
                );
            } else {
                report.warn(
                    SETUP,
                    "trust domain",
                    format!(
                        "{domain} in {places} place(s); not read: {}",
                        unread.join("; ")
                    ),
                    "install the missing piece, or ignore if it is not used",
                );
            }
        }
        _ => {
            let listing = distinct
                .iter()
                .map(|(domain, labels)| format!("{domain} ({})", labels.join(", ")))
                .collect::<Vec<_>>()
                .join(" vs ");
            report.fail(SETUP, "trust domain", format!("not the same everywhere: {listing}"), "an interrupted change is finished by running `ahornblatt-k8-ops trust-domain set <the domain you want>` again (plan first, then --apply); otherwise correct the others by hand");
        }
    }

    // The shared role of the example (ADR-0120): every agent could read every agent's secrets.
    if bao_ready && let Ok(Some(_)) = services.bao.read_jwt_role(jwt, "ahornblatt-agents").await {
        report.warn(SETUP, "legacy shared role", format!("auth/{jwt}/role/ahornblatt-agents (from the example) lets its agents read all of {kv}/data/agents/*"), "per-agent roles replace it: remove the role and policy `ahornblatt-agents` once no agent uses them");
    }
}

/// The callers of one agent (ADR-0109 Q7-Q9): the ConfigMap, the NetworkPolicy and, for a deployed
/// agent, its spec's calls to other agents. `true` if the agent has a NetworkPolicy.
async fn agent_callers(
    cluster: &Cluster,
    settings: &Settings,
    report: &mut Report,
    (name, namespace): (&str, &str),
    agents: &[(String, String)],
    trust_domain: Option<&str>,
) -> bool {
    let check = |what: &str| format!("agent {name}: {what}");
    let deployed = matches!(
        cluster.get(&kinds::DEPLOYMENT, Some(namespace), name).await,
        Ok(Some(_))
    );
    let map = check("callers");
    let callers = match callers::read_callers(cluster, namespace).await {
        Err(error) => {
            report.fail(SETUP, &map, error, "correct the file by hand, or delete the ConfigMap and run `ahornblatt-k8-ops agent allow` again");
            return false;
        }
        Ok(None) if !deployed => return false,
        Ok(None) => {
            report.warn(
                SETUP,
                &map,
                format!("{namespace}/{CALLERS_MAP} not found: no caller is mapped, so every caller by SPIFFE ID gets 403"),
                &format!("run `ahornblatt-k8-ops agent deploy {name} --image <image>` (it makes an empty one) or `agent allow {name} --from <agent>`"),
            );
            callers::Callers::new()
        }
        Ok(Some(callers)) => {
            report.ok(
                SETUP,
                &map,
                format!(
                    "{namespace}/{CALLERS_MAP} parses, {} caller(s)",
                    callers.len()
                ),
            );
            callers
        }
    };
    for id in callers.keys() {
        if let Some(dangling) = dangling(id, agents, trust_domain) {
            report.warn(
                SETUP,
                &check("callers"),
                format!("{id} {dangling}"),
                &format!("run `ahornblatt-k8-ops agent deny {name} --from <agent>`, or allow the agent again"),
            );
        }
    }

    let (http, mtls) = callers::ports_of(cluster, namespace, name).await;
    let expected = callers::policy_object(name, namespace, http, mtls, &callers);
    let state = callers::policy_state(cluster, namespace, &expected).await;
    let policy = check("NetworkPolicy");
    let exists = !matches!(state, Ok(PolicyState::Missing));
    match state {
        Ok(PolicyState::Matches) => report.ok(
            SETUP,
            &policy,
            format!(
                "{namespace}/{NETWORK_POLICY} matches the callers (port {mtls} from the namespaces of {} caller(s), port {http} from anywhere)",
                callers.len()
            ),
        ),
        Ok(state) => report.warn(
            SETUP,
            &policy,
            format!(
                "{namespace}/{NETWORK_POLICY} {}: it does not fit the callers, so the mTLS port {mtls} is not limited to them",
                if state == PolicyState::Missing { "not found" } else { "differs" }
            ),
            &format!("run `ahornblatt-k8-ops agent deploy {name} --image <image>`, or `agent allow`/`deny {name} --from <agent>` again"),
        ),
        Err(error) => report.warn(SETUP, &policy, error, "check the rights on networkpolicies"),
    }

    egress_line(cluster, report, name, namespace).await;
    if deployed {
        caller_spec_line(cluster, settings, report, (name, namespace), agents).await;
    }
    exists
}

/// The egress policy of an agent (`agent deploy --egress`), when it has one: which destinations
/// are only restricted by port.
async fn egress_line(cluster: &Cluster, report: &mut Report, name: &str, namespace: &str) {
    let check = format!("agent {name}: egress policy");
    match egress::read(cluster, namespace).await {
        Ok(None) => {}
        Ok(Some(policy)) => {
            let (destinations, port_only, strict) = egress::summary_of(&policy);
            let policy_name = egress::EGRESS_POLICY;
            if port_only.is_empty() {
                report.ok(
                    SETUP,
                    &check,
                    format!(
                        "{namespace}/{policy_name}: {destinations} destinations{}",
                        if strict {
                            ", external names left out (strict)"
                        } else {
                            ""
                        }
                    ),
                );
            } else {
                report.warn(
                    SETUP,
                    &check,
                    format!(
                        "{namespace}/{policy_name}: {destinations} destinations, {} only port-restricted: {}",
                        port_only.len(),
                        port_only.join(", ")
                    ),
                    "NetworkPolicies cannot match names: `agent deploy --egress-strict` leaves such hosts out, or use a policy engine that matches names",
                );
            }
        }
        Err(error) => report.warn(SETUP, &check, error, "check the rights on networkpolicies"),
    }
}

/// Why an entry of the callers does not name an agent of the cluster, if it does not.
fn dangling(id: &str, agents: &[(String, String)], trust_domain: Option<&str>) -> Option<String> {
    let path = id.strip_prefix("spiffe://")?;
    let (domain, path) = path.split_once('/')?;
    let mut parts = path.split('/');
    let (Some("ns"), Some(namespace), Some("sa"), Some(account), None) = (
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
    ) else {
        return None;
    };
    if trust_domain.is_some_and(|current| current != domain) {
        return Some(format!(
            "is in trust domain {domain}, not {}",
            trust_domain.unwrap_or("")
        ));
    }
    (!agents
        .iter()
        .any(|(agent, ns)| agent == account && ns == namespace))
    .then(|| "names an agent that no longer exists (a dangling entry)".to_owned())
}

/// The calls of the deployed agent's spec to other agents of the cluster.
async fn caller_spec_line(
    cluster: &Cluster,
    settings: &Settings,
    report: &mut Report,
    (name, namespace): (&str, &str),
    agents: &[(String, String)],
) {
    let check = format!("agent {name}: caller spec");
    let map = cluster
        .get(&kinds::CONFIG_MAP, Some(namespace), AGENT_MAP)
        .await
        .ok()
        .flatten();
    let Some(map) = map else {
        report.ok(
            SETUP,
            &check,
            "not checked: the agent was deployed from an image without --spec, so its calls are not known here",
        );
        return;
    };
    let specs = caller_spec::spec_documents(
        map["data"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(_, text)| text.as_str()),
    );
    let findings = caller_spec::check(cluster, settings, name, namespace, agents, &specs).await;
    for problem in &findings.problems {
        report.warn(SETUP, &check, &problem.message, &problem.hint);
    }
    if findings.problems.is_empty() {
        report.ok(
            SETUP,
            &check,
            if findings.targets.is_empty() {
                "calls no other agent of the cluster".to_owned()
            } else {
                format!(
                    "calls {}: auth.spiffe, mTLS port and permission fit",
                    findings.targets.join(", ")
                )
            },
        );
    }
}

/// The line of an agent that exports traces: the Service of an endpoint in the cluster
/// (`http://<service>.<namespace>.svc…`) must exist. The collector itself is not contacted.
async fn tracing_line(cluster: &Cluster, report: &mut Report, name: &str, endpoint: &str) {
    let Some((service, namespace)) = workload::collector_service(endpoint) else {
        report.ok(
            SETUP,
            name,
            format!("exports to {endpoint} (not a service of the cluster, not checked)"),
        );
        return;
    };
    match cluster
        .get(&kinds::SERVICE, Some(&namespace), &service)
        .await
    {
        Ok(Some(_)) => report.ok(
            SETUP,
            name,
            format!("exports to {endpoint}, Service {namespace}/{service} exists"),
        ),
        Ok(None) => report.warn(
            SETUP,
            name,
            format!("exports to {endpoint}, but Service {namespace}/{service} not found: the traces are lost"),
            "install the collector or deploy again with `--otel-endpoint <url>`",
        ),
        Err(error) => report.warn(
            SETUP,
            name,
            format!("exports to {endpoint}; Service {namespace}/{service}: {error}"),
            "check the rights on services",
        ),
    }
}

/// Pod logs in Grafana (ADR-0145 D1): a Grafana Alloy DaemonSet (upstream Helm chart, label
/// `app.kubernetes.io/name=alloy`) is optional, so none is fine; one that is not ready is a warning.
async fn pod_logs_line(cluster: &Cluster, report: &mut Report) {
    let check = "pod logs";
    let sets = match cluster.list(&kinds::DAEMON_SET, None, None).await {
        Ok(sets) => sets,
        Err(error) => {
            report.warn(
                SETUP,
                check,
                error.to_string(),
                "check the rights on daemonsets",
            );
            return;
        }
    };
    let alloy: Vec<_> = sets
        .iter()
        .filter(|set| set["metadata"]["labels"]["app.kubernetes.io/name"] == "alloy")
        .collect();
    if alloy.is_empty() {
        report.ok(
            SETUP,
            check,
            "no Alloy DaemonSet found (optional: pod logs in Grafana, user guide \"Logs in Grafana\")",
        );
    }
    for set in alloy {
        let (name, namespace) = (
            set["metadata"]["name"].as_str().unwrap_or("?"),
            set["metadata"]["namespace"].as_str().unwrap_or("?"),
        );
        let wanted = set["status"]["desiredNumberScheduled"]
            .as_u64()
            .unwrap_or(0);
        let ready = set["status"]["numberReady"].as_u64().unwrap_or(0);
        if wanted > 0 && ready == wanted {
            report.ok(
                SETUP,
                check,
                format!("Alloy DaemonSet {namespace}/{name} is running ({ready}/{wanted} ready)"),
            );
        } else {
            report.warn(
                SETUP,
                check,
                format!("Alloy DaemonSet {namespace}/{name}: {ready}/{wanted} ready, logs may be missing"),
                "kubectl -n <namespace> describe daemonset <name>",
            );
        }
    }
}

/// The identity service (ADR-0111): optional, so its absence is fine unless an agent was deployed
/// with `--identity`.
async fn identity_line(cluster: &Cluster, report: &mut Report, agents: &[(String, String)]) {
    let check = "identity service";
    let mut users = Vec::new();
    for (name, namespace) in agents {
        if let Ok(Some(deployment)) = cluster.get(&kinds::DEPLOYMENT, Some(namespace), name).await
            && workload::identity_url_of(&deployment).is_some()
        {
            users.push(name.clone());
        }
    }
    match workload::identity_readiness(cluster).await {
        Ok(Some((true, image, _))) => report.ok(
            SETUP,
            check,
            format!(
                "installed in namespace {}, ready, image {image}",
                workload::IDENTITY_NAMESPACE
            ),
        ),
        Ok(Some((false, image, why))) => report.fail(
            SETUP,
            check,
            format!(
                "installed in namespace {}, not ready ({why}), image {image}",
                workload::IDENTITY_NAMESPACE
            ),
            "run `ahornblatt-k8-ops identity status`",
        ),
        Ok(None) if users.is_empty() => report.ok(
            SETUP,
            check,
            "not installed (needed only for acting on behalf of people, ADR-0111)",
        ),
        Ok(None) => report.fail(
            SETUP,
            check,
            format!(
                "not installed, but deployed with --identity: {}",
                users.join(", ")
            ),
            "run `ahornblatt-k8-ops identity install`",
        ),
        Err(error) => report.fail(SETUP, check, error, "check the rights on deployments"),
    }
}
