// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: Apache-2.0

//! Tests for the SHA-256 attested calculator evaluation arm (`bench schedules`,
//! `bench calc`), `run.arm` / `run.schedules_sha256` grouping and separate
//! reporting of unanswered versus wrong values.

mod common;

use std::io::Write;
use std::process::{Command, Stdio};

use common::{key_rows, keys as load_keys, py, repo_root, run_in};
use drdebits::bench::{
    Arm, SCHEDULES_MANIFEST, eval_calc, is_sha256_hex, load_schedules, summarise,
};
use drdebits::pyjson::{self, Json};

const SCHEDULE_FILES: [&str; 5] = [
    SCHEDULES_MANIFEST,
    "benchmarks/payday-div7a/business-days.json",
    "benchmarks/payday-div7a/div7a-rates.json",
    "benchmarks/payg-medicare/schedule-1.json",
    "benchmarks/payg-medicare/medicare-levy-2025-26.json",
];

fn parsed(text: &str) -> Json {
    pyjson::loads(text).expect("valid JSON output")
}

/// Build an isolated checkout holding ONLY `benchmarks/schedules.json` and the
/// 4 answer-free schedule files, never `keys.json` or `questions.json`.
fn copy_schedules_tree() -> tempfile::TempDir {
    let tree = tempfile::tempdir().expect("tempdir");
    let root = repo_root();
    for rel in SCHEDULE_FILES {
        let dest = tree.path().join(rel);
        std::fs::create_dir_all(dest.parent().expect("parent")).expect("mkdir");
        std::fs::copy(root.join(rel), dest).expect("copy schedule");
    }
    tree
}

fn answers_doc(run_meta: &str, items: &[(String, String, String)]) -> Json {
    let entries: Vec<String> = items
        .iter()
        .map(|(id, value, cited)| {
            let auth = if cited.is_empty() {
                "[]".to_string()
            } else {
                format!("[{}]", pyjson::dumps(&Json::str_obj(cited), false))
            };
            format!(
                "{}: {{\"value\": {}, \"authorities\": {auth}}}",
                pyjson::dumps(&Json::str_obj(id), false),
                pyjson::dumps(&Json::str_obj(value), false),
            )
        })
        .collect();
    parsed(&format!(
        "{{\"run\": {{\"topic\": \"payday-div7a\", {run_meta}}}, \"answers\": {{{}}}}}",
        entries.join(", ")
    ))
}

fn blank_rows(rows: &[(String, String, String)]) -> Vec<(String, String, String)> {
    rows.iter()
        .map(|(id, _, _)| (id.clone(), String::new(), String::new()))
        .collect()
}

fn mixed_rows(rows: &[(String, String, String)]) -> Vec<(String, String, String)> {
    rows.iter()
        .enumerate()
        .map(|(i, (id, v, a))| match i {
            0 => (id.clone(), "0.00".into(), a.clone()),
            1 => (id.clone(), String::new(), String::new()),
            _ => (id.clone(), v.clone(), a.clone()),
        })
        .collect()
}

fn assert_calc_errors(cases: &[(&str, &str)]) {
    let tree = copy_schedules_tree();
    let root = py(tree.path());
    for &(req, expected) in cases {
        let err = eval_calc(&root, req).expect_err(req);
        assert!(err.contains(expected), "{req} -> {err}");
    }
}

#[test]
fn attested_schedules_verify_on_repo_and_cli_emits_text_and_json() {
    let root = repo_root();
    let manifest = load_schedules(&py(&root)).expect("load_schedules");
    assert!(is_sha256_hex(&manifest.schedules_sha256));
    assert_eq!(manifest.entries.len(), 4);
    assert!(!is_sha256_hex("short"));
    assert!(!is_sha256_hex(&"A".repeat(64)));

    let text = run_in(&root, &["bench", "schedules"], true);
    assert_eq!(text.code, 0, "{}", text.stderr);
    assert!(text.stdout.contains("4 attested schedule(s) verified"));
    assert!(text.stdout.contains(&manifest.schedules_sha256));

    let json = run_in(&root, &["bench", "schedules", "--json"], true);
    assert_eq!(json.code, 0, "{}", json.stderr);
    let payload = parsed(&json.stdout);
    assert_eq!(
        payload.get("schedules_sha256").and_then(Json::as_str),
        Some(manifest.schedules_sha256.as_str())
    );
    let Some(Json::Array(rows)) = payload.get("schedules") else {
        panic!("expected schedules array: {}", json.stdout);
    };
    assert_eq!(rows.len(), 4);
}

