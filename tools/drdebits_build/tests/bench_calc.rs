// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: Apache-2.0

//! Calculator-assisted evaluation arm (`bench schedules`, `bench calc`),
//! SHA-256 schedule attestation, `run.arm` / `run.schedules_sha256` grouping
//! and separate reporting of blanks (`unanswered`) vs wrong answers
//! (`value_wrong`). Every answers file here is synthetic: no model ran.

mod common;

use std::io::Write;
use std::process::{Command, Stdio};

use common::{key_rows, keys as load_keys, py, repo_root, run_in};
use drdebits::bench::{self, Arm, SCHEDULES_MANIFEST, eval_calc, load_schedules};
use drdebits::builder;
use drdebits::pyjson::{self, Json};

fn parsed(body: &str) -> Json {
    pyjson::loads(body).unwrap()
}

fn copy_schedules_tree() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = repo_root();
    for rel in [
        "benchmarks/schedules.json",
        "benchmarks/payday-div7a/business-days.json",
        "benchmarks/payday-div7a/div7a-rates.json",
        "benchmarks/payg-medicare/schedule-1.json",
        "benchmarks/payg-medicare/medicare-levy-2025-26.json",
    ] {
        let dst = dir.path().join(rel);
        std::fs::create_dir_all(dst.parent().unwrap()).unwrap();
        std::fs::copy(root.join(rel), dst).unwrap();
    }
    dir
}

#[test]
fn attested_schedules_verify_on_repo_and_cli_emits_text_and_json() {
    let root = repo_root();
    let manifest = load_schedules(&py(&root)).expect("committed schedules verify");
    assert_eq!(manifest.entries.len(), 4);
    let raw = std::fs::read(root.join(SCHEDULES_MANIFEST)).unwrap();
    assert_eq!(manifest.schedules_sha256, builder::sha256_hex(&raw));

    let text = run_in(&root, &["bench", "schedules"], true);
    assert_eq!(text.code, 0, "{}", text.stderr);
    assert!(
        text.stdout
            .contains(&format!("schedules_sha256 {}", manifest.schedules_sha256)),
        "{}",
        text.stdout
    );
    assert!(text.stdout.contains("div7a-benchmark-rates (payday-div7a)"));
    assert!(
        text.stdout
            .contains("medicare-levy-2025-26 (payg-medicare)")
    );

    let json = run_in(&root, &["bench", "schedules", "--json"], true);
    assert_eq!(json.code, 0, "{}", json.stderr);
    let payload = parsed(&json.stdout);
    assert_eq!(
        payload.get("schedules_sha256").and_then(Json::as_str),
        Some(manifest.schedules_sha256.as_str())
    );
    let Some(Json::Array(rows)) = payload.get("schedules") else {
        panic!("{}", json.stdout);
    };
    assert_eq!(rows.len(), 4);
}

