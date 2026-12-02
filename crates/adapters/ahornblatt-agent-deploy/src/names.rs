//! Names the objects of an agent deploy share: labels, ConfigMaps and the variables the pod sets.

use serde_json::{Value, json};

pub const MANAGED_BY: &str = "app.kubernetes.io/managed-by";
pub const MANAGER: &str = "ahornblatt-k8-ops";
pub const AGENT_LABEL: &str = "ahornblatt.io/agent";
/// The ConfigMap with the agent's `ahornblatt.toml`.
pub const CONFIG_MAP: &str = "ahornblatt-config";
pub const CONFIG_KEY: &str = "ahornblatt.toml";
/// The variables the identity service of ADR-0111 is told in.
pub const IDENTITY_URL_VARIABLE: &str = "AHORNBLATT_IDENTITY_URL";
pub const IDENTITY_SPIFFE_ID_VARIABLE: &str = "AHORNBLATT_IDENTITY_SPIFFE_ID";

/// The variable the service reads its token from; `deploy` maps it to the server token.
pub const TOKEN_VARIABLE: &str = "AHORNBLATT_SERVER_TOKEN";
/// Set by `deploy` itself: `--env` may not set them.
pub const RESERVED: &[&str] = &[
    "SPIFFE_ENDPOINT_SOCKET",
    "SPIFFE_FETCH_TIMEOUT",
    "AHORNBLATT_CREDENTIALS",
    "AHORNBLATT_DATA_DIR",
    "AHORNBLATT_CONVERSATIONS_DIR",
    "SERVER_PORT",
    "AHORNBLATT_SPIFFE",
    "AHORNBLATT_SPIFFE_PORT",
    "AHORNBLATT_SPIFFE_USERS",
    "AHORNBLATT_USERS_FILE",
    "AHORNBLATT_SPIFFE_PUBLIC_URL",
    TOKEN_VARIABLE,
];
/// Set by `deploy` itself with `--otel`: then `--env` may not set them.
pub const RESERVED_OTEL: &[&str] = &[
    OTEL_ENDPOINT,
    OTEL_SERVICE_NAME,
    OTEL_SWITCH,
    OTEL_CONTENT_SWITCH,
];
/// The switches of a generated service (ADR-0123); `spec serve` has the flags instead.
pub const OTEL_SWITCH: &str = "AHORNBLATT_OTEL";
pub const OTEL_CONTENT_SWITCH: &str = "AHORNBLATT_OTEL_CONTENT";
pub const OTEL_ENDPOINT: &str = "OTEL_EXPORTER_OTLP_ENDPOINT";
pub const OTEL_SERVICE_NAME: &str = "OTEL_SERVICE_NAME";
/// The switch of a generated service for `--events` (`spec serve` has the flag).
pub const EVENTS_SWITCH: &str = "AHORNBLATT_EVENTS";

/// The labels of the pods (and what the Service and the Deployment select).
pub fn pod_labels(agent: &str) -> Value {
    json!({"app.kubernetes.io/name": "ahornblatt", AGENT_LABEL: agent})
}

/// The labels of every object an agent deploy makes.
pub fn object_labels(agent: &str) -> Value {
    json!({"app.kubernetes.io/name": "ahornblatt", AGENT_LABEL: agent, MANAGED_BY: MANAGER})
}

/// The PersistentVolumeClaim of `--data-size`.
pub fn data_claim(agent: &str) -> String {
    format!("{agent}-data")
}
