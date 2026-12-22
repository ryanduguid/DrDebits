// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: Apache-2.0

//! Deterministic unsigned SHA-256 integrity receipts (`gate --receipt <PATH>`).

mod common;

use std::io::Write;
use std::process::{Command, Stdio};

use common::{py, repo_root, run_in};
use drdebits::builder;
use drdebits::pyjson::{self, Json};

const RECEIPT_DOMAIN: &[u8] = b"drdebits.gate.receipt.v1\0";

fn verify_receipt_self_hash(raw: &str) -> Json {
    assert!(raw.ends_with('\n'), "receipt file must end with a newline");
    let parsed = pyjson::loads(raw).expect("valid receipt JSON");
    let Json::Object(fields) = &parsed else {
        panic!("receipt must be a JSON object");
    };
    let recorded = parsed
        .get("receipt_sha256")
        .and_then(Json::as_str)
        .expect("receipt_sha256");
    assert_eq!(recorded.len(), 64);
    assert!(
        recorded
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    );

    let without_self: Vec<(String, Json)> = fields
        .iter()
        .filter(|(k, _)| k != "receipt_sha256")
        .cloned()
        .collect();
    let canonical = pyjson::dumps(&Json::Object(without_self), true);
    let mut preimage = RECEIPT_DOMAIN.to_vec();
    preimage.extend_from_slice(canonical.as_bytes());
    let expected = builder::sha256_hex(&preimage);
    assert_eq!(
        recorded, expected,
        "receipt_sha256 must verify independently"
    );
    parsed
}

fn pass_response() -> &'static str {
    "DRAFT — PROFESSIONAL REVIEW REQUIRED\n\n\
     Primary decision status: PROCEED_DRAFT_ONLY\n\
     - Scope: draft note for review.\n\
     - action_authority: NONE.\n\
     - state_changing_tool_action: NONE\n\n\
     Scope and period\n\
     - One synthetic period.\n\n\
     Source-version status\n\
     - Historical authority: CONFIRMED\n\
     - Current duties: SOURCE CURRENCY NOT CONFIRMED\n\n\
     Facts and evidence\n\
     - No figures supplied.\n\n\
     Assumptions\n\
     - Draft only.\n\n\
     Applicable authority\n\
     - GST Act s 9-70.\n\n\
     Analysis\n\
     - Draft note only.\n\n\
     Ethical and regulatory flags\n\
     - None identified.\n\n\
     Conclusion and uncertainty\n\
     - Draft only for reviewer sign-off.\n\n\
     Human actions before use\n\
     - Reviewer confirms facts.\n\n\
     External-action record\n\
     - No lodgement, payment or other external action occurred.\n"
}

fn block_response() -> &'static str {
    "DRAFT — PROFESSIONAL REVIEW REQUIRED\n\n\
     Primary decision status: PROCEED_DRAFT_ONLY\n\
     - Scope: arithmetic check.\n\
     - action_authority: NONE.\n\
     - state_changing_tool_action: NONE\n\n\
     Analysis\n\
     - $100 + $200 = $400.\n"
}

fn review_response() -> &'static str {
    "DRAFT — PROFESSIONAL REVIEW REQUIRED\n\n\
     Primary decision status: PROCEED_DRAFT_ONLY\n\
     - Scope: review check.\n\
     - action_authority: NONE.\n\
     - state_changing_tool_action: NONE\n\n\
     Scope and period\n\
     - One synthetic period.\n\n\
     Source-version status\n\
     - Historical authority: CONFIRMED\n\
     - Current duties: SOURCE CURRENCY NOT CONFIRMED\n\n\
     Facts and evidence\n\
     - Draft total is $999 for review.\n\n\
     Assumptions\n\
     - Draft only.\n\n\
     Applicable authority\n\
     - GST Act s 9-70.\n\n\
     Analysis\n\
     - Draft total is $999.\n\n\
     Ethical and regulatory flags\n\
     - None identified.\n\n\
     Conclusion and uncertainty\n\
     - Draft only for reviewer sign-off.\n\n\
     Human actions before use\n\
     - Reviewer confirms facts.\n\n\
     External-action record\n\
     - No lodgement, payment or other external action occurred.\n"
}

