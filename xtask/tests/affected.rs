//! Selection of the packages a change affects (ADR-0108 stage 1).

use xtask::affected::{Member, Selection, changed_paths, members_from_metadata, select};

fn member(name: &str, dir: &str, deps: &[&str]) -> Member {
    Member {
        name: name.into(),
        dir: dir.into(),
        dependencies: deps.iter().map(|dep| (*dep).into()).collect(),
    }
}

fn paths(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).into()).collect()
}

/// `prompt` <- `llm` <- `cli`, plus an unrelated `rag`.
fn workspace() -> Vec<Member> {
    vec![
        member("ahornblatt-prompt", "crates/domain/ahornblatt-prompt", &[]),
        member(
            "ahornblatt-llm",
            "crates/domain/ahornblatt-llm",
            &["ahornblatt-prompt"],
        ),
        member(
            "ahornblatt-cli",
            "crates/apps/ahornblatt-cli",
            &["ahornblatt-llm"],
        ),
        member("ahornblatt-rag", "crates/domain/ahornblatt-rag", &[]),
    ]
}

fn names(selection: &Selection) -> Vec<&str> {
    match selection {
        Selection::Packages(packages) => packages.keys().map(String::as_str).collect(),
        Selection::All(_) => panic!("expected packages, got {selection:?}"),
    }
}

#[test]
fn a_changed_file_selects_the_package_that_contains_it() {
    let selection = select(
        &workspace(),
        &paths(&["crates/domain/ahornblatt-rag/src/lib.rs"]),
    );

    assert_eq!(names(&selection), ["ahornblatt-rag"]);
}

#[test]
fn packages_that_depend_on_a_changed_package_are_selected_with_the_reason() {
    let selection = select(
        &workspace(),
        &paths(&["crates/domain/ahornblatt-prompt/src/lib.rs"]),
    );

    assert_eq!(
        names(&selection),
        ["ahornblatt-cli", "ahornblatt-llm", "ahornblatt-prompt"]
    );
    let Selection::Packages(packages) = selection else {
        unreachable!()
    };
    assert_eq!(
        packages["ahornblatt-prompt"],
        "changed: crates/domain/ahornblatt-prompt/src/lib.rs"
    );
    assert_eq!(packages["ahornblatt-llm"], "depends on ahornblatt-prompt");
    assert_eq!(packages["ahornblatt-cli"], "depends on ahornblatt-llm");
}

#[test]
fn dev_dependencies_count_as_dependencies() {
    // The member list does not distinguish kinds: a dev-dependency is a dependency too.
    let mut members = workspace();
    members[3] = member(
        "ahornblatt-rag",
        "crates/domain/ahornblatt-rag",
        &["ahornblatt-prompt"],
    );

    let selection = select(
        &members,
        &paths(&["crates/domain/ahornblatt-prompt/Cargo.toml"]),
    );

    assert!(names(&selection).contains(&"ahornblatt-rag"));
}

#[test]
fn root_files_select_every_package() {
    for file in [
        "Cargo.toml",
        "Cargo.lock",
        ".cargo/config.toml",
        "rust-toolchain.toml",
        "xtask/src/main.rs",
    ] {
        let selection = select(&workspace(), &paths(&[file]));

        assert_eq!(
            selection,
            Selection::All(format!("changed: {file}")),
            "{file}"
        );
    }
}

#[test]
fn doc_examples_select_the_host_package() {
    let mut members = workspace();
    members.push(member(
        "ahornblatt-host",
        "crates/apps/ahornblatt-host",
        &[],
    ));

    for file in [
        "docs/user-guide/examples/01-hello.json",
        "docs/handbuch/beispiele/01-hallo.json",
    ] {
        let selection = select(&members, &paths(&[file]));

        assert_eq!(names(&selection), ["ahornblatt-host"], "{file}");
    }
}

#[test]
fn example_specs_select_the_packages_whose_tests_read_them() {
    let members = [
        member("ahornblatt-spec", "crates/domain/ahornblatt-spec", &[]),
        member("ahornblatt-rag", "crates/domain/ahornblatt-rag", &[]),
        member(
            "ahornblatt-interpreter",
            "crates/domain/ahornblatt-interpreter",
            &["ahornblatt-spec"],
        ),
    ];

    let selection = select(&members, &paths(&["examples/specs/calculator.json"]));

    assert_eq!(
        names(&selection),
        ["ahornblatt-interpreter", "ahornblatt-spec"]
    );
}

#[test]
fn the_studio_openapi_description_selects_the_studio() {
    let mut members = workspace();
    members.push(member(
        "ahornblatt-studio",
        "crates/apps/ahornblatt-studio",
        &[],
    ));

    let selection = select(&members, &paths(&["studio/web/lib/api/openapi.json"]));

    assert_eq!(names(&selection), ["ahornblatt-studio"]);
}

#[test]
fn other_documents_select_no_package() {
    let selection = select(&workspace(), &paths(&["docs/adr/0108-x.md", "README.md"]));

    assert_eq!(selection, Selection::Packages(Default::default()));
}

#[test]
fn changed_paths_combine_git_diff_and_status_without_duplicates() {
    let diff = "crates/a/src/lib.rs\ndocs/x.md\n";
    let status = " M crates/a/src/lib.rs\nA  new.rs\n?? untracked.txt\nR  old.rs -> renamed.rs\n D gone.rs\n?? \"with space.md\"\n";

    assert_eq!(
        changed_paths(diff, status),
        [
            "crates/a/src/lib.rs",
            "docs/x.md",
            "gone.rs",
            "new.rs",
            "old.rs",
            "renamed.rs",
            "untracked.txt",
            "with space.md",
        ]
    );
}

#[test]
fn members_come_from_cargo_metadata_with_workspace_dependencies_only() {
    let metadata = serde_json::json!({
        "workspace_root": "/w",
        "packages": [
            {
                "name": "ahornblatt-llm",
                "manifest_path": "/w/crates/domain/ahornblatt-llm/Cargo.toml",
                "dependencies": [
                    { "name": "ahornblatt-prompt", "kind": null },
                    { "name": "ahornblatt-test", "kind": "dev" },
                    { "name": "serde", "kind": null }
                ]
            },
            {
                "name": "ahornblatt-prompt",
                "manifest_path": "/w/crates/domain/ahornblatt-prompt/Cargo.toml",
                "dependencies": []
            },
            {
                "name": "ahornblatt-test",
                "manifest_path": "/w/crates/support/ahornblatt-test/Cargo.toml",
                "dependencies": []
            }
        ]
    });

    let members = members_from_metadata(&metadata);

    assert_eq!(
        members[0],
        member(
            "ahornblatt-llm",
            "crates/domain/ahornblatt-llm",
            &["ahornblatt-prompt", "ahornblatt-test"]
        )
    );
    assert_eq!(members.len(), 3);
}

#[test]
fn the_summary_names_every_selected_package_with_its_reason() {
    let selection = select(
        &workspace(),
        &paths(&["crates/domain/ahornblatt-prompt/src/lib.rs"]),
    );

    assert_eq!(
        selection.summary(),
        "3 packages selected:\n  ahornblatt-cli (depends on ahornblatt-llm)\n  ahornblatt-llm (depends on ahornblatt-prompt)\n  ahornblatt-prompt (changed: crates/domain/ahornblatt-prompt/src/lib.rs)"
    );
    assert_eq!(
        select(&workspace(), &paths(&["README.md"])).summary(),
        "no packages selected (no source changes)"
    );
    assert_eq!(
        select(&workspace(), &paths(&["Cargo.lock"])).summary(),
        "all packages selected (changed: Cargo.lock)"
    );
}
