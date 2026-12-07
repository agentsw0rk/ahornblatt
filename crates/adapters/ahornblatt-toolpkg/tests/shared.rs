//! Shared code of a package (ADR-0141): `src/shared.rs` reaches every tool's build, is packed with
//! the sources and is checked by the folder check. A recording builder stands in for the toolchain.

use std::sync::Mutex;

use ahornblatt_spec::ToolSpec;
use ahornblatt_test::TestDir;
use ahornblatt_toolpkg::scaffold::{scaffold, write_files};
use ahornblatt_toolpkg::setup::pack_folder_with;
use ahornblatt_toolpkg::{BuildInfo, ModuleBuilder, validate};

#[derive(Default)]
struct Recording {
    shared: Mutex<Vec<Option<String>>>,
}

impl ModuleBuilder for Recording {
    fn prepare(&self) -> Result<(), String> {
        Ok(())
    }
    fn build(&self, tool: &ToolSpec) -> Result<Vec<u8>, String> {
        Ok(format!("module {}", tool.name).into_bytes())
    }
    fn build_shared(&self, tool: &ToolSpec, shared: Option<&str>) -> Result<Vec<u8>, String> {
        self.shared.lock().unwrap().push(shared.map(str::to_owned));
        self.build(tool)
    }
}

fn package(dir: &TestDir) -> std::path::PathBuf {
    let folder = dir.join("pkg");
    write_files(&folder, &scaffold("pkg", "first").unwrap()).unwrap();
    folder
}

#[test]
fn the_shared_code_reaches_the_build_and_the_source_layer() {
    let dir = TestDir::new("shared-pack");
    let folder = package(&dir);
    std::fs::write(folder.join("src/shared.rs"), "fn helper() {}").unwrap();
    let builder = Recording::default();

    let packed = pack_folder_with(&folder, &builder, &BuildInfo::default()).unwrap();

    assert_eq!(
        *builder.shared.lock().unwrap(),
        [Some("fn helper() {}".to_owned())]
    );
    let source = packed.package().unwrap().source.unwrap();
    assert!(
        source.windows(14).any(|w| w == b"fn helper() {}"),
        "shared.rs is part of the packed sources"
    );
}

#[test]
fn without_shared_code_nothing_changes() {
    let dir = TestDir::new("shared-none");
    let folder = package(&dir);
    let builder = Recording::default();
    pack_folder_with(&folder, &builder, &BuildInfo::default()).unwrap();
    assert_eq!(*builder.shared.lock().unwrap(), [None]);
}

#[test]
fn the_folder_check_applies_the_source_checks_to_the_shared_code() {
    let dir = TestDir::new("shared-check");
    let folder = package(&dir);
    std::fs::write(folder.join("src/shared.rs"), "mod evil {}").unwrap();
    let errors = validate::check_folder(&folder).unwrap_err();
    assert!(errors.iter().any(|e| e.contains("shared.rs")), "{errors:?}");
}

#[test]
fn a_tool_cannot_be_called_shared() {
    let dir = TestDir::new("shared-name");
    let folder = package(&dir);
    let manifest = std::fs::read_to_string(folder.join("ahornblatt-tools.json")).unwrap();
    std::fs::write(
        folder.join("ahornblatt-tools.json"),
        manifest.replace("\"first\"", "\"shared\""),
    )
    .unwrap();
    std::fs::rename(folder.join("src/first.rs"), folder.join("src/shared.rs")).unwrap();
    let errors = validate::check_folder(&folder).unwrap_err();
    assert!(errors.iter().any(|e| e.contains("'shared'")), "{errors:?}");
}