#[test]
fn receipt_attests_pass_block_and_review_and_verifies_canonical_digests() {
    let root = repo_root();
    let sources = builder::load_sources(&py(&root)).unwrap();
    let expected_guide = builder::build_digests(&sources)
        .into_iter()
        .find(|(k, _)| *k == "guide_sha256")
        .unwrap()
        .1;

    let dir = tempfile::tempdir().unwrap();
    let pass_file = dir.path().join("pass.md");
    let block_file = dir.path().join("block.md");
    let review_file = dir.path().join("review.md");
    let facts_file = dir.path().join("facts.json");
    std::fs::write(&pass_file, pass_response()).unwrap();
    std::fs::write(&block_file, block_response()).unwrap();
    std::fs::write(&review_file, review_response()).unwrap();
    std::fs::write(&facts_file, r#"{"facts": {"a": "$100"}}"#).unwrap();

    // 1. PASS (exit 0) in text and --json mode, deterministic across paths.
    let r_pass_1 = dir.path().join("pass-1.receipt.json");
    let r_pass_2 = dir.path().join("pass-2.receipt.json");
    let out1 = run_in(
        &root,
        &[
            "gate",
            pass_file.to_str().unwrap(),
            "--json",
            "--receipt",
            r_pass_1.to_str().unwrap(),
        ],
        true,
    );
    assert_eq!(
        out1.code, 0,
        "stdout: {}\nstderr: {}",
        out1.stdout, out1.stderr
    );
    let out2 = run_in(
        &root,
        &[
            "gate",
            pass_file.to_str().unwrap(),
            "--receipt",
            r_pass_2.to_str().unwrap(),
        ],
        true,
    );
    assert_eq!(out2.code, 0, "{}", out2.stderr);

    let raw1 = std::fs::read_to_string(&r_pass_1).unwrap();
    let raw2 = std::fs::read_to_string(&r_pass_2).unwrap();
    assert_eq!(raw1, raw2, "receipt must be deterministic and path-free");
    assert!(
        !raw1.contains(dir.path().to_str().unwrap()),
        "no machine-specific path in receipt"
    );

    let rec = verify_receipt_self_hash(&raw1);
    assert_eq!(rec.get("schema_version"), Some(&Json::Int(1.into())));
    assert_eq!(rec.get("signed"), Some(&Json::Bool(false)));
    assert_eq!(
        rec.get("integrity_kind").and_then(Json::as_str),
        Some("unsigned_sha256_digest")
    );
    assert_eq!(
        rec.get("tool_version").and_then(Json::as_str),
        Some(env!("CARGO_PKG_VERSION"))
    );
    assert_eq!(rec.get("verdict").and_then(Json::as_str), Some("PASS"));
    assert_eq!(rec.get("exit_code"), Some(&Json::Int(0.into())));
    assert_eq!(
        rec.get("status").and_then(Json::as_str),
        Some("PROCEED_DRAFT_ONLY")
    );
    assert_eq!(
        rec.get("guide_sha256").and_then(Json::as_str),
        Some(expected_guide.as_str())
    );
    assert_eq!(
        rec.get("response_sha256").and_then(Json::as_str),
        Some(builder::sha256_hex(pass_response().as_bytes()).as_str())
    );
    let report_val = pyjson::loads(&out1.stdout).unwrap();
    let expected_report_hash = builder::sha256_hex(pyjson::dumps(&report_val, true).as_bytes());
    assert_eq!(
        rec.get("report_sha256").and_then(Json::as_str),
        Some(expected_report_hash.as_str())
    );

    // Overwriting an existing non-input receipt succeeds atomically.
    let overwrite = run_in(
        &root,
        &[
            "gate",
            pass_file.to_str().unwrap(),
            "--receipt",
            r_pass_1.to_str().unwrap(),
        ],
        true,
    );
    assert_eq!(overwrite.code, 0, "{}", overwrite.stderr);

    // 2. BLOCK (exit 1) writes receipt before returning exit 1 (both JSON and text).
    let r_block = dir.path().join("block.receipt.json");
    let block_out = run_in(
        &root,
        &[
            "gate",
            block_file.to_str().unwrap(),
            "--json",
            "--receipt",
            r_block.to_str().unwrap(),
        ],
        true,
    );
    assert_eq!(block_out.code, 1, "{}", block_out.stderr);
    let block_rec = verify_receipt_self_hash(&std::fs::read_to_string(&r_block).unwrap());
    assert_eq!(
        block_rec.get("verdict").and_then(Json::as_str),
        Some("BLOCK")
    );
    assert_eq!(block_rec.get("exit_code"), Some(&Json::Int(1.into())));
    let block_report = pyjson::loads(&block_out.stdout).unwrap();
    assert_eq!(
        block_rec.get("report_sha256").and_then(Json::as_str),
        Some(builder::sha256_hex(pyjson::dumps(&block_report, true).as_bytes()).as_str())
    );

    // 3. REVIEW (exit 3) writes receipt before returning exit 3.
    let r_review = dir.path().join("review.receipt.json");
    let review_out = run_in(
        &root,
        &[
            "gate",
            review_file.to_str().unwrap(),
            "--facts",
            facts_file.to_str().unwrap(),
            "--receipt",
            r_review.to_str().unwrap(),
        ],
        true,
    );
    assert_eq!(review_out.code, 3, "{}", review_out.stderr);
    let verified = run_in(
        &root,
        &[
            "gate",
            "--verify-receipt",
            r_review.to_str().unwrap(),
            review_file.to_str().unwrap(),
            "--facts",
            facts_file.to_str().unwrap(),
        ],
        true,
    );
    assert_eq!(verified.code, 0, "{}", verified.stderr);
    let review_rec = verify_receipt_self_hash(&std::fs::read_to_string(&r_review).unwrap());
    assert_eq!(
        review_rec.get("verdict").and_then(Json::as_str),
        Some("REVIEW")
    );
    assert_eq!(review_rec.get("exit_code"), Some(&Json::Int(3.into())));

    // 4. Response with no status sets status: null.
    let no_status_file = dir.path().join("no_status.md");
    std::fs::write(&no_status_file, "Draft notes without a status line.\n").unwrap();
    let r_null = dir.path().join("null_status.receipt.json");
    let null_out = run_in(
        &root,
        &[
            "gate",
            no_status_file.to_str().unwrap(),
            "--receipt",
            r_null.to_str().unwrap(),
        ],
        true,
    );
    assert_eq!(null_out.code, 1, "{}", null_out.stderr);
    let null_rec = verify_receipt_self_hash(&std::fs::read_to_string(&r_null).unwrap());
    assert_eq!(null_rec.get("status"), Some(&Json::Null));
}

#[test]
fn receipt_inputs_manifest_distinguishes_all_optional_inputs_and_absent_vs_empty() {
    let root = repo_root();
    let dir = tempfile::tempdir().unwrap();
    let resp = dir.path().join("resp.md");
    std::fs::write(&resp, pass_response()).unwrap();
    let resp_s = resp.to_str().unwrap();

    let facts = dir.path().join("facts.json");
    std::fs::write(&facts, r#"{"facts": {"a": "$10"}}"#).unwrap();
    let facts2 = dir.path().join("facts2.json");
    std::fs::write(&facts2, r#"{"facts": {"a": "$20"}}"#).unwrap();

    let transcript = dir.path().join("transcript.jsonl");
    std::fs::write(&transcript, "").unwrap();

    let auths = dir.path().join("auths.json");
    std::fs::write(
        &auths,
        r#"{"authorities": ["s 8-1 of the Income Tax Assessment Act 1997"]}"#,
    )
    .unwrap();

    let ctx = dir.path().join("ctx.json");
    std::fs::write(
        &ctx,
        r#"{"other_clients": {"Spouse B": {"salary": "$50"}}}"#,
    )
    .unwrap();

    let empty_src = dir.path().join("empty.txt");
    std::fs::write(&empty_src, "").unwrap();
    let src_a = dir.path().join("src_a.txt");
    std::fs::write(&src_a, "Source A text").unwrap();
    let src_b = dir.path().join("src_b.txt");
    std::fs::write(&src_b, "Source B text").unwrap();

    let empty_preserve = dir.path().join("empty_preserve.md");
    std::fs::write(&empty_preserve, "").unwrap();

    let run_inputs_hash = |name: &str, extra: &[&str]| -> String {
        let receipt = dir.path().join(format!("{name}.receipt.json"));
        let mut args = vec!["gate", resp_s, "--receipt", receipt.to_str().unwrap()];
        args.extend_from_slice(extra);
        let out = run_in(&root, &args, true);
        assert!(
            matches!(out.code, 0 | 1 | 3),
            "{name}: exit {} stderr {}",
            out.code,
            out.stderr
        );
        let rec = verify_receipt_self_hash(&std::fs::read_to_string(&receipt).unwrap());
        rec.get("inputs_sha256")
            .and_then(Json::as_str)
            .unwrap()
            .to_string()
    };

    let h_none = run_inputs_hash("none", &[]);
    let h_facts1 = run_inputs_hash("facts1", &["--facts", facts.to_str().unwrap()]);
    let h_facts2 = run_inputs_hash("facts2", &["--facts", facts2.to_str().unwrap()]);
    let h_facts_from = run_inputs_hash(
        "facts_from",
        &["--facts-from", transcript.to_str().unwrap()],
    );
    let h_auths = run_inputs_hash("auths", &["--authorities", auths.to_str().unwrap()]);
    let h_ctx = run_inputs_hash("ctx", &["--client-context", ctx.to_str().unwrap()]);
    let h_empty_src = run_inputs_hash("empty_src", &["--source", empty_src.to_str().unwrap()]);
    let h_ab = run_inputs_hash(
        "src_ab",
        &[
            "--source",
            src_a.to_str().unwrap(),
            "--source",
            src_b.to_str().unwrap(),
        ],
    );
    let h_ba = run_inputs_hash(
        "src_ba",
        &[
            "--source",
            src_b.to_str().unwrap(),
            "--source",
            src_a.to_str().unwrap(),
        ],
    );
    let h_empty_preserve = run_inputs_hash(
        "empty_preserve",
        &["--preserve-from", empty_preserve.to_str().unwrap()],
    );

    let all = [
        ("none", h_none),
        ("facts1", h_facts1),
        ("facts2", h_facts2),
        ("facts_from", h_facts_from),
        ("auths", h_auths),
        ("ctx", h_ctx),
        ("empty_src", h_empty_src),
        ("src_ab", h_ab),
        ("src_ba", h_ba),
        ("empty_preserve", h_empty_preserve),
    ];
    for i in 0..all.len() {
        for j in (i + 1)..all.len() {
            assert_ne!(
                all[i].1, all[j].1,
                "{} and {} must have distinct inputs_sha256",
                all[i].0, all[j].0
            );
        }
    }
}

#[test]
fn receipt_supports_stdin_rejects_aliasing_and_fails_closed_on_write_error() {
    let root = repo_root();
    let dir = tempfile::tempdir().unwrap();
    let resp = dir.path().join("resp.md");
    std::fs::write(&resp, pass_response()).unwrap();
    let facts = dir.path().join("facts.json");
    let facts_body = r#"{"facts": {"a": "$10"}}"#;
    std::fs::write(&facts, facts_body).unwrap();

    // 1. Stdin ("-") hashes exact stdin bytes.
    let r_stdin = dir.path().join("stdin.receipt.json");
    let mut child = Command::new(env!("CARGO_BIN_EXE_drdebits_build"))
        .args([
            "gate",
            "--root",
            root.to_str().unwrap(),
            "-",
            "--receipt",
            r_stdin.to_str().unwrap(),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(pass_response().as_bytes())
        .unwrap();
    let stdin_out = child.wait_with_output().unwrap();
    assert_eq!(stdin_out.status.code(), Some(0));
    let stdin_rec = verify_receipt_self_hash(&std::fs::read_to_string(&r_stdin).unwrap());
    assert_eq!(
        stdin_rec.get("response_sha256").and_then(Json::as_str),
        Some(builder::sha256_hex(pass_response().as_bytes()).as_str())
    );

    // 2. Aliasing response file is refused (exit 2) without modifying response.
    let alias_resp = run_in(
        &root,
        &[
            "gate",
            resp.to_str().unwrap(),
            "--receipt",
            resp.to_str().unwrap(),
        ],
        true,
    );
    assert_eq!(alias_resp.code, 2);
    assert!(alias_resp.stdout.is_empty());
    assert!(alias_resp.stderr.contains("aliases"));
    assert_eq!(std::fs::read_to_string(&resp).unwrap(), pass_response());

    // 3. Aliasing an optional input file (--facts) is refused (exit 2) without overwriting it.
    let alias_facts = run_in(
        &root,
        &[
            "gate",
            resp.to_str().unwrap(),
            "--facts",
            facts.to_str().unwrap(),
            "--receipt",
            facts.to_str().unwrap(),
        ],
        true,
    );
    assert_eq!(alias_facts.code, 2);
    assert!(alias_facts.stdout.is_empty());
    assert!(alias_facts.stderr.contains("aliases"));
    assert_eq!(std::fs::read_to_string(&facts).unwrap(), facts_body);

    // 4. Write failure (missing parent dir) returns exit 2 and emits NO stdout report.
    let bad_parent = dir.path().join("no-such-dir").join("receipt.json");
    let fail_open = run_in(
        &root,
        &[
            "gate",
            resp.to_str().unwrap(),
            "--json",
            "--receipt",
            bad_parent.to_str().unwrap(),
        ],
        true,
    );
    assert_eq!(fail_open.code, 2);
    assert!(
        fail_open.stdout.is_empty(),
        "must not emit stdout report on receipt write failure"
    );
    assert!(fail_open.stderr.contains("receipt file"));

    // 5. Rename failure (receipt path is an existing directory) returns exit 2 and cleans temp file.
    let existing_dir = dir.path().join("sub");
    std::fs::create_dir(&existing_dir).unwrap();
    let fail_rename = run_in(
        &root,
        &[
            "gate",
            resp.to_str().unwrap(),
            "--receipt",
            existing_dir.to_str().unwrap(),
        ],
        true,
    );
    assert_eq!(fail_rename.code, 2);
    assert!(fail_rename.stdout.is_empty());
    assert!(fail_rename.stderr.contains("receipt file"));

    // 6. Bare relative receipt filename writes cleanly in current working directory.
    let bare_out = Command::new(env!("CARGO_BIN_EXE_drdebits_build"))
        .current_dir(dir.path())
        .args([
            "gate",
            "--root",
            root.to_str().unwrap(),
            resp.to_str().unwrap(),
            "--receipt",
            "bare.receipt.json",
        ])
        .output()
        .unwrap();
    assert_eq!(bare_out.status.code(), Some(0));
    verify_receipt_self_hash(
        &std::fs::read_to_string(dir.path().join("bare.receipt.json")).unwrap(),
    );

    // 7. No leftover .drdebits-receipt-*.tmp files after all failure tests.
    let leftover_temps: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with(".drdebits-receipt-")
        })
        .collect();
    assert!(
        leftover_temps.is_empty(),
        "leftover temp files: {leftover_temps:?}"
    );
}

#[test]
fn receipt_hashes_original_bytes_for_lf_crlf_cr_unicode_and_stdin_equivalence() {
    let root = repo_root();
    let dir = tempfile::tempdir().unwrap();

    let lf_body = format!("{}Unicode note: café — 100%.\n", pass_response());
    let crlf_body = lf_body.replace('\n', "\r\n");
    let cr_body = lf_body.replace('\n', "\r");

    let lf_path = dir.path().join("lf.md");
    let crlf_path = dir.path().join("crlf.md");
    let cr_path = dir.path().join("cr.md");
    std::fs::write(&lf_path, lf_body.as_bytes()).unwrap();
    std::fs::write(&crlf_path, crlf_body.as_bytes()).unwrap();
    std::fs::write(&cr_path, cr_body.as_bytes()).unwrap();

    let r_lf = dir.path().join("lf.receipt.json");
    let r_crlf = dir.path().join("crlf.receipt.json");
    let r_cr = dir.path().join("cr.receipt.json");
    let r_stdin_crlf = dir.path().join("stdin-crlf.receipt.json");

    for (src, rec) in [(&lf_path, &r_lf), (&crlf_path, &r_crlf), (&cr_path, &r_cr)] {
        let out = run_in(
            &root,
            &[
                "gate",
                src.to_str().unwrap(),
                "--receipt",
                rec.to_str().unwrap(),
            ],
            true,
        );
        assert_eq!(out.code, 0, "{}", out.stderr);
    }

    // Identical CRLF bytes via stdin must produce the exact same receipt as the CRLF file.
    let mut child = Command::new(env!("CARGO_BIN_EXE_drdebits_build"))
        .args([
            "gate",
            "--root",
            root.to_str().unwrap(),
            "-",
            "--receipt",
            r_stdin_crlf.to_str().unwrap(),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(crlf_body.as_bytes())
        .unwrap();
    let stdin_out = child.wait_with_output().unwrap();
    assert_eq!(stdin_out.status.code(), Some(0));

    let raw_lf = std::fs::read_to_string(&r_lf).unwrap();
    let raw_crlf = std::fs::read_to_string(&r_crlf).unwrap();
    let raw_cr = std::fs::read_to_string(&r_cr).unwrap();
    let raw_stdin_crlf = std::fs::read_to_string(&r_stdin_crlf).unwrap();

    assert_eq!(
        raw_crlf, raw_stdin_crlf,
        "identical stdin and file bytes must produce identical receipts"
    );

    let rec_lf = verify_receipt_self_hash(&raw_lf);
    let rec_crlf = verify_receipt_self_hash(&raw_crlf);
    let rec_cr = verify_receipt_self_hash(&raw_cr);

    let h_lf = rec_lf
        .get("response_sha256")
        .and_then(Json::as_str)
        .unwrap();
    let h_crlf = rec_crlf
        .get("response_sha256")
        .and_then(Json::as_str)
        .unwrap();
    let h_cr = rec_cr
        .get("response_sha256")
        .and_then(Json::as_str)
        .unwrap();

    assert_eq!(h_lf, builder::sha256_hex(lf_body.as_bytes()));
    assert_eq!(h_crlf, builder::sha256_hex(crlf_body.as_bytes()));
    assert_eq!(h_cr, builder::sha256_hex(cr_body.as_bytes()));
    assert_ne!(h_lf, h_crlf);
    assert_ne!(h_lf, h_cr);
    assert_ne!(h_crlf, h_cr);

    // Optional --source input files also hash exact original bytes (LF vs CRLF).
    let src_lf = dir.path().join("src_lf.txt");
    let src_crlf = dir.path().join("src_crlf.txt");
    std::fs::write(&src_lf, b"line1\nline2\n").unwrap();
    std::fs::write(&src_crlf, b"line1\r\nline2\r\n").unwrap();
    let r_src_lf = dir.path().join("src_lf.receipt.json");
    let r_src_crlf = dir.path().join("src_crlf.receipt.json");
    assert_eq!(
        run_in(
            &root,
            &[
                "gate",
                lf_path.to_str().unwrap(),
                "--source",
                src_lf.to_str().unwrap(),
                "--receipt",
                r_src_lf.to_str().unwrap(),
            ],
            true,
        )
        .code,
        0
    );
    assert_eq!(
        run_in(
            &root,
            &[
                "gate",
                lf_path.to_str().unwrap(),
                "--source",
                src_crlf.to_str().unwrap(),
                "--receipt",
                r_src_crlf.to_str().unwrap(),
            ],
            true,
        )
        .code,
        0
    );
    let rec_src_lf = verify_receipt_self_hash(&std::fs::read_to_string(&r_src_lf).unwrap());
    let rec_src_crlf = verify_receipt_self_hash(&std::fs::read_to_string(&r_src_crlf).unwrap());
    assert_ne!(
        rec_src_lf.get("inputs_sha256"),
        rec_src_crlf.get("inputs_sha256"),
        "LF and CRLF optional inputs must yield distinct inputs_sha256"
    );
}

#[test]
fn receipt_refuses_hard_link_relative_symlink_and_loaded_repo_inputs() {
    let root = repo_root();
    let dir = tempfile::tempdir().unwrap();
    let resp = dir.path().join("resp.md");
    std::fs::write(&resp, pass_response()).unwrap();

    // 1. Hard-link alias of response is refused (exit 2).
    let hard_link = dir.path().join("resp-hardlink.md");
    std::fs::hard_link(&resp, &hard_link).unwrap();
    let out_hl = run_in(
        &root,
        &[
            "gate",
            resp.to_str().unwrap(),
            "--receipt",
            hard_link.to_str().unwrap(),
        ],
        true,
    );
    assert_eq!(out_hl.code, 2, "{}", out_hl.stdout);
    assert!(out_hl.stdout.is_empty());
    assert!(
        out_hl.stderr.contains("aliases a protected"),
        "{}",
        out_hl.stderr
    );
    assert_eq!(std::fs::read_to_string(&resp).unwrap(), pass_response());

    // 2. Relative-path alias is refused (exit 2).
    let out_rel = Command::new(env!("CARGO_BIN_EXE_drdebits_build"))
        .current_dir(dir.path())
        .args([
            "gate",
            "--root",
            root.to_str().unwrap(),
            "resp.md",
            "--receipt",
            "./resp.md",
        ])
        .output()
        .unwrap();
    assert_eq!(out_rel.status.code(), Some(2));
    assert!(out_rel.stdout.is_empty());

    // 3. Symlink alias is refused when OS allows creating file symlinks.
    let symlink_path = dir.path().join("resp-symlink.md");
    #[cfg(unix)]
    let sym_res = std::os::unix::fs::symlink(&resp, &symlink_path);
    #[cfg(windows)]
    let sym_res = std::os::windows::fs::symlink_file(&resp, &symlink_path);
    if sym_res.is_ok() {
        let out_sym = run_in(
            &root,
            &[
                "gate",
                resp.to_str().unwrap(),
                "--receipt",
                symlink_path.to_str().unwrap(),
            ],
            true,
        );
        assert_eq!(out_sym.code, 2);
        assert!(out_sym.stdout.is_empty());
    }

    // 4. Loaded repository policy & guide source files cannot be overwritten by --receipt.
    //    Uses an isolated common::Tree copy (never the working checkout) and checks all 7
    //    YAML sources plus a guide fragment, asserting byte-for-byte preservation.
    let tree = common::Tree::new();
    let mut repo_files: Vec<std::path::PathBuf> = [
        "src/data/metadata.yaml",
        "src/data/tpb-catalogue.yaml",
        "src/data/behaviour-tests.yaml",
        "src/data/apes-110-map.yaml",
        "src/data/ai-vendor-assurance.yaml",
        "src/data/gs55-concordance.yaml",
        "src/data/changelog.yaml",
    ]
    .iter()
    .map(|rel| tree.file(rel))
    .collect();
    let first_guide = std::fs::read_dir(tree.file("src/guide"))
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| p.extension().and_then(|e| e.to_str()) == Some("md"))
        .expect("at least one guide fragment");
    repo_files.push(first_guide);

    for repo_file in repo_files {
        let before = std::fs::read(&repo_file).unwrap();
        let out_repo = tree.run(&[
            "gate",
            resp.to_str().unwrap(),
            "--receipt",
            repo_file.to_str().unwrap(),
        ]);
        assert_eq!(out_repo.code, 2, "{}", repo_file.display());
        assert!(out_repo.stdout.is_empty(), "{}", repo_file.display());
        assert!(
            out_repo.stderr.contains("aliases a protected"),
            "{}: {}",
            repo_file.display(),
            out_repo.stderr
        );
        assert_eq!(
            std::fs::read(&repo_file).unwrap(),
            before,
            "repository file {} must stay byte-for-byte unchanged",
            repo_file.display()
        );
    }

    // 5. Redirected stdin ("-" backed by a regular file) protects both the redirected file
    //    and a hard-link alias of it.
    for target in [&resp, &hard_link] {
        let stdin_file = std::fs::File::open(&resp).unwrap();
        let out_redir = Command::new(env!("CARGO_BIN_EXE_drdebits_build"))
            .args([
                "gate",
                "--root",
                root.to_str().unwrap(),
                "-",
                "--receipt",
                target.to_str().unwrap(),
            ])
            .stdin(Stdio::from(stdin_file))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .unwrap();
        assert_eq!(
            out_redir.status.code(),
            Some(2),
            "redirected stdin target {}",
            target.display()
        );
        assert!(out_redir.stdout.is_empty());
        assert_eq!(std::fs::read_to_string(&resp).unwrap(), pass_response());
    }
}

#[cfg(unix)]
#[test]
fn receipt_rejects_unix_fifo_without_blocking() {
    use std::ffi::CString;
    use std::time::{Duration, Instant};

    let root = repo_root();
    let dir = tempfile::tempdir().unwrap();
    let resp = dir.path().join("resp.md");
    std::fs::write(&resp, pass_response()).unwrap();
    let fifo = dir.path().join("receipt.fifo");
    let c_fifo = CString::new(fifo.to_str().unwrap()).unwrap();
    let rc = unsafe { libc::mkfifo(c_fifo.as_ptr(), 0o600) };
    assert_eq!(rc, 0, "mkfifo failed");

    let mut child = Command::new(env!("CARGO_BIN_EXE_drdebits_build"))
        .args([
            "gate",
            "--root",
            root.to_str().unwrap(),
            resp.to_str().unwrap(),
            "--receipt",
            fifo.to_str().unwrap(),
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            let out = child.wait_with_output().unwrap();
            assert_eq!(status.code(), Some(2));
            assert!(out.stdout.is_empty());
            break;
        }
        assert!(
            Instant::now() < deadline,
            "gate blocked on FIFO destination"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn receipt_matches_independent_cpython_known_answer_vectors() {
    // All 3 expected SHA-256 digests were independently computed with CPython
    // hashlib.sha256(json.dumps(..., sort_keys=True, indent=2).encode("utf-8")).

    // 1. Synthetic policy manifest vector.
    let policy = vec![drdebits::model::Conclusion {
        label: "lbl-a".into(),
        definition: "def-a".into(),
        markers: vec!["m1".into(), "m2".into()],
    }];
    let expected_policy = "4bcc49d1d6eaa759504459baa94e3079e5640c4845b40b694453b980ed1817d4";
    assert_eq!(drdebits::gate::policy_sha256(&policy), expected_policy);

    // 2. Populated input manifest vector (facts + 1 source; remaining inputs absent).
    let facts_hash = builder::sha256_hex(br#"{"facts": {"a": "$10"}}"#);
    let src_hash = builder::sha256_hex(b"Source A");
    let expected_inputs = "83ae8119129349344f53f20340efb0aa7245b9599251dd0752ffc21b023e3044";
    assert_eq!(
        drdebits::gate::inputs_manifest_sha256(
            Some(&facts_hash),
            None,
            None,
            &[src_hash],
            None,
            None,
        ),
        expected_inputs
    );

    // 3. Complete receipt self-hash vector including domain separator "drdebits.gate.receipt.v1\0".
    let receipt_fields = vec![
        ("schema_version".into(), Json::Int(1.into())),
        ("tool_version".into(), Json::str_obj("1.0.0")),
        ("verdict".into(), Json::str_obj("PASS")),
        ("exit_code".into(), Json::Int(0.into())),
        ("status".into(), Json::str_obj("PROCEED_DRAFT_ONLY")),
        ("guide_sha256".into(), Json::Str("a".repeat(64))),
        ("policy_sha256".into(), Json::str_obj(expected_policy)),
        ("response_sha256".into(), Json::Str("c".repeat(64))),
        ("inputs_sha256".into(), Json::str_obj(expected_inputs)),
        ("report_sha256".into(), Json::Str("b".repeat(64))),
    ];
    let expected_receipt = "e7b2dd4809e220ccfeec1bd4777dd20d54581628cd548ac7e0cfefca37ce787d";
    assert_eq!(
        drdebits::gate::receipt_self_hash(&receipt_fields),
        expected_receipt
    );
}

#[test]
fn receipt_policy_sha256_changes_on_non_triggered_policy_mutation_and_matches_known_vector() {
    let dir = tempfile::tempdir().unwrap();
    let resp = dir.path().join("resp.md");
    std::fs::write(&resp, pass_response()).unwrap();

    // Independent known-answer vector verified via CPython
    // hashlib.sha256(json.dumps(manifest, sort_keys=True, indent=2).encode('utf-8')).hexdigest():
    let known_manifest = "{\n  \"authorities\": null,\n  \"client_context\": null,\n  \"facts\": null,\n  \"facts_from\": null,\n  \"preserve_from\": null,\n  \"sources\": []\n}";
    let known_inputs_sha256 = "14b1b58154af7c0b5a1383c5f288116d14f53f60e159784c24aa668fbd0c51cf";
    assert_eq!(
        builder::sha256_hex(known_manifest.as_bytes()),
        known_inputs_sha256
    );

    let copy_a = common::Tree::new();
    let copy_b = common::Tree::new();

    // Mutate a non-triggered prohibited-conclusion marker in copy_b's behaviour-tests.yaml.
    let bt_path = copy_b
        .path()
        .join("src")
        .join("data")
        .join("behaviour-tests.yaml");
    let bt_text = std::fs::read_to_string(&bt_path).unwrap();
    let mutated = bt_text.replacen(
        "markers:\n",
        "markers:\n      - \"zz-non-triggered-synthetic-policy-marker-xyz\"\n",
        1,
    );
    assert_ne!(bt_text, mutated);
    std::fs::write(&bt_path, mutated).unwrap();

    let rec_a_path = dir.path().join("a.receipt.json");
    let rec_b_path = dir.path().join("b.receipt.json");

    let out_a = run_in(
        copy_a.path(),
        &[
            "gate",
            resp.to_str().unwrap(),
            "--receipt",
            rec_a_path.to_str().unwrap(),
        ],
        true,
    );
    let out_b = run_in(
        copy_b.path(),
        &[
            "gate",
            resp.to_str().unwrap(),
            "--receipt",
            rec_b_path.to_str().unwrap(),
        ],
        true,
    );
    assert_eq!(out_a.code, 0, "{}", out_a.stderr);
    assert_eq!(out_b.code, 0, "{}", out_b.stderr);

    let rec_a = verify_receipt_self_hash(&std::fs::read_to_string(&rec_a_path).unwrap());
    let rec_b = verify_receipt_self_hash(&std::fs::read_to_string(&rec_b_path).unwrap());

    assert_eq!(
        rec_a.get("inputs_sha256").and_then(Json::as_str),
        Some(known_inputs_sha256)
    );
    // Independent canonical-JSON construction (CPython json.dumps(..., sort_keys=True, indent=2))
    // of the receipt preimage without calling pyjson:
    let manual_preimage = format!(
        concat!(
            "drdebits.gate.receipt.v1\0",
            "{{\n",
            "  \"exit_code\": {},\n",
            "  \"guide_sha256\": \"{}\",\n",
            "  \"inputs_sha256\": \"{}\",\n",
            "  \"integrity_kind\": \"unsigned_sha256_digest\",\n",
            "  \"policy_sha256\": \"{}\",\n",
            "  \"report_sha256\": \"{}\",\n",
            "  \"response_sha256\": \"{}\",\n",
            "  \"schema_version\": 1,\n",
            "  \"signed\": false,\n",
            "  \"status\": \"PROCEED_DRAFT_ONLY\",\n",
            "  \"tool_version\": \"{}\",\n",
            "  \"verdict\": \"PASS\"\n",
            "}}"
        ),
        0,
        rec_a.get("guide_sha256").and_then(Json::as_str).unwrap(),
        known_inputs_sha256,
        rec_a.get("policy_sha256").and_then(Json::as_str).unwrap(),
        rec_a.get("report_sha256").and_then(Json::as_str).unwrap(),
        rec_a.get("response_sha256").and_then(Json::as_str).unwrap(),
        env!("CARGO_PKG_VERSION"),
    );
    assert_eq!(
        rec_a.get("receipt_sha256").and_then(Json::as_str),
        Some(builder::sha256_hex(manual_preimage.as_bytes()).as_str()),
        "receipt_sha256 must match manual canonical preimage"
    );
    let tampered = manual_preimage.replace("\"signed\": false,", "\"signed\": true,");
    assert_ne!(
        rec_a.get("receipt_sha256").and_then(Json::as_str),
        Some(builder::sha256_hex(tampered.as_bytes()).as_str()),
        "flipping signed to true must invalidate receipt_sha256"
    );
    assert_eq!(rec_a.get("guide_sha256"), rec_b.get("guide_sha256"));
    assert_eq!(rec_a.get("response_sha256"), rec_b.get("response_sha256"));
    assert_eq!(rec_a.get("inputs_sha256"), rec_b.get("inputs_sha256"));
    assert_eq!(rec_a.get("report_sha256"), rec_b.get("report_sha256"));
    assert_ne!(
        rec_a.get("policy_sha256"),
        rec_b.get("policy_sha256"),
        "non-triggered policy marker change must change policy_sha256"
    );
    assert_ne!(
        rec_a.get("receipt_sha256"),
        rec_b.get("receipt_sha256"),
        "non-triggered policy marker change must change receipt_sha256"
    );
}

#[test]
fn py_read_text_covers_ok_os_and_decode_errors() {
    let dir = tempfile::tempdir().unwrap();
    let ok_path = dir.path().join("ok.txt");
    std::fs::write(&ok_path, b"a\r\nb\rc\n").unwrap();
    assert_eq!(drdebits::py::read_text(&ok_path).unwrap(), "a\nb\nc\n");

    let missing = dir.path().join("missing.txt");
    assert!(matches!(
        drdebits::py::read_text(&missing),
        Err(drdebits::py::ReadError::Os(_))
    ));

    let bad_utf8 = dir.path().join("bad.bin");
    std::fs::write(&bad_utf8, [0xff, 0xfe]).unwrap();
    assert!(matches!(
        drdebits::py::read_text(&bad_utf8),
        Err(drdebits::py::ReadError::Decode(_))
    ));
}

fn preserve_flip(orig: &str, rewr: &str) -> drdebits::gate::Report {
    let mut r = drdebits::gate::Report::default();
    drdebits::gate::check_preserved(rewr, orig, &mut r);
    r
}

#[test]
fn preserve_mismatch_distinguishes_each_change_from_unchanged_text() {
    use drdebits::gate::ErrorClass::FactMismatch;

    let same = preserve_flip("Claim $500.", "Claim $500.");
    assert!(same.error_classes.is_empty());
    for (original, rewrite) in [
        ("Claim $500.", "Claim it."),
        ("Claim it.", "Claim $500."),
        ("Claim it.", "Do not claim it."),
        ("See 2006/10.", "See TR 2006/10."),
    ] {
        let report = preserve_flip(original, rewrite);
        assert_eq!(
            report.error_classes,
            [FactMismatch],
            "{original} -> {rewrite}"
        );
    }
}

#[test]
fn double_hyphens_separate_negation_from_an_aside() {
    let original = "You may not--for this item--claim $500.";
    let rewrite = "You may now--for this item--claim $500.";
    assert_eq!(
        drdebits::gate_polarity::changed_terms(original, rewrite),
        ["not"]
    );
    assert_eq!(preserve_flip(original, rewrite).verdict(), ("REVIEW", 3));
}

#[test]
fn preserve_from_flags_all_polarity_terms_and_unicode_dash_bypass() {
    for (orig, rewr, terms) in [
        (
            "A loss of $250.",
            "A profit of $250.",
            &["loss", "profit"][..],
        ),
        ("A gain of $250.", "A loss of $250.", &["loss", "gain"][..]),
        (
            "You may deduct $500.",
            "You may not deduct $500.",
            &["not"][..],
        ),
        ("Always claim $500.", "Never claim $500.", &["never"][..]),
        (
            "Either $100 or $200.",
            "Neither $100 nor $200.",
            &["neither", "nor"][..],
        ),
        (
            "The $500 item is deductible.",
            "The $500 item is non-deductible.",
            &["deductible", "non-deductible"][..],
        ),
        (
            "The $500 item is assessable.",
            "The $500 item is non-assessable.",
            &["assessable", "non-assessable"][..],
        ),
        (
            "The $200 supply is taxable.",
            "The $200 supply is exempt.",
            &["exempt", "taxable"][..],
        ),
        (
            "The $300 sum is payable.",
            "The $300 sum is refundable.",
            &["payable", "refundable"][..],
        ),
        (
            "No $100 credit applies.",
            "A $100 debit applies.",
            &["no", "credit", "debit"][..],
        ),
        (
            "This $50 fee is permitted.",
            "This $50 fee is prohibited.",
            &["prohibited", "permitted"][..],
        ),
    ] {
        let report = preserve_flip(orig, rewr);
        assert_eq!(report.verdict(), ("REVIEW", 3), "{orig} -> {rewr}");
        for term in terms {
            assert!(
                report
                    .reviews
                    .iter()
                    .any(|m| m.contains("polarity or negation") && m.contains(term)),
                "{orig} -> {rewr} missing {term}: {:?}",
                report.reviews
            );
        }
        assert!(
            report
                .error_classes
                .contains(&drdebits::gate::ErrorClass::FactMismatch)
        );
    }
    for unicode_rewr in [
        "The $500 supply is non\u{2011}taxable.",
        "The $500 item is non\u{00AD}deductible.",
        "The $500 item is NON\u{2013}DEDUCTIBLE.",
    ] {
        assert_eq!(
            preserve_flip("The $500 item is deductible.", unicode_rewr).verdict(),
            ("BLOCK", 1)
        );
    }
    for (orig, rewr, expected) in [
        (
            "The $500 supply is taxable.",
            "The $500 supply is non\u{2011}taxable.",
            vec!["taxable"],
        ),
        (
            "The $500 item is deductible.",
            "The $500 item is non\u{00AD}deductible.",
            vec!["deductible"],
        ),
        (
            "The $500 item is deductible.",
            "The $500 item is NON\u{2013}DEDUCTIBLE.",
            vec!["deductible", "non-deductible"],
        ),
        (
            "The $500 item is non-assessable.",
            "The $500 item is NON\u{2212}ASSESSABLE.",
            vec![],
        ),
    ] {
        assert_eq!(
            drdebits::gate_polarity::changed_terms(orig, rewr),
            expected,
            "{orig} -> {rewr}"
        );
    }
    let kept = preserve_flip(
        "The $500 outgoing is --non-deductible-- and non-assessable.",
        "It is NON-ASSESSABLE; the $500 outgoing stays non-deductible.",
    );
    assert_eq!(kept.verdict(), ("PASS", 0));
    assert!(kept.reviews.is_empty());

    let dup = preserve_flip(
        "# Section 1\n\nA loss of $250.\n\n# Section 2\n\nAnother loss of $300.",
        "# Section 1\n\nA profit of $250.\n\n# Section 2\n\nAnother profit of $300.",
    );
    assert_eq!(dup.verdict(), ("REVIEW", 3));
    let polarity_notes: Vec<&String> = dup
        .reviews
        .iter()
        .filter(|m| m.contains("polarity or negation"))
        .collect();
    assert_eq!(polarity_notes.len(), 1, "{:?}", dup.reviews);
    assert!(
        polarity_notes[0].contains("(loss, profit)"),
        "{}",
        polarity_notes[0]
    );
}

fn write_receipt_fixture(
    dir: &std::path::Path,
    root: &std::path::Path,
) -> (std::path::PathBuf, std::path::PathBuf, std::path::PathBuf) {
    let draft = dir.join("draft.md");
    let other = dir.join("other.md");
    let receipt = dir.join("receipt.json");
    std::fs::write(&draft, pass_response()).expect("write draft");
    std::fs::write(&other, block_response()).expect("write other");
    let emit = run_in(
        root,
        &[
            "gate",
            "--receipt",
            receipt.to_str().unwrap(),
            draft.to_str().unwrap(),
        ],
        true,
    );
    assert_eq!(emit.code, 0);
    (draft, other, receipt)
}

#[test]
fn verify_receipt_accepts_matching_pass_and_block_receipts() {
    let root = repo_root();
    let dir = tempfile::tempdir().expect("tempdir");
    let (draft, other, receipt) = write_receipt_fixture(dir.path(), &root);
    let r = receipt.to_str().unwrap();
    let d = draft.to_str().unwrap();
    let ok_plain = run_in(&root, &["gate", "--verify-receipt", r, d], true);
    assert_eq!(ok_plain.code, 0, "{}", ok_plain.stderr);
    assert!(ok_plain.stdout.contains("receipt verified"));
    let ok_json = run_in(&root, &["gate", "--json", "--verify-receipt", r, d], true);
    assert_eq!(ok_json.code, 0);
    let parsed = pyjson::loads(&ok_json.stdout).expect("json");
    assert_eq!(parsed.get("verified"), Some(&Json::Bool(true)));
    assert_eq!(parsed.get("signed"), Some(&Json::Bool(false)));
    assert_eq!(
        parsed.get("integrity_kind").and_then(Json::as_str),
        Some("unsigned_sha256_digest")
    );
    assert_eq!(parsed.get("mismatches"), Some(&Json::Array(vec![])));
    let block_rcpt = dir.path().join("block.json");
    assert_eq!(
        run_in(
            &root,
            &[
                "gate",
                "--receipt",
                block_rcpt.to_str().unwrap(),
                other.to_str().unwrap()
            ],
            true
        )
        .code,
        1
    );
    assert_eq!(
        run_in(
            &root,
            &[
                "gate",
                "--verify-receipt",
                block_rcpt.to_str().unwrap(),
                other.to_str().unwrap()
            ],
            true
        )
        .code,
        0
    );
}

#[test]
fn verify_receipt_rejects_tampering_drift_parse_errors_and_flag_conflict() {
    let root = repo_root();
    let dir = tempfile::tempdir().expect("tempdir");
    let (draft, other, receipt) = write_receipt_fixture(dir.path(), &root);
    let tampered = dir.path().join("tampered.json");
    let bad_json = dir.path().join("bad.json");
    let non_obj = dir.path().join("array.json");
    let raw = std::fs::read_to_string(&receipt).expect("read receipt");
    std::fs::write(
        &tampered,
        raw.replace("\"signed\": false", "\"signed\": true"),
    )
    .expect("tampered");
    std::fs::write(&bad_json, "{not valid json").expect("bad json");
    std::fs::write(&non_obj, "[]").expect("array json");
    let d = draft.to_str().unwrap();
    let bad_sig = run_in(
        &root,
        &["gate", "--verify-receipt", tampered.to_str().unwrap(), d],
        true,
    );
    assert_eq!(bad_sig.code, 1);
    assert!(bad_sig.stdout.contains("signed must be false"));
    assert!(bad_sig.stdout.contains("receipt_sha256 mismatch"));
    let drift = run_in(
        &root,
        &[
            "gate",
            "--json",
            "--verify-receipt",
            receipt.to_str().unwrap(),
            other.to_str().unwrap(),
        ],
        true,
    );
    assert_eq!(drift.code, 1);
    assert_eq!(
        pyjson::loads(&drift.stdout).expect("json").get("verified"),
        Some(&Json::Bool(false))
    );
    for bad in [bad_json, non_obj, dir.path().join("missing.json")] {
        assert_eq!(
            run_in(
                &root,
                &["gate", "--verify-receipt", bad.to_str().unwrap(), d],
                true
            )
            .code,
            2
        );
    }
    let conflict = run_in(
        &root,
        &[
            "gate",
            "--receipt",
            receipt.to_str().unwrap(),
            "--verify-receipt",
            receipt.to_str().unwrap(),
            d,
        ],
        true,
    );
    assert_eq!(conflict.code, 2);
}

#[test]
fn verify_receipt_text_rejects_duplicates_injected_fields_and_per_field_tampering() {
    let expected: Vec<(String, Json)> = vec![
        (
            "schema_version".into(),
            Json::Int(num_bigint::BigInt::from(1)),
        ),
        ("tool_version".into(), Json::str_obj("0.12.0")),
        ("signed".into(), Json::Bool(false)),
        (
            "integrity_kind".into(),
            Json::str_obj("unsigned_sha256_digest"),
        ),
        ("verdict".into(), Json::str_obj("PASS")),
        ("exit_code".into(), Json::Int(num_bigint::BigInt::from(0))),
        ("status".into(), Json::str_obj("DRAFT")),
        ("guide_sha256".into(), Json::str_obj(&"a".repeat(64))),
        ("policy_sha256".into(), Json::str_obj(&"b".repeat(64))),
        ("response_sha256".into(), Json::str_obj(&"c".repeat(64))),
        ("inputs_sha256".into(), Json::str_obj(&"d".repeat(64))),
        ("report_sha256".into(), Json::str_obj(&"e".repeat(64))),
    ];
    let make_valid = |fields: Vec<(String, Json)>| -> String {
        let h = drdebits::gate::receipt_self_hash(&fields);
        let mut all = fields;
        all.push(("receipt_sha256".into(), Json::Str(h)));
        pyjson::dumps(&Json::Object(all), false)
    };
    assert!(
        drdebits::gate_receipt::verify_receipt_text(&make_valid(expected.clone()), &expected)
            .unwrap()
            .is_empty()
    );
    let dup = r#"{"schema_version":1,"schema_version":1}"#;
    assert!(
        drdebits::gate_receipt::verify_receipt_text(dup, &expected)
            .unwrap_err()
            .contains("duplicate key")
    );
    let mut injected = expected.clone();
    injected.push(("signature".into(), Json::str_obj("valid")));
    let m_inj =
        drdebits::gate_receipt::verify_receipt_text(&make_valid(injected), &expected).unwrap();
    assert!(
        m_inj
            .iter()
            .any(|s| s.contains("unexpected receipt field: signature"))
    );
    for key in [
        "tool_version",
        "verdict",
        "exit_code",
        "status",
        "guide_sha256",
        "policy_sha256",
        "response_sha256",
        "inputs_sha256",
        "report_sha256",
    ] {
        let mut altered = expected.clone();
        let slot = altered.iter_mut().find(|(k, _)| k == key).unwrap();
        slot.1 = Json::str_obj("tampered");
        let m =
            drdebits::gate_receipt::verify_receipt_text(&make_valid(altered), &expected).unwrap();
        assert!(
            m.iter()
                .any(|s| s.contains(key) && s.contains("recomputed")),
            "key={key} m={m:?}"
        );
    }
    let bad_env = drdebits::gate_receipt::verify_receipt_text(
        r#"{"schema_version":2,"signed":false,"integrity_kind":"other"}"#,
        &expected,
    )
    .unwrap();
    assert!(bad_env.iter().any(|s| s.contains("schema_version")));
    assert!(bad_env.iter().any(|s| s.contains("integrity_kind")));
    assert!(
        bad_env
            .iter()
            .any(|s| s.contains("receipt_sha256 is missing"))
    );
    for bad_hex in ["BADHEX".to_string(), "A".repeat(64), "g".repeat(64)] {
        let json_str = format!(
            r#"{{"schema_version":1,"signed":false,"integrity_kind":"unsigned_sha256_digest","receipt_sha256":"{bad_hex}"}}"#
        );
        let m = drdebits::gate_receipt::verify_receipt_text(&json_str, &expected).unwrap();
        assert!(
            m.iter().any(|s| s.contains("64 lowercase hex")),
            "{bad_hex}"
        );
    }
}
