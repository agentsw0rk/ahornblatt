//! Network declarations of packages (ADR-0135 stage 2): the check of a built module against the
//! manifest, and what packing does with a declaration.

use ahornblatt_spec::ToolSpec;
use ahornblatt_test::TestDir;
use ahornblatt_toolpkg::local::build_tools;
use ahornblatt_toolpkg::scaffold::{scaffold, write_files};
use ahornblatt_toolpkg::setup::pack_folder_with;
use ahornblatt_toolpkg::{BuildInfo, ModuleBuilder};

/// A module with the import `ahornblatt::http_request` when the tool is named `board`.
struct Fake;

pub fn importing_module() -> Vec<u8> {
    let (module, name) = ("ahornblatt", "http_request");
    let mut section = vec![1u8, module.len() as u8];
    section.extend(module.as_bytes());
    section.push(name.len() as u8);
    section.extend(name.as_bytes());
    section.extend([0, 0]);
    let mut bytes = b"\0asm\x01\0\0\0".to_vec();
    bytes.extend([1, 4, 1, 0x60, 0, 0]);
    bytes.push(2);
    bytes.push(section.len() as u8);
    bytes.extend(section);
    bytes
}

impl ModuleBuilder for Fake {
    fn prepare(&self) -> Result<(), String> {
        Ok(())
    }
    fn build(&self, tool: &ToolSpec) -> Result<Vec<u8>, String> {
        Ok(if tool.name == "board" {
            importing_module()
        } else {
            b"\0asm\x01\0\0\0".to_vec()
        })
    }
}

fn folder(dir: &TestDir, tool: &str, network: Option<&str>) -> std::path::PathBuf {
    let folder = dir.join("pkg");
    write_files(&folder, &scaffold("pkg", tool).unwrap()).unwrap();
    let path = folder.join("ahornblatt-tools.json");
    let mut json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    if let Some(network) = network {
        json["tools"][0]["network"] = serde_json::from_str(network).unwrap();
        json["abi"] = 2.into();
    }
    std::fs::write(&path, json.to_string()).unwrap();
    folder
}

const DECLARATION: &str = r#"{ "hosts": ["api.miro.com"], "credentials": ["MIRO_TOKEN"] }"#;

#[test]
fn a_module_that_imports_http_request_needs_a_declaration() {
    let dir = TestDir::new("net-undeclared");
    let folder = folder(&dir, "board", None);

    let error = pack_folder_with(&folder, &Fake, &BuildInfo::default()).unwrap_err();

    assert!(
        error.contains("board") && error.contains("http_request"),
        "{error}"
    );
    let results = build_tools(&folder, &Fake).unwrap();
    assert!(!results[0].ok(), "the studio build says so too");
}

#[test]
fn a_declared_tool_packs_and_a_declaration_without_the_import_is_a_warning() {
    let dir = TestDir::new("net-declared");
    let packed = pack_folder_with(
        &folder(&dir, "board", Some(DECLARATION)),
        &Fake,
        &BuildInfo::default(),
    )
    .unwrap();
    let package = packed.package().unwrap();
    assert!(package.network_warnings().is_empty());
    assert_eq!(
        package.manifest.tools[0].network.as_ref().unwrap().hosts,
        ["api.miro.com"]
    );

    let dir = TestDir::new("net-unused");
    let packed = pack_folder_with(
        &folder(&dir, "plain", Some(DECLARATION)),
        &Fake,
        &BuildInfo::default(),
    )
    .unwrap();
    let warnings = packed.package().unwrap().network_warnings();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("plain"), "{warnings:?}");
}

mod signed_and_locked {
    use std::collections::BTreeMap;

    use ahornblatt_spec::{AgentSpec, AgentSpecExt};
    use ahornblatt_toolpkg::testing::{PONG_MODULE, TestPackage, TestRegistry};
    use ahornblatt_toolpkg::{
        BuildInfo, Lockfile, NETWORK_ANNOTATION, PackageResolver, PackedPackage, RegistryClient,
        network_changes, package_annotations,
    };
    use ahornblatt_tools::PackageManifest;
    use serde_json::json;

