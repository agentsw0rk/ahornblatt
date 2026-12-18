//! The network declaration of a tool package (ADR-0135) and the import check of its modules.

use ahornblatt_tools::{NetworkDeclaration, imports_http_request};

/// A module with one function import `module.name` of type `() -> ()`.
fn module_importing(module: &str, name: &str) -> Vec<u8> {
    let mut section = vec![1u8, module.len() as u8];
    section.extend(module.as_bytes());
    section.push(name.len() as u8);
    section.extend(name.as_bytes());
    section.extend([0, 0]);
    let mut bytes = b"\0asm\x01\0\0\0".to_vec();
    // type section: one type () -> ()
    bytes.extend([1, 4, 1, 0x60, 0, 0]);
    bytes.push(2);
    bytes.push(section.len() as u8);
    bytes.extend(section);
    bytes
}

#[test]
fn finds_the_http_request_import_of_a_module() {
    assert!(imports_http_request(&module_importing(
        "ahornblatt",
        "http_request"
    )));
    assert!(!imports_http_request(&module_importing(
        "ahornblatt",
        "other"
    )));
    assert!(!imports_http_request(b"\0asm\x01\0\0\0"));
    assert!(!imports_http_request(b"not wasm"));
}

#[test]
fn a_declaration_lists_the_variables_of_its_templates() {
    let declaration: NetworkDeclaration = serde_json::from_str(
        r#"{ "hosts": ["a.example"], "credentials": ["A", "B"],
            "headers": { "a.example": { "Authorization": "Basic ${basic:A:B}" } } }"#,
    )
    .unwrap();
    assert_eq!(declaration.problem(), None);
}