#[test]
fn schedules_manifest_rejects_tampering_and_bad_bytes() {
    let empty = tempfile::tempdir().expect("tempdir");
    assert!(
        load_schedules(&py(empty.path()))
            .expect_err("missing manifest")
            .contains(SCHEDULES_MANIFEST)
    );
    std::fs::create_dir_all(empty.path().join("benchmarks")).expect("mkdir");
    std::fs::write(empty.path().join(SCHEDULES_MANIFEST), [0xffu8]).expect("write");
    assert!(load_schedules(&py(empty.path())).is_err());
    std::fs::write(empty.path().join(SCHEDULES_MANIFEST), "{").expect("write");
    assert!(load_schedules(&py(empty.path())).is_err());

    let tampered = copy_schedules_tree();
    let target = tampered
        .path()
        .join("benchmarks/payday-div7a/div7a-rates.json");
    let orig = std::fs::read_to_string(&target).expect("read");
    std::fs::write(&target, orig.replace("8.77", "8.78")).expect("write");
    assert!(
        load_schedules(&py(tampered.path()))
            .expect_err("tampered")
            .contains("sha256 mismatch")
    );
    let cli = run_in(tampered.path(), &["bench", "schedules"], true);
    assert_eq!(cli.code, 2, "{}", cli.stderr);
}

#[test]
fn schedules_manifest_rejects_bad_schema_paths_and_duplicates() {
    let entry = |path: &str, sha: &str| {
        format!(
            r#"{{"schema_version":1,"schedules":[{{"id":"a","topic":"t","path":"{path}","sha256":"{sha}","as_at":"2026-01-01","operative_period":"p","citation":"c","source_url":"u"}}]}}"#
        )
    };
    let dummy = "a".repeat(64);
    for (body, expected) in [
        (
            r#"{"schema_version": 2, "schedules": []}"#.into(),
            "schema_version 2",
        ),
        (
            entry("benchmarks/payday-div7a/div7a-rates.json", "bad"),
            "64 lowercase hex characters",
        ),
        (
            entry("../README.md", &dummy),
            "not an allowed schedule path",
        ),
        (
            entry("benchmarks/payday-div7a/keys.json", &dummy),
            "not an allowed schedule path",
        ),
        (
            entry(r"benchmarks/payday-div7a\\keys.json", &dummy),
            "not an allowed schedule path",
        ),
        (
            entry("benchmarks/missing.json", &dummy),
            "benchmarks/missing.json",
        ),
    ] {
        let tree = copy_schedules_tree();
        std::fs::write(tree.path().join(SCHEDULES_MANIFEST), body).expect("write");
        let err = load_schedules(&py(tree.path())).expect_err(expected);
        assert!(err.contains(expected), "{expected} not in {err}");
    }
}

#[test]
fn schedules_manifest_rejects_duplicate_ids() {
    let dup = copy_schedules_tree();
    let raw = std::fs::read_to_string(dup.path().join(SCHEDULES_MANIFEST)).expect("read");
    std::fs::write(
        dup.path().join(SCHEDULES_MANIFEST),
        raw.replace("div7a-benchmark-rates", "payday-business-days"),
    )
    .expect("write");
    assert!(
        load_schedules(&py(dup.path()))
            .expect_err("duplicate")
            .contains("duplicate schedule id")
    );
}

