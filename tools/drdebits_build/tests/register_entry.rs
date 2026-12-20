// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: Apache-2.0

//! The supplier information for a firm's AI register and the changelog name
//! the current release (the first ported from test_ai_register_entry.py).

mod common;

use common::repo_root;
use drdebits::model::{load_metadata, meta_get};
use drdebits::py::PyPath;

/// A field of `src/data/metadata.yaml`.
fn metadata(key: &str) -> String {
    let path = repo_root().join("src/data/metadata.yaml");
    let meta = load_metadata(&PyPath::new(&path.to_string_lossy())).unwrap();
    meta_get(&meta, key).unwrap().to_owned()
}

#[test]
fn register_entry_names_the_release_tag_in_metadata() {
    let tag = metadata("release_tag");
    let entry = std::fs::read_to_string(repo_root().join("docs/ai-register-entry.md")).unwrap();
    assert!(entry.contains(&format!("| Name and version | DrDebits release {tag}, ")));
    // The limits and updates rows name the release too; a bump must revisit them.
    let pattern =
        regex::Regex::new(r"\bv\d+\.\d+\.\d+(?:-[0-9A-Za-z]+(?:\.[0-9A-Za-z]+)*)?").unwrap();
    let mut found: Vec<&str> = pattern.find_iter(&entry).map(|m| m.as_str()).collect();
    found.sort();
    found.dedup();
    assert_eq!(found, [tag]);
}

#[test]
fn changelog_has_a_heading_for_a_published_release() {
    // A candidate keeps its entries under `Unreleased` until publication.
    if metadata("status") != "current" {
        return;
    }
    let heading = format!("## [{}] - ", metadata("release_tag"));
    let changelog = std::fs::read_to_string(repo_root().join("CHANGELOG.md")).unwrap();
    assert!(
        changelog.lines().any(|line| line.starts_with(&heading)),
        "CHANGELOG.md has no '{heading}' heading"
    );
}

#[test]
fn readme_lists_the_register_entry() {
    assert!(
        std::fs::read_to_string(repo_root().join("README.md"))
            .unwrap()
            .contains("(./docs/ai-register-entry.md)")
    );
}
