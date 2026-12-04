//! Building the tools of a package folder one by one, and packing it with any module builder
//! (the studio's *Build & Test* and *Publish*). A fake builder stands in for the toolchain.

use ahornblatt_git::Checkout;
use ahornblatt_spec::ToolSpec;
use ahornblatt_test::TestDir;
use ahornblatt_toolpkg::local::build_tools;
use ahornblatt_toolpkg::scaffold::{scaffold, write_files};
use ahornblatt_toolpkg::setup::pack_folder_with;
use ahornblatt_toolpkg::{
    BuildInfo, ModuleBuilder, REVISION_ANNOTATION, SOURCE_ANNOTATION, ToolDiagnostic,
};

/// Fails the tools named in `failing` with a message at line 2.
struct Fake {
    failing: Vec<&'static str>,
}

impl ModuleBuilder for Fake {
    fn prepare(&self) -> Result<(), String> {
        Ok(())
    }
    fn build(&self, tool: &ToolSpec) -> Result<Vec<u8>, String> {
        if self.failing.contains(&tool.name.as_str()) {
            Err("plain failure".to_owned())
        } else {
            Ok(format!("module {}", tool.name).into_bytes())
        }
    }
    fn build_diagnosed(&self, tool: &ToolSpec) -> Result<Vec<u8>, Vec<ToolDiagnostic>> {
        if self.failing.contains(&tool.name.as_str()) {
            Err(vec![ToolDiagnostic {
                message: "expected `;`".to_owned(),
                line: Some(2),
                column: Some(5),
            }])
        } else {
            self.build(tool).map_err(|_| unreachable!())
        }
    }
}

fn package(dir: &TestDir) -> std::path::PathBuf {
    let folder = dir.join("pkg");
    write_files(&folder, &scaffold("pkg", "first").unwrap()).unwrap();
    // A second tool.
    let manifest = std::fs::read_to_string(folder.join("ahornblatt-tools.json")).unwrap();
    let mut json: serde_json::Value = serde_json::from_str(&manifest).unwrap();
    let mut second = json["tools"][0].clone();
    second["name"] = "second".into();
    json["tools"].as_array_mut().unwrap().push(second);
    std::fs::write(folder.join("ahornblatt-tools.json"), json.to_string()).unwrap();
    std::fs::write(folder.join("src/second.rs"), "Ok(String::new())").unwrap();
    folder
}

#[test]
fn every_tool_is_built_and_a_failing_one_does_not_hide_the_others() {
    let dir = TestDir::new("local-build");
    let folder = package(&dir);

    let results = build_tools(
        &folder,
        &Fake {
            failing: vec!["second"],
        },
    )
    .unwrap();

    assert_eq!(results.len(), 2);
    assert!(results[0].ok() && results[0].module_size.is_some());
    assert_eq!(results[1].name, "second");
    assert_eq!(results[1].errors[0].line, Some(2));
}

#[test]
fn a_folder_that_does_not_validate_stops_before_any_build() {
    let dir = TestDir::new("local-invalid");
    let folder = package(&dir);
    std::fs::remove_file(folder.join("src/second.rs")).unwrap();

    let problems = build_tools(&folder, &Fake { failing: vec![] }).unwrap_err();

    assert!(
        problems.iter().any(|p| p.contains("second.rs")),
        "{problems:?}"
    );
}

#[test]
fn packing_names_the_checkout_the_caller_gives() {
    let dir = TestDir::new("local-pack");
    let folder = package(&dir);
    let info = BuildInfo {
        created: 1_700_000_000,
        rustc: None,
        checkout: Some(Checkout {
            remote: Some("https://github.com/acme/project.git".to_owned()),
            commit: "a".repeat(40),
        }),
    };

    let packed = pack_folder_with(&folder, &Fake { failing: vec![] }, &info).unwrap();

    let package = packed.package().unwrap();
    assert_eq!(
        package.annotations[SOURCE_ANNOTATION],
        "https://github.com/acme/project.git"
    );
    assert_eq!(package.annotations[REVISION_ANNOTATION], "a".repeat(40));
}