#[test]
fn schedules_verification_fails_closed_on_tampering_or_bad_manifest() {
    // Tampered schedule file fails SHA-256 check.
    let tampered = copy_schedules_tree();
    let rates = tampered
        .path()
        .join("benchmarks/payday-div7a/div7a-rates.json");
    let body = std::fs::read_to_string(&rates).unwrap();
    std::fs::write(&rates, body.replace("8.77", "9.99")).unwrap();
    let err = load_schedules(&py(tampered.path())).unwrap_err();
    assert!(err.contains("sha256 mismatch"), "{err}");

    // Missing manifest fails closed.
    let empty = tempfile::tempdir().unwrap();
    let err = load_schedules(&py(empty.path())).unwrap_err();
    assert!(err.contains(SCHEDULES_MANIFEST), "{err}");

    // Non-UTF8 manifest fails closed.
    let bad_utf8 = tempfile::tempdir().unwrap();
    let mp = bad_utf8.path().join(SCHEDULES_MANIFEST);
    std::fs::create_dir_all(mp.parent().unwrap()).unwrap();
    std::fs::write(&mp, [0xff, 0xfe]).unwrap();
    assert!(load_schedules(&py(bad_utf8.path())).is_err());

    // Invalid JSON manifest fails closed.
    std::fs::write(&mp, "{").unwrap();
    assert!(load_schedules(&py(bad_utf8.path())).is_err());

    // Duplicate id, path escape, bad sha256 hex, missing schedule file.
    for (manifest_body, expected) in [
        (
            r#"{"schedules": [
                {"id":"a","topic":"t","path":"benchmarks/payday-div7a/div7a-rates.json","sha256":"37a76e8c607e1404991636cb97d16003483d5cf56192e90fceba1fed96cbe864","as_at":"2026-11-06","operative_period":"p","citation":"c","source_url":"u"},
                {"id":"a","topic":"t","path":"benchmarks/payday-div7a/div7a-rates.json","sha256":"37a76e8c607e1404991636cb97d16003483d5cf56192e90fceba1fed96cbe864","as_at":"2026-11-06","operative_period":"p","citation":"c","source_url":"u"}
            ]}"#,
            "duplicate schedule id",
        ),
        (
            r#"{"schedules": [{"id":"a","topic":"t","path":"../README.md","sha256":"0000000000000000000000000000000000000000000000000000000000000000","as_at":"d","operative_period":"p","citation":"c","source_url":"u"}]}"#,
            "must stay inside benchmarks/",
        ),
        (
            r#"{"schedules": [{"id":"a","topic":"t","path":"benchmarks/x.json","sha256":"ABCDEF","as_at":"d","operative_period":"p","citation":"c","source_url":"u"}]}"#,
            "64 lower-case hex",
        ),
        (
            r#"{"schedules": [{"id":"a","topic":"t","path":"benchmarks/missing.json","sha256":"0000000000000000000000000000000000000000000000000000000000000000","as_at":"d","operative_period":"p","citation":"c","source_url":"u"}]}"#,
            "benchmarks/missing.json",
        ),
    ] {
        let dir = copy_schedules_tree();
        std::fs::write(dir.path().join(SCHEDULES_MANIFEST), manifest_body).unwrap();
        let err = load_schedules(&py(dir.path())).unwrap_err();
        assert!(err.contains(expected), "{err}");
    }
}

