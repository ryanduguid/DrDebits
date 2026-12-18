// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: Apache-2.0

//! Tests for `drdebits_build audit-checklist` presets and release binary workflow policy.

mod common;

use common::{repo_root, run_in};
use drdebits::builder;
use drdebits::presets::{self, Preset};
use drdebits::py::PyPath;
use drdebits::pyjson;

#[test]
fn all_four_presets_render_markdown_and_json_from_vendor_assurance() {
    let root = repo_root();
    let sources =
        builder::load_sources(&PyPath::new(&root.to_string_lossy())).expect("load repo sources");
    for (preset, flag, expected_ids, has_clause) in [
        (
            Preset::App17Adm,
            "app-1-7-adm",
            &["VA-37", "VA-54"][..],
            false,
        ),
        (
            Preset::Apes110Confidentiality,
            "apes-110-confidentiality",
            &["VA-03", "VA-07"][..],
            false,
        ),
        (
            Preset::TpbGs55Disclosure,
            "tpb-gs55-disclosure",
            &["VA-02", "VA-11", "VA-12", "VA-44"][..],
            false,
        ),
        (
            Preset::EngagementClause,
            "engagement-clause",
            &["VA-03", "VA-11", "VA-17", "VA-37"][..],
            true,
        ),
    ] {
        let report = presets::build_checklist(&sources, preset).expect("build preset checklist");
        assert_eq!(report.preset, flag);
        for expected_id in expected_ids {
            assert!(
                report.items.iter().any(|item| item.id == *expected_id),
                "preset {flag} missing expected item {expected_id}"
            );
        }
        assert_eq!(report.draft_clause.is_some(), has_clause);

        let md = presets::render_markdown(&report);
        for expected_id in expected_ids {
            assert!(md.contains(expected_id));
        }
        assert!(md.contains("## Mapped vendor-assurance controls"));
        assert_eq!(
            md.contains("DRAFT FOR PRACTITIONER AND LEGAL REVIEW"),
            has_clause
        );

        let json_out = run_in(
            &root,
            &["audit-checklist", "--preset", flag, "--format", "json"],
            true,
        );
        assert_eq!(json_out.code, 0, "{}", json_out.stderr);
        let parsed = pyjson::loads(&json_out.stdout).expect("parse checklist json");
        assert_eq!(parsed.get("preset").and_then(|v| v.as_str()), Some(flag));

        let md_out = run_in(&root, &["audit-checklist", "--preset", flag], true);
        assert_eq!(md_out.code, 0, "{}", md_out.stderr);
        assert_eq!(md_out.stdout, md);
    }
}

#[test]
fn audit_checklist_refuses_missing_root_invalid_args_and_missing_vendor_id() {
    let tmp = tempfile::tempdir().expect("create temporary directory");
    let out = run_in(
        tmp.path(),
        &["audit-checklist", "--preset", "app-1-7-adm"],
        false,
    );
    assert_eq!(out.code, 1);
    assert!(out.stderr.contains("audit-checklist:"));

    let root = repo_root();
    let bad_preset = run_in(&root, &["audit-checklist", "--preset", "unknown"], true);
    assert_eq!(bad_preset.code, 2);

    let bad_format = run_in(
        &root,
        &[
            "audit-checklist",
            "--preset",
            "app-1-7-adm",
            "--format",
            "xml",
        ],
        true,
    );
    assert_eq!(bad_format.code, 2);

    let mut sources =
        builder::load_sources(&PyPath::new(&root.to_string_lossy())).expect("load repo sources");
    sources
        .vendor
        .entries
        .retain(|row| row.get("id") != "VA-37");
    let err = presets::build_checklist(&sources, Preset::App17Adm)
        .expect_err("missing vendor assurance id should fail");
    assert!(err.to_string().contains("VA-37"));
}

#[test]
fn release_workflow_stages_signed_draft_binaries_with_pinned_actions() {
    let wf = std::fs::read_to_string(repo_root().join(".github/workflows/release.yml"))
        .expect("read release workflow");
    assert!(wf.contains("--draft"));
    assert!(!wf.contains("Swatinem/rust-cache"));
    assert!(wf.contains(".commit.verification.verified"));
    assert!(wf.contains("fields.get(\"release_tag\") != tag"));
    assert!(wf.contains("fields.get(\"status\") != \"current\""));
    assert!(wf.contains("actions/attest@1e69f48acb82d1966a394da916b4c1698aa569d6"));
    assert!(wf.contains("actions/setup-python@6d4fd22b20465ccc0f7354476588e8df7c9ca0e0"));
    assert!(wf.contains("drdebits_build-${TAG}-SHA256SUMS"));
    for target in [
        "x86_64-unknown-linux-musl",
        "aarch64-unknown-linux-musl",
        "x86_64-apple-darwin",
        "aarch64-apple-darwin",
        "x86_64-pc-windows-msvc",
        "aarch64-pc-windows-msvc",
    ] {
        assert!(wf.contains(target), "missing release target {target}");
    }
}
