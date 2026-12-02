//! The project website (`index.html` and `CNAME` in the repository root, served by GitHub Pages
//! of the public repository): its links must lead somewhere that exists in the public tree.

use std::fs;
use std::path::{Path, PathBuf};

const REPO_URL: &str = "https://github.com/agentsw0rk/ahornblatt/";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn page() -> String {
    fs::read_to_string(root().join("index.html")).expect("index.html exists in the root")
}

/// The values of all `href` and `src` attributes of the page.
fn links(html: &str) -> Vec<String> {
    let mut found = Vec::new();
    for attribute in ["href=\"", "src=\""] {
        let mut rest = html;
        while let Some(start) = rest.find(attribute) {
            rest = &rest[start + attribute.len()..];
            let end = rest.find('"').expect("attribute is closed");
            found.push(rest[..end].to_string());
            rest = &rest[end..];
        }
    }
    found
}

/// Paths the public export leaves out (none in the public tree, where the file is missing).
fn excluded() -> Vec<String> {
    fs::read_to_string(root().join(".public-exclude"))
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| line.trim_end_matches('/').to_string())
        .collect()
}

fn is_excluded(path: &str) -> bool {
    let path = path.trim_end_matches('/');
    excluded()
        .iter()
        .any(|entry| path == entry || path.starts_with(&format!("{entry}/")))
}

#[test]
fn the_domain_is_named_in_cname() {
    let cname = fs::read_to_string(root().join("CNAME")).expect("CNAME exists in the root");
    assert_eq!(cname.trim(), "ahornblatt.agentswork.de");
}

#[test]
fn pages_serves_the_files_as_they_are() {
    // Without .nojekyll GitHub Pages runs Jekyll, which fails on the {{ … }} in the Markdown docs.
    assert!(
        root().join(".nojekyll").exists(),
        ".nojekyll exists in the root"
    );
}

#[test]
fn relative_links_point_to_existing_files() {
    for link in links(&page()) {
        if link.starts_with("http") || link.starts_with('#') || link.starts_with("mailto:") {
            continue;
        }
        let path = link.split(['#', '?']).next().unwrap();
        assert!(
            root().join(path).exists(),
            "index.html links to {link}, which does not exist"
        );
        assert!(!is_excluded(path), "index.html links into excluded {link}");
    }
}

#[test]
fn repository_links_point_to_public_paths_that_exist() {
    let mut checked = 0;
    for link in links(&page()) {
        let Some(rest) = link.strip_prefix(REPO_URL) else {
            continue;
        };
        let Some(path) = rest
            .strip_prefix("blob/main/")
            .or_else(|| rest.strip_prefix("tree/main/"))
        else {
            continue;
        };
        let path = path.split(['#', '?']).next().unwrap();
        assert!(root().join(path).exists(), "{link}: {path} does not exist");
        assert!(!is_excluded(path), "{link} points into an excluded path");
        checked += 1;
    }
    assert!(
        checked >= 5,
        "expected the documentation links, found {checked}"
    );
}

#[test]
fn the_page_writes_the_project_name_in_lowercase() {
    let html = page();
    assert!(
        !html.contains("Ahornblatt"),
        "write ahornblatt in lowercase"
    );
}