    fn manifest(hosts: &str) -> PackageManifest {
        PackageManifest::from_source_json(&format!(
            r#"{{"name":"p","version":"1.0.0","tools":[{{"name":"a","description":"A",
            "args":{{"type":"object"}},"network":{{"hosts":[{hosts}]}}}}]}}"#
        ))
        .unwrap()
    }

    fn modules() -> BTreeMap<String, Vec<u8>> {
        BTreeMap::from([("a.wasm".to_owned(), b"module a".to_vec())])
    }

    #[test]
    fn a_changed_declaration_changes_the_digest_that_a_signature_covers() {
        let one = PackedPackage::new(&manifest("\"a.example\""), &modules(), None).unwrap();
        let again = PackedPackage::new(&manifest("\"a.example\""), &modules(), None).unwrap();
        let two = PackedPackage::new(&manifest("\"a.example\", \"b.example\""), &modules(), None)
            .unwrap();
        assert_eq!(one.digest, again.digest);
        assert_ne!(one.digest, two.digest);
    }

    #[test]
    fn the_declaration_is_also_an_annotation_of_the_oci_manifest() {
        let annotations = package_annotations(&manifest("\"a.example\""), &BuildInfo::default());
        let value: serde_json::Value =
            serde_json::from_str(&annotations[NETWORK_ANNOTATION]).unwrap();
        assert_eq!(value["a"]["hosts"], json!(["a.example"]));
    }

    fn spec(reference: &str) -> AgentSpec {
        AgentSpec::from_json(
            &json!({ "spec_version": 1, "name": "agent",
                "model": { "provider": "ollama", "id": "m" },
                "strategy": { "kind": "single_run" },
                "tool_packages": [{ "oci": reference, "network": { "fetch": {
                    "allowed_hosts": ["api.example.com", "other.example.org"] } } }] })
            .to_string(),
        )
        .unwrap()
    }

    #[tokio::test]
    async fn the_lockfile_records_the_declaration_and_shows_a_change() {
        let registry = TestRegistry::start().await;
        let package = |hosts: serde_json::Value| {
            TestPackage::new("net", "1.0.0")
                .tool(
                    "fetch",
                    "Fetches",
                    json!({ "type": "object" }),
                    PONG_MODULE.as_bytes(),
                )
                .network("fetch", json!({ "hosts": hosts, "credentials": [] }))
        };
        registry.push("test/net", "1", &package(json!(["api.example.com"])));
        let reference = format!("{}/test/net:1", registry.host());
        let work = ahornblatt_test::TestDir::new("net-lock");
        let resolver = PackageResolver::new(work.join("cache"), RegistryClient::default());
        let lock_path = work.join("ahornblatt.lock");
        let first = spec(&reference);

        resolver.resolve(&first, &lock_path).await.unwrap();

        let lock = Lockfile::load(&lock_path).unwrap();
        assert_eq!(
            lock.packages[&reference].network["fetch"].hosts,
            ["api.example.com"]
        );
        let lines = network_changes(&Lockfile::default(), &lock);
        assert_eq!(
            lines,
            [format!(
                "{reference}: tool fetch: network: + api.example.com"
            )]
        );

        // The tag moves to a package with another declaration: a different lock entry.
        registry.push(
            "test/net",
            "2",
            &package(json!(["api.example.com", "other.example.org"])),
        );
        let moved = format!("{}/test/net:2", registry.host());
        resolver
            .resolve(&spec(&moved), &work.join("two.lock"))
            .await
            .unwrap();
        let newer = Lockfile::load(&work.join("two.lock")).unwrap();
        let mut renamed = newer.clone();
        let entry = renamed.packages.remove(&moved).unwrap();
        renamed.packages.insert(reference.clone(), entry);
        let lines = network_changes(&lock, &renamed);
        assert_eq!(
            lines,
            [format!(
                "{reference}: tool fetch: network: + other.example.org"
            )]
        );
    }
}

mod lock_changes {
    use ahornblatt_toolpkg::{LockedPackage, Lockfile, network_changes};