#[test]
fn schedules_manifest_rejects_non_utf8_or_malformed_schedule_json() {
    for (bytes, expected) in [
        (&b"\xff"[..], "invalid utf-8"),
        (&b"{"[..], "benchmarks/bad.json"),
    ] {
        let tree = copy_schedules_tree();
        let digest = drdebits::builder::sha256_hex(bytes);
        std::fs::write(tree.path().join("benchmarks/bad.json"), bytes).expect("write");
        let manifest = format!(
            r#"{{"schema_version":1,"schedules":[{{"id":"bad","topic":"t","path":"benchmarks/bad.json","sha256":"{digest}","as_at":"2026-01-01","operative_period":"p","citation":"c","source_url":"u"}}]}}"#
        );
        std::fs::write(tree.path().join(SCHEDULES_MANIFEST), manifest).expect("write");
        let err = load_schedules(&py(tree.path())).expect_err(expected);
        assert!(err.contains(expected), "{expected} not in {err}");
    }
}

#[test]
fn eval_calc_covers_payday_and_div7a_without_reading_keys() {
    let tree = copy_schedules_tree();
    let root = py(tree.path());
    assert!(
        !tree
            .path()
            .join("benchmarks/payday-div7a/keys.json")
            .exists()
    );
    for (req, expected_result, expected_schedule) in [
        (
            r#"{"op": "business-days", "terms": [{"from": "2026-07-02", "days": 7}]}"#,
            "2026-07-13",
            "payday-business-days",
        ),
        (
            r#"{"op": "div7a-rate", "income_year": 2027}"#,
            "8.77",
            "div7a-benchmark-rates",
        ),
        (
            r#"{"op": "div7a-myr", "principal": "100000", "years": 7, "income_year": 2027}"#,
            "19715.97",
            "div7a-benchmark-rates",
        ),
        (
            r#"{"op": "div7a-myr", "principal": "100000", "years": 7, "rate": "0.0877", "places": 4}"#,
            "19715.9697",
            "div7a-benchmark-rates",
        ),
        (
            r#"{"op": "div7a-shortfall", "principal": "100000", "years": 7, "income_year": 2027, "paid": "15000"}"#,
            "4715.97",
            "div7a-benchmark-rates",
        ),
        (
            r#"{"op": "div7a-shortfall", "principal": "100000", "years": 7, "income_year": 2027, "paid": "25000"}"#,
            "0.00",
            "div7a-benchmark-rates",
        ),
    ] {
        let out = eval_calc(&root, req).expect(req);
        assert_eq!(out.result, expected_result, "{req}");
        assert_eq!(out.schedule_id, expected_schedule, "{req}");
    }
}

#[test]
fn eval_calc_covers_payg_and_medicare_without_reading_keys() {
    let tree = copy_schedules_tree();
    let root = py(tree.path());
    assert!(
        !tree
            .path()
            .join("benchmarks/payg-medicare/keys.json")
            .exists()
    );
    for (req, expected_result, expected_schedule) in [
        (
            r#"{"op": "payg-withholding", "scale": "2", "period": "monthly", "earnings": "5400.33", "offsets": "1365"}"#,
            "827.00",
            "payg-schedule-1-2026",
        ),
        (
            r#"{"op": "payg-withholding", "scale": "2", "period": "weekly", "earnings": "1333.45", "children": 5}"#,
            "219.00",
            "payg-schedule-1-2026",
        ),
        (
            r#"{"op": "payg-levy-adjustment", "scale": "2", "period": "weekly", "earnings": "1319.21", "children": 4}"#,
            "19.00",
            "payg-schedule-1-2026",
        ),
        (
            r#"{"op": "medicare-levy", "taxable_income": "29000", "tier": "individual"}"#,
            "98.90",
            "medicare-levy-2025-26",
        ),
        (
            r#"{"op": "medicare-levy", "taxable_income": "49700", "tier": "sapto", "spouse": {"taxable_income": "21700", "tier": "sapto"}}"#,
            "92.90",
            "medicare-levy-2025-26",
        ),
    ] {
        let out = eval_calc(&root, req).expect(req);
        assert_eq!(out.result, expected_result, "{req}");
        assert_eq!(out.schedule_id, expected_schedule, "{req}");
    }
}