#[test]
fn hosts_from_grant_replaces_the_host_list_and_excludes_it() {
    let parse = |text: &str| serde_json::from_str::<NetworkDeclaration>(text).unwrap();
    let open = parse(r#"{ "hosts_from_grant": true, "methods": ["GET"] }"#);
    assert_eq!(open.problem(), None);
    assert!(open.hosts.is_empty());
    let json = serde_json::to_value(&open).unwrap();
    assert_eq!(json["hosts_from_grant"], true);
    assert!(json.get("hosts").is_none());
    assert!(
        parse(r#"{ "hosts_from_grant": true, "hosts": ["a.example"] }"#)
            .problem()
            .unwrap()
            .contains("exclude")
    );
    assert!(
        parse(r#"{ "hosts_from_grant": true, "headers": { "a.example": {} } }"#)
            .problem()
            .is_some()
    );
    assert!(
        parse(r#"{ "methods": ["GET"] }"#)
            .problem()
            .unwrap()
            .contains("hosts_from_grant")
    );
    let plain = serde_json::to_value(parse(r#"{ "hosts": ["a.example"] }"#)).unwrap();
    assert!(plain.get("hosts_from_grant").is_none());
}

mod narrowing {
    use ahornblatt_spec_model::NetworkGrantSpec;
    use ahornblatt_tools::NetworkDeclaration;
    use serde_json::json;

    fn declaration(value: serde_json::Value) -> NetworkDeclaration {
        serde_json::from_value(value).unwrap()
    }

    fn grant(value: serde_json::Value) -> NetworkGrantSpec {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn a_grant_within_the_declaration_stays_as_it_is() {
        let declared = declaration(json!({ "hosts": ["api.miro.com"], "credentials": ["T"] }));
        let given = grant(
            json!({ "allowed_hosts": ["api.miro.com"], "methods": ["GET"],
            "headers": { "api.miro.com": { "Authorization": "Bearer ${T}" } },
            "max_response_bytes": 1000 }),
        );
        let narrowed = declared.narrow(&given);
        assert_eq!(narrowed.grant, given);
        assert!(narrowed.notes.is_empty());
        assert!(declared.credentials_not_provided(&given).is_empty());
    }

    #[test]
    fn hosts_beyond_the_declaration_are_removed_and_wildcards_cut_down() {
        let declared = declaration(json!({ "hosts": ["api.miro.com", "*.example.com"] }));
        let given = grant(json!({ "allowed_hosts":
            ["api.miro.com", "evil.org", "a.example.com", "*.miro.com", "*.example.com"],
            "headers": { "evil.org": { "X": "1" }, "api.miro.com": { "X": "2" } } }));
        let narrowed = declared.narrow(&given);
        assert_eq!(
            narrowed.grant.allowed_hosts,
            ["api.miro.com", "a.example.com", "*.example.com"]
        );
        assert!(narrowed.grant.headers.contains_key("api.miro.com"));
        assert!(!narrowed.grant.headers.contains_key("evil.org"));
        assert!(
            narrowed.notes.iter().any(|n| n.contains("evil.org")),
            "{:?}",
            narrowed.notes
        );
    }

    #[test]
    fn auth_stays_for_declared_hosts_and_goes_with_removed_ones() {
        let declared = declaration(json!({ "hosts": ["a.example"] }));
        let spiffe = json!({ "spiffe": { "trust_domain": "agentswork.de" } });
        let given = grant(json!({ "allowed_hosts": ["a.example", "evil.org"],
            "auth": { "a.example": spiffe, "evil.org": spiffe } }));
        let narrowed = declared.narrow(&given);
        assert_eq!(
            narrowed.grant.auth.keys().collect::<Vec<_>>(),
            ["a.example"]
        );
        assert!(
            narrowed
                .notes
                .iter()
                .any(|n| n.contains("auth for 'evil.org'")),
            "{:?}",
            narrowed.notes
        );
    }

    #[test]
    fn methods_and_plain_http_are_limited_to_the_declaration() {
        let declared = declaration(json!({ "hosts": ["h.example"], "methods": ["GET"],
            "insecure_http": ["h.example:8080"] }));
        let given = grant(json!({ "allowed_hosts": ["h.example"],
            "methods": ["GET", "DELETE"], "insecure_http": ["h.example:8080", "h.example:9090"] }));
        let narrowed = declared.narrow(&given);
        assert_eq!(narrowed.grant.methods, ["GET"]);
        assert_eq!(narrowed.grant.insecure_http, ["h.example:8080"]);
        assert_eq!(narrowed.notes.len(), 2);
        let open = declaration(json!({ "hosts": ["h.example"], "methods": ["GET", "POST"] }));
        assert_eq!(
            open.narrow(&grant(json!({ "allowed_hosts": ["h.example"] })))
                .grant
                .methods,
            ["GET", "POST"]
        );
    }

    #[test]
    fn hosts_from_grant_keeps_every_granted_host_but_still_limits_methods() {
        let declared = declaration(json!({ "hosts_from_grant": true, "methods": ["GET", "HEAD"] }));
        let spiffe = json!({ "spiffe": { "trust_domain": "agentswork.de" } });
        let given = grant(json!({ "allowed_hosts": ["a.example", "*.b.example"],
            "methods": ["GET", "POST"], "insecure_http": ["a.example:8080"],
            "headers": { "a.example": { "X": "1" } }, "auth": { "*.b.example": spiffe } }));
        let narrowed = declared.narrow(&given);
        assert_eq!(narrowed.grant.allowed_hosts, ["a.example", "*.b.example"]);
        assert_eq!(narrowed.grant.insecure_http, ["a.example:8080"]);
        assert_eq!(narrowed.grant.methods, ["GET"]);
        assert!(narrowed.grant.headers.contains_key("a.example"));
        assert!(narrowed.grant.auth.contains_key("*.b.example"));
        assert_eq!(narrowed.notes.len(), 1, "{:?}", narrowed.notes);
    }

    #[test]
    fn declared_credentials_must_be_used_by_a_header() {
        let declared =
            declaration(json!({ "hosts": ["h.example"], "credentials": ["A", "B", "C"] }));
        let given = grant(json!({ "allowed_hosts": ["h.example"],
            "headers": { "h.example": { "Authorization": "Basic ${basic:A:B}" } } }));
        assert_eq!(declared.credentials_not_provided(&given), ["C"]);
    }
}