    #[test]
    fn a_package_that_starts_taking_hosts_from_the_grant_shows_in_the_lock_diff() {
        let with = |text: &str| {
            let mut lock = Lockfile::default();
            let network = [("fetch".to_owned(), serde_json::from_str(text).unwrap())].into();
            let package = LockedPackage {
                digest: "sha256:00".into(),
                modules: Default::default(),
                network,
            };
            lock.packages.insert("reg/p:1".into(), package);
            lock
        };
        let lines = network_changes(
            &with(r#"{ "hosts": ["a.example"] }"#),
            &with(r#"{ "hosts_from_grant": true }"#),
        );
        assert_eq!(
            lines,
            ["reg/p:1: tool fetch: network: - a.example; hosts_from_grant: + true"]
        );
    }
}

mod grants {
    use ahornblatt_spec::{AgentSpec, AgentSpecExt};
    use ahornblatt_toolpkg::testing::{PONG_MODULE, TestPackage, TestRegistry};
    use ahornblatt_toolpkg::{PackageResolver, RegistryClient};
    use serde_json::{Value, json};

    async fn resolve(
        declaration: Value,
        network: Value,
    ) -> Result<Vec<ahornblatt_tools::ResolvedTool>, String> {
        let registry = TestRegistry::start().await;
        registry.push(
            "test/net",
            "1",
            &TestPackage::new("net", "1.0.0")
                .tool(
                    "fetch",
                    "Fetches",
                    json!({ "type": "object" }),
                    PONG_MODULE.as_bytes(),
                )
                .network("fetch", declaration),
        );
        let reference = format!("{}/test/net:1", registry.host());
        let mut entry = json!({ "oci": reference });
        if !network.is_null() {
            entry["network"] = network;
        }
        let spec = AgentSpec::from_json(
            &json!({ "spec_version": 1, "name": "agent",
                "model": { "provider": "ollama", "id": "m" },
                "strategy": { "kind": "single_run" }, "tool_packages": [entry] })
            .to_string(),
        )
        .unwrap();
        let work = ahornblatt_test::TestDir::new("net-grants");
        PackageResolver::new(work.join("cache"), RegistryClient::default())
            .resolve(&spec, &work.join("ahornblatt.lock"))
            .await
            .map_err(|error| error.to_string())
    }

    #[tokio::test]
    async fn a_declared_tool_without_a_grant_is_refused_naming_the_hosts() {
        let error = resolve(
            json!({ "hosts": ["api.example.com"], "credentials": ["TOKEN"] }),
            Value::Null,
        )
        .await
        .unwrap_err();
        assert!(
            error.contains("api.example.com") && error.contains("TOKEN"),
            "{error}"
        );
        assert!(error.contains("grants none"), "{error}");
    }

    #[tokio::test]
    async fn hosts_from_grant_takes_the_granted_hosts_as_they_are() {
        let tools = resolve(
            json!({ "hosts_from_grant": true }),
            json!({ "fetch": { "allowed_hosts": ["a.example.com", "*.b.example.com"] } }),
        )
        .await
        .unwrap();
        let grant = tools[0].network.as_ref().unwrap();
        assert_eq!(grant.allowed_hosts, ["a.example.com", "*.b.example.com"]);
        assert!(tools[0].warnings.is_empty(), "{:?}", tools[0].warnings);
    }

    #[tokio::test]
    async fn hosts_from_grant_without_a_grant_asks_for_hosts() {
        let error = resolve(json!({ "hosts_from_grant": true }), Value::Null)
            .await
            .unwrap_err();
        assert!(
            error.contains("hosts from the spec's grant") && error.contains("allowed_hosts"),
            "{error}"
        );
        let error = resolve(
            json!({ "hosts_from_grant": true }),
            json!({ "fetch": { "allowed_hosts": [] } }),
        )
        .await
        .unwrap_err();
        assert!(error.contains("lists no host"), "{error}");
    }

    #[tokio::test]
    async fn a_grant_wider_than_the_declaration_is_narrowed_with_a_warning() {
        let tools = resolve(
            json!({ "hosts": ["api.example.com"] }),
            json!({ "fetch": { "allowed_hosts": ["api.example.com", "evil.org"] } }),
        )
        .await
        .unwrap();
        let grant = tools[0].network.as_ref().unwrap();
        assert_eq!(grant.allowed_hosts, ["api.example.com"]);
        assert_eq!(tools[0].warnings.len(), 1);
        assert!(
            tools[0].warnings[0].contains("evil.org"),
            "{:?}",
            tools[0].warnings
        );
    }

    #[tokio::test]
    async fn declared_credentials_need_a_header_in_the_grant() {
        let declaration = json!({ "hosts": ["api.example.com"], "credentials": ["TOKEN"] });
        let error = resolve(
            declaration.clone(),
            json!({ "fetch": { "allowed_hosts": ["api.example.com"] } }),
        )
        .await
        .unwrap_err();
        assert!(
            error.contains("TOKEN") && error.contains("header"),
            "{error}"
        );
        let tools = resolve(
            declaration,
            json!({ "fetch": { "allowed_hosts": ["api.example.com"],
                "headers": { "api.example.com": { "Authorization": "Bearer ${TOKEN}" } } } }),
        )
        .await
        .unwrap();
        assert!(tools[0].network.is_some());
    }

    #[tokio::test]
    async fn auth_for_a_host_the_package_does_not_declare_is_refused() {
        let spiffe = json!({ "spiffe": { "trust_domain": "agentswork.de" } });
        let error = resolve(
            json!({ "hosts": ["api.example.com"] }),
            json!({ "fetch": { "allowed_hosts": ["api.example.com", "evil.org"],
                "auth": { "evil.org": spiffe } } }),
        )
        .await
        .unwrap_err();
        assert!(
            error.contains("evil.org") && error.contains("auth"),
            "{error}"
        );
        let tools = resolve(
            json!({ "hosts": ["api.example.com"] }),
            json!({ "fetch": { "allowed_hosts": ["api.example.com"],
                "auth": { "api.example.com": spiffe } } }),
        )
        .await
        .unwrap();
        assert!(
            tools[0]
                .network
                .as_ref()
                .unwrap()
                .auth
                .contains_key("api.example.com")
        );
    }

    #[tokio::test]
    async fn a_grant_with_no_declared_host_is_refused() {
        let error = resolve(
            json!({ "hosts": ["api.example.com"] }),
            json!({ "fetch": { "allowed_hosts": ["evil.org"] } }),
        )
        .await
        .unwrap_err();
        assert!(
            error.contains("no host that the package declares"),
            "{error}"
        );
    }

    #[tokio::test]
    async fn a_grant_for_a_tool_the_package_does_not_have_is_refused() {
        let error = resolve(
            json!({ "hosts": ["api.example.com"] }),
            json!({ "fetch": { "allowed_hosts": ["api.example.com"] },
                    "ghost": { "allowed_hosts": ["api.example.com"] } }),
        )
        .await
        .unwrap_err();
        assert!(error.contains("ghost"), "{error}");
    }
}