#[test]
fn eval_calc_covers_all_operations_without_reading_keys() {
    // Copy ONLY schedules (NO keys.json, NO questions.json, NO engine-check.json)
    // to prove `bench calc` is strictly answer-free.
    let dir = copy_schedules_tree();
    let root = py(dir.path());

    let bd = eval_calc(
        &root,
        r#"{"op": "business-days", "terms": [{"from": "2026-07-09", "days": 20}, {"from": "2026-07-23", "days": 7}]}"#,
    )
    .unwrap();
    assert_eq!(bd.result, "2026-08-07");
    assert_eq!(bd.schedule_id, "payday-business-days");

    let rate = eval_calc(&root, r#"{"op": "div7a-rate", "income_year": 2027}"#).unwrap();
    assert_eq!(rate.result, "8.77");

    let myr_by_year = eval_calc(
        &root,
        r#"{"op": "div7a-myr", "principal": "100000", "income_year": 2027, "years": 7}"#,
    )
    .unwrap();
    assert_eq!(myr_by_year.result, "19715.97");

    let myr_explicit = eval_calc(
        &root,
        r#"{"op": "div7a-myr", "principal": "55000", "rate": "0.0595", "years": 7, "places": 0}"#,
    )
    .unwrap();
    assert_eq!(myr_explicit.result, "9835");

    let shortfall = eval_calc(
        &root,
        r#"{"op": "div7a-shortfall", "principal": "100000", "income_year": 2027, "years": 7, "paid": "15000"}"#,
    )
    .unwrap();
    assert_eq!(shortfall.result, "4715.97");

    let payg = eval_calc(
        &root,
        r#"{"op": "payg-withholding", "scale": "2", "period": "monthly", "earnings": "5400.33", "offsets": "1365"}"#,
    )
    .unwrap();
    assert_eq!(payg.result, "827.00");

    let payg_adj = eval_calc(
        &root,
        r#"{"op": "payg-withholding", "scale": "2", "period": "weekly", "earnings": "1333.45", "children": 5}"#,
    )
    .unwrap();
    assert_eq!(payg_adj.result, "219.00");

    let wla = eval_calc(
        &root,
        r#"{"op": "payg-levy-adjustment", "scale": "2", "period": "weekly", "earnings": "1319.21", "children": 4}"#,
    )
    .unwrap();
    assert_eq!(wla.result, "19.00");

    let ml_single = eval_calc(
        &root,
        r#"{"op": "medicare-levy", "taxable_income": "29000", "tier": "individual"}"#,
    )
    .unwrap();
    assert_eq!(ml_single.result, "98.90");

    let ml_family = eval_calc(
        &root,
        r#"{"op": "medicare-levy", "taxable_income": "49700", "tier": "sapto", "spouse": {"taxable_income": "21700", "tier": "sapto"}}"#,
    )
    .unwrap();
    assert_eq!(ml_family.result, "92.90");
}

#[test]
fn eval_calc_refuses_invalid_inputs_and_out_of_range_requests() {
    let dir = copy_schedules_tree();
    let root = py(dir.path());
    for (req, expected) in [
        ("{", "calc request"),
        ("[]", "top level must be an object"),
        (r#"{"op": "mystery"}"#, "unknown op mystery"),
        (
            r#"{"op": "business-days", "terms": [{"from": "2026-07-09", "days": 7}], "extra": 1}"#,
            "unknown field extra",
        ),
        (
            r#"{"op": "business-days", "terms": ["not-obj"]}"#,
            "each term must be an object",
        ),
        (
            r#"{"op": "business-days", "terms": [{"from": "2025-01-01", "days": 7}]}"#,
            "before the calendar's first complete day",
        ),
        (
            r#"{"op": "business-days", "terms": [{"from": "2027-08-30", "days": 7}]}"#,
            "past the calendar's last complete day",
        ),
        (
            r#"{"op": "div7a-rate", "income_year": 2025}"#,
            "not in the attested rate schedule",
        ),
        (
            r#"{"op": "div7a-myr", "principal": "100000", "years": 0, "income_year": 2027}"#,
            "years must be at least 1",
        ),
        (
            r#"{"op": "div7a-myr", "principal": "100000", "years": 7, "rate": "0.0877", "income_year": 2027}"#,
            "give rate or income_year, not both",
        ),
        (
            r#"{"op": "div7a-myr", "principal": "100000", "years": 7}"#,
            "give rate or income_year",
        ),
        (
            r#"{"op": "div7a-myr", "principal": "100000", "years": 7, "rate": "0"}"#,
            "rate and term cannot be worked",
        ),
        (
            r#"{"op": "div7a-shortfall", "principal": "100000", "years": 0, "paid": "0", "income_year": 2027}"#,
            "years must be at least 1",
        ),
        (
            r#"{"op": "div7a-shortfall", "principal": "100000", "years": 7, "paid": "0", "rate": "0"}"#,
            "rate and term cannot be worked",
        ),
        (
            r#"{"op": "payg-withholding", "scale": "1", "period": "weekly", "earnings": "1000", "offsets": "500"}"#,
            "scales 2, 5 and 6",
        ),
        (
            r#"{"op": "payg-withholding", "scale": "2", "period": "weekly", "earnings": "400", "offsets": "100000"}"#,
            "net withholding cannot be negative",
        ),
        (
            r#"{"op": "medicare-levy", "taxable_income": "30000", "tier": "unknown"}"#,
            "unknown tier unknown",
        ),
        (
            r#"{"op": "medicare-levy", "taxable_income": "49700", "tier": "sapto", "spouse": "bad"}"#,
            "spouse must be an object",
        ),
        (
            r#"{"op": "medicare-levy", "taxable_income": "49700", "tier": "sapto", "spouse": {"taxable_income": "21700", "tier": "unknown"}}"#,
            "unknown spouse tier unknown",
        ),
        (
            r#"{"op": "medicare-levy", "taxable_income": "45000", "tier": "sapto", "spouse": {"taxable_income": "29000", "tier": "individual"}}"#,
            "ss 8(3) and 8(4)",
        ),
    ] {
        let err = eval_calc(&root, req).unwrap_err();
        assert!(err.contains(expected), "{req} -> {err}");
    }

    // Missing schedule entry in manifest fails closed for the op needing it.
    let partial = copy_schedules_tree();
    let partial_manifest = r#"{"schedules": [{"id":"payday-business-days","topic":"payday-div7a","path":"benchmarks/payday-div7a/business-days.json","sha256":"5631192627bf77b995177fb787d3243795b15e03fda83c352b96433be13caebb","as_at":"2026-08-15","operative_period":"p","citation":"c","source_url":"u"}]}"#;
    std::fs::write(partial.path().join(SCHEDULES_MANIFEST), partial_manifest).unwrap();
    let err = eval_calc(
        &py(partial.path()),
        r#"{"op": "div7a-rate", "income_year": 2027}"#,
    )
    .unwrap_err();
    assert!(
        err.contains("missing schedule div7a-benchmark-rates"),
        "{err}"
    );
}

#[test]
fn bench_calc_cli_reads_file_and_stdin_and_emits_text_and_json() {
    let root = repo_root();
    let dir = tempfile::tempdir().unwrap();
    let req_path = dir.path().join("req.json");
    let body = r#"{"op": "div7a-rate", "income_year": 2027}"#;
    std::fs::write(&req_path, body).unwrap();
    let req_str = req_path.to_str().unwrap();

    let text = run_in(&root, &["bench", "calc", req_str], true);
    assert_eq!(text.code, 0, "{}", text.stderr);
    assert!(text.stdout.contains("op: div7a-rate"), "{}", text.stdout);
    assert!(text.stdout.contains("result: 8.77"), "{}", text.stdout);
    assert!(
        text.stdout.contains("schedules_sha256: "),
        "{}",
        text.stdout
    );

    let json = run_in(&root, &["bench", "calc", req_str, "--json"], true);
    assert_eq!(json.code, 0, "{}", json.stderr);
    let payload = parsed(&json.stdout);
    assert_eq!(payload.get("status").and_then(Json::as_str), Some("OK"));
    assert_eq!(payload.get("result").and_then(Json::as_str), Some("8.77"));

    // Read from stdin (`-`).
    let mut child = Command::new(env!("CARGO_BIN_EXE_drdebits_build"))
        .current_dir(&root)
        .args(["bench", "calc", "-", "--json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(body.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdin_payload = parsed(&String::from_utf8(out.stdout).unwrap());
    assert_eq!(
        stdin_payload.get("result").and_then(Json::as_str),
        Some("8.77")
    );

    // Missing file fails closed with exit 2.
    let missing = run_in(&root, &["bench", "calc", "no-such-request.json"], true);
    assert_eq!(missing.code, 2);
}

#[test]
fn arms_group_separately_and_report_blanks_distinct_from_wrong_values() {
    let root = repo_root();
    let manifest = load_schedules(&py(&root)).unwrap();
    let digest = manifest.schedules_sha256;
    let rows = key_rows("payday-div7a");
    let (_, val1, auth1) = rows.iter().find(|r| r.0 == "D7A-001").unwrap();

    // 1. Bare arm: 1 wrong, 30 unanswered.
    let bare = format!(
        r#"{{"run": {{"model": "model-x", "arm": "bare"}}, "answers": {{"D7A-001": {{"value": "999", "authorities": ["{auth1}"]}}}}}}"#
    );
    // 2. Guide-only arm: 0 wrong, 31 unanswered (fail-closed abstention).
    let guide_only =
        r#"{"run": {"model": "model-x", "arm": "guide-only"}, "answers": {}}"#.to_string();
    // 3. Guide-plus-calculator arm with attested schedules_sha256: 1 right, 0 wrong, 30 unanswered.
    let calc_arm = format!(
        r#"{{"run": {{"model": "model-x", "arm": "guide-plus-calculator", "schedules_sha256": "{digest}"}}, "answers": {{"D7A-001": {{"value": "{val1}", "authorities": ["{auth1}"]}}}}}}"#
    );

    let keys = load_keys("payday-div7a");
    let report = bench::summarise(
        &keys,
        &[
            ("bare.json".into(), parsed(&bare)),
            ("guide.json".into(), parsed(&guide_only)),
            ("calc.json".into(), parsed(&calc_arm)),
        ],
    )
    .unwrap();
    assert_eq!(report.conditions.len(), 3);
    assert_eq!(report.conditions[0].label, "model-x [bare]");
    assert_eq!(report.conditions[0].arm, Some(Arm::Bare));
    assert_eq!(
        (
            report.conditions[0].value_correct,
            report.conditions[0].value_wrong,
            report.conditions[0].unanswered,
        ),
        (0, 1, 30)
    );
    assert_eq!(report.conditions[1].label, "model-x [guide-only]");
    assert_eq!(report.conditions[1].arm, Some(Arm::GuideOnly));
    assert_eq!(
        (
            report.conditions[1].value_correct,
            report.conditions[1].value_wrong,
            report.conditions[1].unanswered,
        ),
        (0, 0, 31)
    );
    assert_eq!(
        report.conditions[2].label,
        "model-x [guide-plus-calculator]"
    );
    assert_eq!(report.conditions[2].arm, Some(Arm::GuidePlusCalculator));
    assert_eq!(
        report.conditions[2].schedules_sha256.as_deref(),
        Some(digest.as_str())
    );
    assert_eq!(
        (
            report.conditions[2].value_correct,
            report.conditions[2].value_wrong,
            report.conditions[2].unanswered,
        ),
        (1, 0, 30)
    );

    // CLI text and JSON emit arm, schedules_sha256 and separate values breakdown.
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, body: &str| {
        let p = dir.path().join(name);
        std::fs::write(&p, body).unwrap();
        p.to_str().unwrap().to_string()
    };
    let f_bare = write("bare.json", &bare);
    let f_guide = write("guide.json", &guide_only);
    let f_calc = write("calc.json", &calc_arm);

    let text = run_in(&root, &["bench", "runs", &f_bare, &f_guide, &f_calc], true);
    assert_eq!(text.code, 0, "{}", text.stderr);
    assert!(text.stdout.contains("arm: guide-only"), "{}", text.stdout);
    assert!(
        text.stdout
            .contains("values: 0/31 correct, 0/31 wrong, 31/31 unanswered"),
        "{}",
        text.stdout
    );
    assert!(
        text.stdout
            .contains("values: 0/31 correct, 1/31 wrong, 30/31 unanswered"),
        "{}",
        text.stdout
    );
    assert!(
        text.stdout.contains(&format!("schedules_sha256: {digest}")),
        "{}",
        text.stdout
    );

    let json = run_in(
        &root,
        &["bench", "runs", &f_bare, &f_guide, &f_calc, "--json"],
        true,
    );
    assert_eq!(json.code, 0, "{}", json.stderr);
    let payload = parsed(&json.stdout);
    let Some(Json::Array(conds)) = payload.get("conditions") else {
        panic!("{}", json.stdout);
    };
    assert_eq!(
        conds[1].get("arm").and_then(Json::as_str),
        Some("guide-only")
    );
    assert_eq!(conds[1].get("value_wrong"), Some(&Json::Int(0.into())));
    assert_eq!(conds[1].get("unanswered"), Some(&Json::Int(31.into())));
    assert_eq!(
        conds[2].get("schedules_sha256").and_then(Json::as_str),
        Some(digest.as_str())
    );

    // `bench score --json` also reports value_wrong and unanswered on era slices.
    let score_json = run_in(&root, &["bench", "score", &f_guide, "--json"], true);
    assert_eq!(score_json.code, 0, "{}", score_json.stderr);
    let sp = parsed(&score_json.stdout);
    let post = sp
        .get("eras")
        .and_then(|e| e.get("post-1-Jul-2026"))
        .unwrap();
    assert_eq!(post.get("value_wrong"), Some(&Json::Int(0.into())));
    assert!(post.get("unanswered").is_some());

    // Invalid arm or malformed schedules_sha256 is refused.
    for (run, expected) in [
        (r#"{"arm": "invalid"}"#, "unknown arm invalid"),
        (r#"{"schedules_sha256": "deadbeef"}"#, "64 lower-case hex"),
    ] {
        let body = format!(r#"{{"run": {run}, "answers": {{}}}}"#);
        let err = bench::read_run(&parsed(&body)).unwrap_err();
        assert!(err.contains(expected), "{err}");
    }
}
