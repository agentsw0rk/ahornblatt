//! The rights that ahornblatt-k8-ops needs in the cluster, as one table (resource, API group, verbs,
//! purpose). The doctor asks the API server for exactly these rights, and the studio's
//! ClusterRole ([`crate::studio::cluster_rules`]) is derived from the same table, so the studio in
//! the cluster can do everything its own cluster check asks for.

/// A resource with the verbs that ahornblatt-k8-ops needs on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Right {
    /// The API group; empty for the core group.
    pub group: &'static str,
    pub resource: &'static str,
    pub verbs: &'static [&'static str],
    /// What the right is needed for (shown by the doctor).
    pub why: &'static str,
}

/// What ahornblatt-k8-ops writes; the doctor checks each with a SelfSubjectAccessReview.
pub const REQUIRED_RIGHTS: &[Right] = &[
    Right {
        group: "",
        resource: "namespaces",
        verbs: &["get", "list", "create", "patch", "delete"],
        why: "agent add/remove",
    },
    Right {
        group: "",
        resource: "serviceaccounts",
        verbs: &["get", "create", "patch"],
        why: "agent add",
    },
    Right {
        group: "",
        resource: "configmaps",
        verbs: &["get", "create", "patch"],
        why: "agent add, agent allow/deny, secret set --variable",
    },
    Right {
        group: "networking.k8s.io",
        resource: "networkpolicies",
        verbs: &["get", "create", "patch"],
        why: "agent allow/deny",
    },
    Right {
        group: "",
        resource: "services",
        verbs: &["get", "create", "patch"],
        why: "oidc install",
    },
    Right {
        group: "apps",
        resource: "deployments",
        verbs: &["get", "create", "patch"],
        why: "oidc install",
    },
    Right {
        group: "batch",
        resource: "jobs",
        verbs: &["get", "create", "patch", "delete"],
        why: "agent check",
    },
    Right {
        group: "",
        resource: "pods",
        verbs: &["list"],
        why: "agent check",
    },
    Right {
        group: "",
        resource: "pods/log",
        verbs: &["get"],
        why: "agent check",
    },
    Right {
        group: "spire.spiffe.io",
        resource: "clusterspiffeids",
        verbs: &["get", "list", "create", "patch"],
        why: "agent add, oidc install",
    },
];

/// OpenBao through the API server's service proxy (checked in the OpenBao namespace, and only
/// when no `--openbao-addr` is given).
pub const OPENBAO_PROXY: Right = Right {
    group: "",
    resource: "services/proxy",
    verbs: &["get", "create", "update", "delete"],
    why: "OpenBao through the API server",
};

/// What the doctor reads (no access review, the reads themselves fail without the right): SPIRE's
/// StatefulSet and DaemonSet, the nodes, the CSI driver and the CRD.
pub const DOCTOR_READS: &[Right] = &[
    Right {
        group: "apps",
        resource: "statefulsets",
        verbs: &["get", "list"],
        why: "doctor: SPIRE server",
    },
    Right {
        group: "apps",
        resource: "daemonsets",
        verbs: &["get", "list"],
        why: "doctor: SPIRE agents",
    },
    Right {
        group: "",
        resource: "nodes",
        verbs: &["get", "list"],
        why: "doctor: SPIRE agents on every node",
    },
    Right {
        group: "storage.k8s.io",
        resource: "csidrivers",
        verbs: &["get"],
        why: "doctor: SPIFFE CSI driver",
    },
    Right {
        group: "apiextensions.k8s.io",
        resource: "customresourcedefinitions",
        verbs: &["get"],
        why: "doctor: ClusterSPIFFEID CRD",
    },
];
