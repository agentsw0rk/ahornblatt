//! Where things are: the settings of `ahornblatt-k8-ops` that name places in the cluster and in
//! OpenBao. The CLI parses them from flags (feature `clap`); the studio builds them from its
//! workspace configuration.

use std::path::PathBuf;

/// Name of the OpenBao policy that `ahornblatt-k8-ops openbao token` grants (`openbao setup` makes it).
pub const OPERATOR_POLICY: &str = "ahornblatt-k8-ops";

/// Where things are. The defaults fit a cluster set up as in `examples/spire-openbao/`.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "clap", derive(clap::Args))]
pub struct Settings {
    /// Kubeconfig file (default: `KUBECONFIG`, then `~/.kube/config`).
    #[cfg_attr(feature = "clap", arg(long, global = true, value_name = "FILE"))]
    pub kubeconfig: Option<PathBuf>,
    /// Kubeconfig context to use (default: the current context of the kubeconfig).
    #[cfg_attr(feature = "clap", arg(long, global = true, value_name = "NAME"))]
    pub context: Option<String>,
    /// Namespace of the SPIRE server and agents.
    #[cfg_attr(
        feature = "clap",
        arg(
            long,
            global = true,
            default_value = "spire-system",
            value_name = "NAMESPACE"
        )
    )]
    pub spire_namespace: String,
    /// Namespace of the SPIRE OIDC discovery provider.
    #[cfg_attr(
        feature = "clap",
        arg(
            long,
            global = true,
            default_value = "spire-oidc",
            value_name = "NAMESPACE"
        )
    )]
    pub oidc_namespace: String,
    /// Namespace of OpenBao (for the API service proxy).
    #[cfg_attr(
        feature = "clap",
        arg(
            long,
            global = true,
            default_value = "openbao",
            value_name = "NAMESPACE"
        )
    )]
    pub openbao_namespace: String,
    /// `name:port` of the OpenBao service (for the API service proxy).
    #[cfg_attr(
        feature = "clap",
        arg(
            long,
            global = true,
            default_value = "openbao:8200",
            value_name = "NAME:PORT"
        )
    )]
    pub openbao_service: String,
    /// Reach OpenBao directly at this address instead of through the Kubernetes API.
    #[cfg_attr(feature = "clap", arg(long, global = true, value_name = "URL"))]
    pub openbao_addr: Option<String>,
    /// File with the OpenBao token (default: the environment variable `OPENBAO_TOKEN`).
    #[cfg_attr(feature = "clap", arg(long, global = true, value_name = "FILE"))]
    pub token_file: Option<PathBuf>,
    /// Mount path of the JWT auth method.
    #[cfg_attr(
        feature = "clap",
        arg(long, global = true, default_value = "jwt", value_name = "MOUNT")
    )]
    pub jwt_mount: String,
    /// Mount path of the KV v2 secrets engine.
    #[cfg_attr(
        feature = "clap",
        arg(long, global = true, default_value = "kv", value_name = "MOUNT")
    )]
    pub kv_mount: String,
    /// Audience of the JWT-SVIDs the agents log in with.
    #[cfg_attr(
        feature = "clap",
        arg(
            long,
            global = true,
            default_value = "openbao",
            value_name = "AUDIENCE"
        )
    )]
    pub audience: String,
    /// Address of OpenBao as the agents see it, written into their configuration
    /// (default: `http://<service>.<namespace>.svc:<port>`).
    #[cfg_attr(feature = "clap", arg(long, global = true, value_name = "URL"))]
    pub agent_openbao_address: Option<String>,
}

impl Settings {
    /// `(name, port)` of the OpenBao service.
    pub fn openbao_service_parts(&self) -> (&str, &str) {
        self.openbao_service
            .split_once(':')
            .unwrap_or((&self.openbao_service, "8200"))
    }

    /// What the configuration of agents says about OpenBao.
    pub fn openbao(&self) -> ahornblatt_agent_deploy::config::OpenBaoSettings {
        ahornblatt_agent_deploy::config::OpenBaoSettings {
            address: self.agent_address(),
            audience: self.audience.clone(),
            jwt_mount: self.jwt_mount.clone(),
            kv_mount: self.kv_mount.clone(),
        }
    }

    /// The OpenBao address written into the configuration of agents.
    pub fn agent_address(&self) -> String {
        self.agent_openbao_address.clone().unwrap_or_else(|| {
            let (name, port) = self.openbao_service_parts();
            format!("http://{name}.{}.svc:{port}", self.openbao_namespace)
        })
    }
}

impl Default for Settings {
    /// The defaults of the flags (a cluster set up as in `examples/spire-openbao/`).
    fn default() -> Self {
        Self {
            kubeconfig: None,
            context: None,
            spire_namespace: "spire-system".to_owned(),
            oidc_namespace: "spire-oidc".to_owned(),
            openbao_namespace: "openbao".to_owned(),
            openbao_service: "openbao:8200".to_owned(),
            openbao_addr: None,
            token_file: None,
            jwt_mount: "jwt".to_owned(),
            kv_mount: "kv".to_owned(),
            audience: "openbao".to_owned(),
            agent_openbao_address: None,
        }
    }
}
