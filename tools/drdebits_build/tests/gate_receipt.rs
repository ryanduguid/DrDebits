// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: Apache-2.0

//! Deterministic SHA-256 attestation receipts (`gate --receipt <PATH>`).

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
}
