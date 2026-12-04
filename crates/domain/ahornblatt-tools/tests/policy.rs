//! Policy for tool packages (ADR-0107 stage 4): parsing and allowlists.

use ahornblatt_tools::{PolicyError, ToolPolicy};

fn parse(body: &str) -> Result<ToolPolicy, PolicyError> {
    ToolPolicy::parse(&format!("[tool_packages]\n{body}"))
}

#[test]
fn an_empty_file_allows_everything_and_requires_nothing() {
    let policy = ToolPolicy::parse("").unwrap();
    assert!(policy.check_oci("ghcr.io", "anyone/tool").is_ok());
    assert!(policy.check_git("https://example.org/a/b.git").is_ok());
    assert!(!policy.require_signatures);
}

#[test]
fn parses_every_setting() {
    let policy = parse(
        r#"
allowed_registries = ["ghcr.io/acme", "localhost:5000"]
allowed_git_hosts = ["github.com/acme"]
require_signatures = true
oci_keys = ["keys/acme.pub"]
git_allowed_signers = "keys/allowed_signers"
"#,
    )
    .unwrap();
    assert_eq!(
        policy.allowed_registries,
        Some(vec!["ghcr.io/acme".into(), "localhost:5000".into()])
    );
    assert_eq!(
        policy.allowed_git_hosts,
        Some(vec!["github.com/acme".into()])
    );
    assert!(policy.require_signatures);
    assert_eq!(policy.oci_keys, vec!["keys/acme.pub"]);
    assert_eq!(
        policy.git_allowed_signers.as_deref(),
        Some("keys/allowed_signers")
    );
}