#[test]
fn eval_calc_refuses_bad_shape_and_div7a_bounds() {
    assert_calc_errors(&[
        ("[]", "top level must be an object"),
        ("{bad", "calc request"),
        (r#"{"op": "unknown"}"#, "unknown op unknown"),
        (
            r#"{"op": "div7a-rate", "income_year": 2027, "extra": 1}"#,
            "unknown field extra",
        ),
        (
            r#"{"op": "div7a-rate", "income_year": 2025}"#,
            "not in the attested rate schedule",
        ),
        (
            r#"{"op": "div7a-myr", "principal": "100000", "years": 0, "rate": "0.08"}"#,
            "between 1 and 100",
        ),
        (
            r#"{"op": "div7a-myr", "principal": "100000", "years": 101, "rate": "0.08"}"#,
            "between 1 and 100",
        ),
        (
            r#"{"op": "div7a-myr", "principal": "100000", "years": 7, "rate": "0.08", "places": 13}"#,
            "at most 12",
        ),
    ]);
}

#[test]
fn eval_calc_refuses_div7a_percent_negative_and_rate_selection_errors() {
    assert_calc_errors(&[
        (
            r#"{"op": "div7a-myr", "principal": "100000", "years": 7, "rate": "8.77%"}"#,
            "is not a number",
        ),
        (
            r#"{"op": "div7a-myr", "principal": "-100", "years": 7, "rate": "0.08"}"#,
            "must not be negative",
        ),
        (
            r#"{"op": "div7a-myr", "principal": "100000", "years": 7, "rate": "0"}"#,
            "cannot be worked",
        ),
        (
            r#"{"op": "div7a-shortfall", "principal": "100000", "years": 7, "rate": "0", "paid": "0"}"#,
            "cannot be worked",
        ),
        (
            r#"{"op": "div7a-myr", "principal": "100000", "years": 7}"#,
            "give rate or income_year",
        ),
        (
            r#"{"op": "div7a-myr", "principal": "100000", "years": 7, "rate": "0.08", "income_year": 2027}"#,
            "not both",
        ),
    ]);
}

#[test]
fn eval_calc_refuses_bad_calendar_payg_and_medicare_inputs() {
    assert_calc_errors(&[
        (
            r#"{"op": "business-days", "terms": ["bad"]}"#,
            "each term must be an object",
        ),
        (
            r#"{"op": "business-days", "terms": [{"from": "2020-01-01", "days": 7}]}"#,
            "before the calendar's first complete day",
        ),
        (
            r#"{"op": "business-days", "terms": [{"from": "2027-08-25", "days": 10}]}"#,
            "past the calendar's last complete day",
        ),
        (
            r#"{"op": "business-days", "terms": [{"from": "9999-12-31", "days": 5}]}"#,
            "cannot be worked",
        ),
        (
            r#"{"op": "payg-withholding", "scale": "1", "period": "weekly", "earnings": "1000", "offsets": "500"}"#,
            "scales 2, 5 and 6",
        ),
        (
            r#"{"op": "payg-withholding", "scale": "2", "period": "weekly", "earnings": "400", "offsets": "100000"}"#,
            "cannot be worked",
        ),
        (
            r#"{"op": "medicare-levy", "taxable_income": "30000", "tier": "unknown"}"#,
            "unknown",
        ),
        (
            r#"{"op": "medicare-levy", "taxable_income": "49700", "tier": "sapto", "spouse": "bad"}"#,
            "spouse must be an object",
        ),
        (
            r#"{"op": "medicare-levy", "taxable_income": "30000", "tier": "individual", "spouse": {"taxable_income": "10000", "tier": "individual"}}"#,
            "has no family threshold",
        ),
        (
            r#"{"op": "medicare-levy", "taxable_income": "45000", "tier": "sapto", "spouse": {"taxable_income": "29000", "tier": "individual"}}"#,
            "ss 8(3) and 8(4)",
        ),
    ]);
}

#[test]
fn eval_calc_refuses_bad_schedule_rate_and_missing_schedule_entry() {
    let partial = copy_schedules_tree();
    let bad_rates = b"{\"benchmark_rates_percent\": {\"2027\": \"bad\"}}";
    let digest = drdebits::builder::sha256_hex(bad_rates);
    std::fs::write(partial.path().join("benchmarks/bad-rates.json"), bad_rates).expect("write");
    let manifest = format!(
        r#"{{"schema_version":1,"schedules":[{{"id":"div7a-benchmark-rates","topic":"payday-div7a","path":"benchmarks/bad-rates.json","sha256":"{digest}","as_at":"2026-01-01","operative_period":"p","citation":"c","source_url":"u"}}]}}"#
    );
    std::fs::write(partial.path().join(SCHEDULES_MANIFEST), manifest).expect("write");
    assert!(
        eval_calc(
            &py(partial.path()),
            r#"{"op": "div7a-myr", "principal": "100", "years": 7, "income_year": 2027}"#
        )
        .expect_err("bad schedule rate")
        .contains("invalid schedule rate")
    );
    assert!(
        eval_calc(
            &py(partial.path()),
            r#"{"op": "business-days", "terms": [{"from": "2026-07-02", "days": 7}]}"#
        )
        .expect_err("missing schedule")
        .contains("missing schedule payday-business-days")
    );
}

#[test]
fn bench_calc_cli_reads_file_and_stdin_and_fails_closed() {
    let root = repo_root();
    let dir = tempfile::tempdir().expect("tempdir");
    let req_path = dir.path().join("req.json");
    let body = r#"{"op": "div7a-rate", "income_year": 2027}"#;
    std::fs::write(&req_path, body).expect("write");
    let req_str = req_path.to_str().expect("utf8 path");

    let text = run_in(&root, &["bench", "calc", req_str], true);
    assert_eq!(text.code, 0, "{}", text.stderr);
    assert!(text.stdout.contains("result: 8.77"), "{}", text.stdout);

    let json = run_in(&root, &["bench", "calc", req_str, "--json"], true);
    assert_eq!(json.code, 0, "{}", json.stderr);
    assert_eq!(
        parsed(&json.stdout).get("result").and_then(Json::as_str),
        Some("8.77")
    );

    let pipe = |bytes: &[u8]| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_drdebits_build"))
            .current_dir(&root)
            .args(["bench", "calc", "-", "--json"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn");
        child
            .stdin
            .as_mut()
            .expect("stdin")
            .write_all(bytes)
            .expect("write");
        child.wait_with_output().expect("wait")
    };
    assert!(pipe(body.as_bytes()).status.success());
    assert_eq!(pipe(&[0xffu8]).status.code(), Some(2));
    assert_eq!(
        run_in(&root, &["bench", "calc", "no-such-request.json"], true).code,
        2
    );
}

fn arm_doc(arm: &str, digest: Option<&str>, rows: &[(String, String, String)]) -> Json {
    let meta = match digest {
        Some(sha) => format!(r#""model": "m", "arm": "{arm}", "schedules_sha256": "{sha}""#),
        None => format!(r#""model": "m", "arm": "{arm}""#),
    };
    answers_doc(&meta, rows)
}

#[test]
fn arms_group_separately_including_distinct_schedule_digests() {
    let digest = load_schedules(&py(&repo_root()))
        .expect("schedules")
        .schedules_sha256;
    let other = "0".repeat(64);
    let rows = key_rows("payday-div7a");
    let files = vec![
        (
            "guide.json".into(),
            arm_doc("guide-only", None, &blank_rows(&rows)),
        ),
        (
            "calc-a.json".into(),
            arm_doc("guide-plus-calculator", Some(&digest), &mixed_rows(&rows)),
        ),
        (
            "calc-b.json".into(),
            arm_doc("guide-plus-calculator", Some(&other), &rows),
        ),
        ("bare.json".into(), arm_doc("bare", None, &rows)),
    ];
    let report = summarise(&load_keys("payday-div7a"), &files).expect("summarise");
    let c = &report.conditions;
    assert_eq!(c.len(), 4);
    assert_eq!(
        (c[0].arm, c[0].unanswered, c[0].value_wrong),
        (Some(Arm::GuideOnly), rows.len(), 0)
    );
    assert_eq!(
        (c[1].arm, c[1].value_wrong, c[1].unanswered),
        (Some(Arm::GuidePlusCalculator), 1, 1)
    );
    assert_eq!(c[1].schedules_sha256.as_deref(), Some(digest.as_str()));
    assert_eq!(c[2].schedules_sha256.as_deref(), Some(other.as_str()));
    assert_eq!(c[3].arm, Some(Arm::Bare));
}

fn write_arm_files(digest: &str) -> (tempfile::TempDir, String, String) {
    let rows = key_rows("payday-div7a");
    let dir = tempfile::tempdir().expect("tempdir");
    let g = dir.path().join("guide.json");
    let c = dir.path().join("calc.json");
    std::fs::write(
        &g,
        pyjson::dumps(&arm_doc("guide-only", None, &blank_rows(&rows)), true),
    )
    .expect("w");
    std::fs::write(
        &c,
        pyjson::dumps(
            &arm_doc("guide-plus-calculator", Some(digest), &mixed_rows(&rows)),
            true,
        ),
    )
    .expect("w");
    let (gp, cp) = (g.to_str().expect("p").into(), c.to_str().expect("p").into());
    (dir, gp, cp)
}

#[test]
fn cli_score_and_runs_emit_unanswered_beside_wrong() {
    let root = repo_root();
    let digest = load_schedules(&py(&root))
        .expect("schedules")
        .schedules_sha256;
    let (_dir, gp, cp) = write_arm_files(&digest);

    let score = run_in(
        &root,
        &["bench", "score", "--topic", "payday-div7a", &cp, "--json"],
        true,
    );
    assert_eq!(score.code, 0, "{}", score.stderr);
    let sp = parsed(&score.stdout);
    let totals = sp.get("totals").expect("totals");
    assert_eq!(totals.get("value_wrong"), Some(&Json::Int(1.into())));
    assert_eq!(totals.get("unanswered"), Some(&Json::Int(1.into())));

    let runs = run_in(
        &root,
        &["bench", "runs", "--topic", "payday-div7a", &gp, &cp],
        true,
    );
    assert_eq!(runs.code, 0, "{}", runs.stderr);
    assert!(runs.stdout.contains("arm: guide-plus-calculator"));
    assert!(runs.stdout.contains(&format!("schedules_sha256: {digest}")));
    assert!(
        runs.stdout
            .contains("values: 0/31 correct, 0/31 wrong, 31/31 unanswered")
    );
    assert!(
        runs.stdout
            .contains("values: 29/31 correct, 1/31 wrong, 1/31 unanswered")
    );

    let rj = run_in(
        &root,
        &[
            "bench",
            "runs",
            "--topic",
            "payday-div7a",
            &gp,
            &cp,
            "--json",
        ],
        true,
    );
    assert_eq!(rj.code, 0, "{}", rj.stderr);
    assert!(rj.stdout.contains("\"arm\": \"guide-plus-calculator\""));
    assert!(rj.stdout.contains("\"unanswered\": 31"));
}

#[test]
fn summarise_rejects_invalid_arm_and_schedule_digest() {
    let rows = key_rows("payday-div7a");
    let keys = load_keys("payday-div7a");
    assert!(
        summarise(
            &keys,
            &[(
                "b.json".into(),
                answers_doc(r#""model": "m", "arm": "bogus""#, &rows)
            )]
        )
        .expect_err("bad arm")
        .contains("unknown arm bogus")
    );
    assert!(
        summarise(
            &keys,
            &[(
                "b.json".into(),
                answers_doc(r#""model": "m", "schedules_sha256": "not-hex""#, &rows)
            )]
        )
        .expect_err("bad sha")
        .contains("64 lowercase hex characters")
    );
}
