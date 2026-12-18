//! The network grant of a tool (ADR-0135): which hosts a sandboxed tool may call through the host
//! import `ahornblatt::http_request`. The type is pure data; the rules live in `ahornblatt-spec`
//! (validation) and `ahornblatt-tools` (policy bound), the enforcement in `ahornblatt-http-guard`.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Network access of a tool (ADR-0135). Without it a tool cannot reach any host.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NetworkGrantSpec {
    /// Hosts the tool may call: an exact host name or IP address, or `*.domain` for all its
    /// subdomains. Private, loopback and link-local addresses are refused unless the host is
    /// listed exactly.
    pub allowed_hosts: Vec<String>,
    /// Allowed HTTP methods (GET, POST, PUT, PATCH, DELETE, HEAD); default: all of them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub methods: Vec<String>,
    /// Headers the host adds to requests to a host: the key is an entry of `allowed_hosts`, the
    /// value maps header names to values, which may contain `${NAME}` and `${basic:USER:PASSWORD}`
    /// placeholders resolved from the environment at start. The tool never sees them; a header of
    /// the same name from the tool is replaced. They are not sent on a redirect to another host.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, BTreeMap<String, String>>,
    /// Workload identity per host (ADR-0141), with the same fields and meaning as
    /// the table of the removed `builtin_tools.fetch.auth`: the key is an entry of `allowed_hosts`; requests to it carry the
    /// agent's SPIFFE SVID (mTLS or a JWT-SVID as `Authorization: Bearer`), which the host attaches
    /// and the tool never sees. Excludes an `Authorization` header for the same host, plain
    /// `http://` and `self_tools.network`; needs the SPIFFE Workload API socket at start.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub auth: BTreeMap<String, crate::AuthSpec>,
    /// Hosts (`host` for any port, or `host:port`) that may be called with plain `http://`;
    /// each must be covered by `allowed_hosts`. Default: HTTPS only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub insecure_http: Vec<String>,
    /// Largest response body in bytes, 1 to 67108864; a longer body is cut and marked as
    /// truncated. Default 1048576.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_response_bytes: Option<u64>,
    /// Time limit per request in milliseconds, 1 to 300000. Default 30000.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_timeout_ms: Option<u64>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::AgentSpec;

    fn parse(extra: serde_json::Value) -> Result<AgentSpec, crate::SpecError> {
        let mut doc = json!({
            "spec_version": 1,
            "name": "t",
            "model": { "provider": "p", "id": "m" },
            "graph": { "nodes": [], "edges": [] }
        });
        doc.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        AgentSpec::parse(&doc.to_string())
    }

    #[test]
    fn a_tool_can_carry_a_network_grant() {
        let spec = parse(json!({ "tools": [{
            "name": "board", "description": "d", "args": {}, "code": "Ok(String::new())",
            "network": {
                "allowed_hosts": ["api.miro.com"],
                "methods": ["GET"],
                "headers": { "api.miro.com": { "Authorization": "Bearer ${MIRO_TOKEN}" } },
                "insecure_http": ["wiki.intra.example:8080"],
                "max_response_bytes": 2097152,
                "request_timeout_ms": 10000
            }
        }] }))
        .unwrap();
        let grant = spec.tools[0].network.as_ref().unwrap();
        assert_eq!(grant.allowed_hosts, ["api.miro.com"]);
        assert_eq!(grant.methods, ["GET"]);
        assert_eq!(grant.insecure_http, ["wiki.intra.example:8080"]);
        assert_eq!(grant.max_response_bytes, Some(2_097_152));
        assert_eq!(grant.request_timeout_ms, Some(10_000));
        assert_eq!(
            grant.headers["api.miro.com"]["Authorization"],
            "Bearer ${MIRO_TOKEN}"
        );
    }

    #[test]
    fn a_grant_can_carry_a_workload_identity_per_host() {
        let spec = parse(json!({ "tools": [{
            "name": "board", "description": "d", "args": {}, "code": "x",
            "network": { "allowed_hosts": ["api.internal"],
                "auth": { "api.internal": { "spiffe": { "trust_domain": "agentswork.de" } } } }
        }] }))
        .unwrap();
        let grant = spec.tools[0].network.as_ref().unwrap();
        assert_eq!(
            grant.auth["api.internal"].spiffe.trust_domain.as_deref(),
            Some("agentswork.de")
        );
        assert!(spec.to_json().contains("\"auth\""));
    }

    #[test]
    fn a_tool_package_entry_can_carry_grants_by_package_tool_name() {
        let spec = parse(json!({ "tool_packages": [{
            "oci": "ghcr.io/acme/miro:1.0",
            "network": { "board": { "allowed_hosts": ["api.miro.com"] } }
        }] }))
        .unwrap();
        let grant = &spec.tool_packages[0].network["board"];
        assert_eq!(grant.allowed_hosts, ["api.miro.com"]);
        let plain =
            parse(json!({ "tool_packages": [{ "oci": "ghcr.io/acme/miro:1.0" }] })).unwrap();
        assert!(!plain.to_json().contains("network"));
    }

    #[test]
    fn the_self_tools_section_can_carry_a_network_grant() {
        let spec =
            parse(json!({ "self_tools": { "network": { "allowed_hosts": ["*.example.com"] } } }))
                .unwrap();
        let grant = spec.self_tools.unwrap().network.unwrap();
        assert_eq!(grant.allowed_hosts, ["*.example.com"]);
        assert!(grant.methods.is_empty());
        assert_eq!(grant.max_response_bytes, None);
    }

    #[test]
    fn an_unknown_field_in_a_grant_is_refused_with_its_pointer() {
        let error = parse(json!({ "tools": [{
            "name": "board", "description": "d", "args": {}, "code": "x",
            "network": { "allowed_hosts": ["a.example"], "allow_all": true }
        }] }))
        .unwrap_err();
        assert!(error.to_string().contains("/tools/0/network"), "{error}");
    }

    #[test]
    fn a_spec_without_a_grant_serialises_without_the_field() {
        let spec = parse(json!({ "tools": [{
            "name": "t", "description": "d", "args": {}, "code": "x"
        }] }))
        .unwrap();
        assert!(!spec.to_json().contains("network"));
    }
}
