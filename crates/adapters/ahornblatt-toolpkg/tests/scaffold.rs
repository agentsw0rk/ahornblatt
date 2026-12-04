//! The scaffold of a tool package folder and the folder check (shared by `ahornblatt-tools` and the
//! studio).

use ahornblatt_test::TestDir;
use ahornblatt_toolpkg::scaffold::{ScaffoldOptions, scaffold, scaffold_with, write_files};
use ahornblatt_toolpkg::validate::check_folder;

#[test]
fn a_scaffolded_folder_validates() {
    let dir = TestDir::new("scaffold-valid");
    let files = scaffold("text-tools", "greet").unwrap();
    write_files(&dir.join("text-tools"), &files).unwrap();
    let manifest = check_folder(&dir.join("text-tools")).unwrap();
    assert_eq!(manifest.name, "text-tools");
    assert_eq!(manifest.tools[0].name, "greet");
}

#[test]
fn bad_names_and_a_folder_that_is_not_empty_are_refused() {
    assert!(
        scaffold("Text Tools", "greet")
            .unwrap_err()
            .contains("package name")
    );
    assert!(
        scaffold("text", "Greet")
            .unwrap_err()
            .contains("snake_case")
    );
    let dir = TestDir::new("scaffold-taken");
    std::fs::write(dir.join("file"), "x").unwrap();
    let files = scaffold("text", "greet").unwrap();
    assert!(write_files(&dir, &files).unwrap_err().contains("not empty"));
}

#[test]
fn a_broken_tool_is_reported_with_its_file() {
    let dir = TestDir::new("scaffold-broken");
    write_files(&dir.join("p"), &scaffold("p", "greet").unwrap()).unwrap();
    std::fs::write(dir.join("p/src/greet.rs"), "unsafe { }\nOk(String::new())").unwrap();
    let errors = check_folder(&dir.join("p")).unwrap_err();
    assert!(errors.iter().any(|e| e.contains("greet.rs")), "{errors:?}");
}

#[test]
fn the_metadata_and_the_workflow_are_the_callers_choice() {
    let options = ScaffoldOptions {
        description: Some("Text \"helpers\"".to_owned()),
        license: Some("MIT".to_owned()),
        authors: vec!["Ada <ada@example.com>".to_owned()],
        without_workflow: true,
    };
    let files = scaffold_with("text", "greet", &options).unwrap();
    assert!(files.iter().all(|(path, _)| !path.starts_with(".github")));
    let dir = TestDir::new("scaffold-options");
    write_files(&dir.join("text"), &files).unwrap();
    let manifest = check_folder(&dir.join("text")).unwrap();
    assert_eq!(manifest.description.as_deref(), Some("Text \"helpers\""));
    assert_eq!(manifest.license.as_deref(), Some("MIT"));
    assert_eq!(manifest.authors, vec!["Ada <ada@example.com>".to_owned()]);
}