#[test]
fn registries_match_a_registry_or_a_prefix_at_segment_boundaries() {
    let policy = parse(r#"allowed_registries = ["ghcr.io/acme", "localhost:5000"]"#).unwrap();
    assert!(policy.check_oci("ghcr.io", "acme/tools/add").is_ok());
    assert!(policy.check_oci("ghcr.io", "acme").is_ok());
    assert!(policy.check_oci("localhost:5000", "any/repo").is_ok());
    let error = policy
        .check_oci("ghcr.io", "acmex/tools")
        .unwrap_err()
        .to_string();
    assert!(error.contains("ghcr.io/acmex/tools"), "{error}");
    assert!(error.contains("allowed_registries"), "{error}");
    assert!(policy.check_oci("localhost:50001", "a").is_err());
    assert!(policy.check_oci("docker.io", "acme/x").is_err());
}

#[test]
fn a_missing_list_allows_any_and_an_empty_list_allows_none() {
    let any = parse("require_signatures = false").unwrap();
    assert!(any.check_oci("ghcr.io", "a/b").is_ok());
    let none = parse("allowed_registries = []\nallowed_git_hosts = []").unwrap();
    assert!(none.check_oci("ghcr.io", "a/b").is_err());
    assert!(none.check_git("https://github.com/a/b").is_err());
}

#[test]
fn git_hosts_match_host_and_path_prefixes_ignoring_scheme_and_dot_git() {
    let policy = parse(r#"allowed_git_hosts = ["github.com/acme", "git.internal"]"#).unwrap();
    assert!(
        policy
            .check_git("https://github.com/acme/tools.git")
            .is_ok()
    );
    assert!(policy.check_git("https://GitHub.com/acme/tools").is_ok());
    assert!(policy.check_git("https://git.internal/x/y.git").is_ok());
    assert!(
        policy
            .check_git("https://github.com/acmex/tools.git")
            .is_err()
    );
    assert!(
        policy
            .check_git("https://github.com/other/tools.git")
            .is_err()
    );
    assert!(
        policy
            .check_git("https://git.internal.evil.org/x.git")
            .is_err()
    );
}

#[test]
fn unknown_keys_are_an_error() {
    assert!(matches!(
        parse("allow_registries = []"),
        Err(PolicyError::Invalid(_))
    ));
    assert!(matches!(
        ToolPolicy::parse("[other]\na = 1"),
        Err(PolicyError::Invalid(_))
    ));
}

#[test]
fn require_signatures_without_a_key_is_an_error() {
    assert_eq!(parse("require_signatures = true"), Err(PolicyError::NoKeys));
    assert!(parse("require_signatures = true\noci_keys = [\"a.pub\"]").is_ok());
    assert!(parse("require_signatures = true\ngit_allowed_signers = \"s\"").is_ok());
}

#[test]
fn a_credentials_table_next_to_the_policy_is_not_an_error() {
    let policy = ToolPolicy::parse(
        "[tool_packages]\nrequire_signatures = false\n[credentials.variables]\nGIT_TOKEN = \"file:x\"\n",
    )
    .unwrap();
    assert!(!policy.require_signatures);
}

#[test]
fn a_harness_table_next_to_the_policy_is_not_an_error() {
    let policy = ToolPolicy::parse(
        "[harness]\nregistry = \"r.example\"\n[tool_packages]\nrequire_signatures = false\n",
    )
    .unwrap();
    assert!(!policy.require_signatures);
}

// --- network bound (ADR-0135) ---

use ahornblatt_tools::NetworkRequest;

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn violations(policy: &ToolPolicy, hosts: &[&str]) -> Vec<(String, String)> {
    let hosts = strings(hosts);
    policy
        .check_network(
            "/tools/3/network",
            &NetworkRequest {
                allowed_hosts: &hosts,
                ..NetworkRequest::default()
            },
        )
        .into_iter()
        .map(|(pointer, violation)| (pointer, violation.to_string()))
        .collect()
}

#[test]
fn the_network_keys_are_parsed() {
    let policy = parse(
        r#"
allowed_network_hosts = ["api.miro.com", "*.intra.example"]
allow_insecure_http = false
max_network_response_bytes = 4194304
max_network_request_timeout_ms = 60000
"#,
    )
    .unwrap();
    assert_eq!(
        policy.allowed_network_hosts,
        Some(strings(&["api.miro.com", "*.intra.example"]))
    );
    assert_eq!(policy.allow_insecure_http, Some(false));
    assert_eq!(policy.max_network_response_bytes, Some(4_194_304));
    assert_eq!(policy.max_network_request_timeout_ms, Some(60_000));
}

#[test]
fn without_network_keys_every_grant_within_the_default_limits_is_allowed() {
    let policy = ToolPolicy::parse("").unwrap();
    assert_eq!(
        violations(&policy, &["anything.example", "*.example.com"]),
        []
    );
}

#[test]
fn a_host_must_be_covered_by_an_entry_of_the_list() {
    let policy = parse(r#"allowed_network_hosts = ["api.miro.com", "*.intra.example"]"#).unwrap();
    assert_eq!(
        violations(
            &policy,
            &[
                "api.miro.com",
                "wiki.intra.example",
                "*.a.intra.example",
                "x.a.intra.example"
            ]
        ),
        []
    );
    let found = violations(
        &policy,
        &[
            "other.com",
            "*.intra.example.evil.com",
            "intra.example",
            "*.miro.com",
        ],
    );
    let pointers: Vec<&str> = found.iter().map(|(p, _)| p.as_str()).collect();
    assert_eq!(
        pointers,
        [
            "/tools/3/network/allowed_hosts/0",
            "/tools/3/network/allowed_hosts/1",
            "/tools/3/network/allowed_hosts/2",
            "/tools/3/network/allowed_hosts/3"
        ]
    );
    assert_eq!(
        found[0].1,
        "'other.com' is not allowed by the tool policy: allowed_network_hosts lists 'api.miro.com', '*.intra.example'"
    );
}

#[test]
fn a_wildcard_grant_needs_the_same_wildcard_in_the_list() {
    let policy = parse(r#"allowed_network_hosts = ["api.miro.com", "*.example.com"]"#).unwrap();
    assert_eq!(violations(&policy, &["*.example.com"]), []);
    assert_eq!(violations(&policy, &["*.miro.com"]).len(), 1);
}

#[test]
fn an_empty_host_list_allows_no_network_at_all() {
    let policy = parse("allowed_network_hosts = []").unwrap();
    let found = violations(&policy, &["a.example"]);
    assert_eq!(found.len(), 1);
    assert!(found[0].1.contains("lists nothing"), "{}", found[0].1);
}

fn check(policy: &ToolPolicy, request: NetworkRequest) -> Vec<(String, String)> {
    policy
        .check_network("/self_tools/network", &request)
        .into_iter()
        .map(|(pointer, violation)| (pointer, violation.to_string()))
        .collect()
}

#[test]
fn plain_http_can_be_forbidden() {
    let hosts = strings(&["a.example"]);
    let insecure = strings(&["a.example:8080"]);
    let request = || NetworkRequest {
        allowed_hosts: &hosts,
        insecure_http: &insecure,
        ..NetworkRequest::default()
    };
    assert_eq!(check(&ToolPolicy::parse("").unwrap(), request()), []);
    assert_eq!(
        check(&parse("allow_insecure_http = false").unwrap(), request()),
        [(
            "/self_tools/network/insecure_http/0".to_owned(),
            "plain http is forbidden by the tool policy (allow_insecure_http = false)".to_owned()
        )]
    );
}

#[test]
fn the_limits_are_bounded_by_the_policy_or_the_defaults() {
    let hosts = strings(&["a.example"]);
    let request = |bytes, millis| NetworkRequest {
        allowed_hosts: &hosts,
        max_response_bytes: bytes,
        request_timeout_ms: millis,
        ..NetworkRequest::default()
    };
    let policy = parse(
        "max_network_response_bytes = 4194304
max_network_request_timeout_ms = 60000",
    )
    .unwrap();
    assert_eq!(check(&policy, request(Some(4_194_304), Some(60_000))), []);
    assert_eq!(
        check(&policy, request(Some(8_388_608), Some(60_001))),
        [
            (
                "/self_tools/network/max_response_bytes".to_owned(),
                "8388608 is above the tool policy's max_network_response_bytes (4194304)"
                    .to_owned()
            ),
            (
                "/self_tools/network/request_timeout_ms".to_owned(),
                "60001 is above the tool policy's max_network_request_timeout_ms (60000)"
                    .to_owned()
            )
        ]
    );
    // Unset keys: 16 MiB and 120 s.
    let open = ToolPolicy::parse("").unwrap();
    assert_eq!(check(&open, request(Some(16_777_216), Some(120_000))), []);
    assert_eq!(check(&open, request(Some(16_777_217), None)).len(), 1);
}
