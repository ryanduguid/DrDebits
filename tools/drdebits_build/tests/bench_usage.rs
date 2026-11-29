// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: Apache-2.0

//! `bench score --pass-k` and `bench compare --usage`. Every answers file,
//! model name, token count, timing and price here is made up: no model wrote
//! any of it.

mod common;

use std::path::Path;

use common::{py, repo_root, run_in};
use drdebits::bench::{self, PassK};
use drdebits::pyjson::{self, Json};

const TOPIC: &str = "payday-div7a";

fn keys() -> Vec<bench::Key> {
    bench::load_keys(&py(&repo_root()), TOPIC).unwrap()
}

/// Each key's id, value and first listed section, from `keys.json`.
fn key_rows() -> Vec<(String, String, String)> {
    let path = repo_root().join("benchmarks").join(TOPIC).join("keys.json");
    let payload = pyjson::loads(&std::fs::read_to_string(path).unwrap()).unwrap();
    let Some(Json::Array(rows)) = payload.get("keys") else {
        panic!("keys")
    };
    rows.iter()
        .map(|k| {
            let field = |f: &str| k.get(f).and_then(Json::as_str).unwrap().to_string();
            let Some(Json::Array(cited)) = k.get("authorities") else {
                panic!("authorities")
            };
            (
                field("id"),
                field("value"),
                cited[0].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

/// An answers file answering every question right on value and authority,
/// except the `wrong` positions (answered with a wrong value) and the
/// `left_out` positions (no entry at all).
fn trial(wrong: &[usize], left_out: &[usize]) -> String {
    let entries: Vec<String> = key_rows()
        .iter()
        .enumerate()
        .filter(|(i, _)| !left_out.contains(i))
        .map(|(i, (id, value, cited))| {
            let value = if wrong.contains(&i) { "not it" } else { value };
            format!("\"{id}\": {{\"value\": \"{value}\", \"authorities\": [\"{cited}\"]}}")
        })
        .collect();
    format!("{{\"answers\": {{{}}}}}", entries.join(", "))
}

fn scored(body: &str) -> (Json, Vec<bench::Scored>) {
    let file = pyjson::loads(body).unwrap();
    let marks = bench::score(&keys(), &file).unwrap();
    (file, marks)
}

fn write(dir: &Path, name: &str, body: &str) -> String {
    let path = dir.join(name);
    std::fs::write(&path, body).unwrap();
    path.to_str().unwrap().to_string()
}

#[test]
fn pass_k_counts_questions_passed_in_every_trial_and_refuses_too_few() {
    let files = [trial(&[], &[]), trial(&[0], &[]), trial(&[0, 1], &[])].map(|b| scored(&b));

    // 29 of 31 questions pass in all 3 trials.
    assert_eq!(
        bench::pass_k(&keys(), &files, 3).unwrap(),
        PassK {
            k: 3,
            share: "0.9355".into(),
            questions: 31,
            fewest_trials: 3,
            most_trials: 3,
        }
    );
    // With k = 2, the first question passes 1 of 3 trials, so none of its 3
    // pairs passes, and the second passes 2, so 1 pair does: (29 + 1/3) / 31.
    assert_eq!(bench::pass_k(&keys(), &files, 2).unwrap().share, "0.9462");
    assert_eq!(
        bench::pass_k(&keys(), &files, 4).unwrap_err(),
        "pass^4 needs 4 answers files and 3 were given"
    );

    // A question a file leaves out is a failed trial of it. With k = 2, the
    // sixth question passes 1 of 2 trials, so its one pair fails: 30 / 31.
    let short = [trial(&[], &[]), trial(&[], &[5])].map(|b| scored(&b));
    assert_eq!(bench::pass_k(&keys(), &short, 2).unwrap().share, "0.9677");
    // With k = 1 it counts 1/2: (30 + 1/2) / 31 = 61/62 = 0.98387.
    let once = bench::pass_k(&keys(), &short, 1).unwrap();
    assert_eq!(
        (once.share.as_str(), once.fewest_trials, once.most_trials),
        ("0.9839", 2, 2)
    );
}

#[test]
fn bench_score_prints_pass_k_beside_the_single_trial_score() {
    let root = repo_root();
    let dir = tempfile::tempdir().unwrap();
    let files = [
        write(dir.path(), "t1.json", &trial(&[], &[])),
        write(dir.path(), "t2.json", &trial(&[0], &[])),
        write(dir.path(), "t3.json", &trial(&[0, 1], &[3])),
    ];
    let args = |extra: &[&str]| {
        let mut all = vec!["bench", "score"];
        all.extend(files.iter().map(String::as_str));
        all.extend(extra);
        run_in(&root, &all, true)
    };

    // Question 0 passes 1 of 3 trials (no pair passes), question 1 passes 2
    // and question 3, left out of t3, passes 2 (1 of the 3 pairs each); the
    // other 28 pass all 3. pass^2 = (28 + 1/3 + 1/3) / 31 = 86/93 = 0.92473.
    let text = args(&["--pass-k", "2"]);
    assert_eq!(text.code, 0, "{}", text.stderr);
    assert!(
        text.stdout.ends_with(
            "correct value and authority on every repeat: 28\n\
             pass^2: 0.9247 of 31 questions met every criterion in all 2 trials \
             (3 trials of each question; each question counts every set of 2 of its trials)\n"
        ),
        "{}",
        text.stdout
    );
    // pass^1 = (28 + 1/3 + 2/3 + 2/3) / 31 = 89/93 = 0.95699.
    let same = args(&["--pass-k", "1"]);
    assert!(
        same.stdout.ends_with(
            "pass^1: 0.9570 of 31 questions met every criterion in all 1 trials \
             (3 trials of each question; each question counts every set of 1 of its trials)\n"
        ),
        "{}",
        same.stdout
    );

    let json = args(&["--pass-k", "2", "--json"]);
    assert_eq!(json.code, 0, "{}", json.stderr);
    let payload = pyjson::loads(&json.stdout).unwrap();
    let pass = payload.get("pass_k").unwrap();
    for (field, want) in [
        ("k", Json::Int(2.into())),
        ("share", Json::Str("0.9247".into())),
        ("questions", Json::Int(31.into())),
        ("fewest_trials", Json::Int(3.into())),
        ("most_trials", Json::Int(3.into())),
    ] {
        assert_eq!(pass.get(field), Some(&want), "{field}");
    }

    // pass^3 counts only the 28 questions passed in all 3 files: 28/31.
    let all = args(&["--pass-k", "3"]);
    assert!(
        all.stdout.ends_with(
            "pass^3: 0.9032 of 31 questions met every criterion in all 3 trials \
             (3 trials of each question)\n"
        ),
        "{}",
        all.stdout
    );
    let refused = args(&["--pass-k", "4"]);
    assert_eq!(refused.code, 2);
    assert!(
        refused
            .stderr
            .contains("pass^4 needs 4 answers files and 3 were given"),
        "{}",
        refused.stderr
    );
    let zero = args(&["--pass-k", "0"]);
    assert_eq!(zero.code, 2, "{}", zero.stderr);

    let one = run_in(&root, &["bench", "score", &files[0], "--pass-k", "1"], true);
    assert!(
        one.stdout.ends_with(
            "pass^1: 1.0000 of 31 questions met every criterion in all 1 trials (1 trials of each question)\n"
        ),
        "{}",
        one.stdout
    );
    let one_json = run_in(
        &root,
        &["bench", "score", &files[0], "--pass-k", "1", "--json"],
        true,
    );
    let payload = pyjson::loads(&one_json.stdout).unwrap();
    assert_eq!(
        payload.get("pass_k").and_then(|p| p.get("share")),
        Some(&Json::Str("1.0000".into()))
    );
}

/// An answers file whose `run.model` is `model`, answering the first 2
/// questions right with the given extra fields.
fn recorded(model: Option<&str>, first: &str, second: &str) -> String {
    let rows = key_rows();
    let answer = |i: usize, extra: &str| {
        let (id, value, cited) = &rows[i];
        format!("\"{id}\": {{\"value\": \"{value}\", \"authorities\": [\"{cited}\"]{extra}}}")
    };
    let run = model.map_or(String::new(), |m| {
        format!("\"run\": {{\"model\": \"{m}\"}}, ")
    });
    format!(
        "{{{run}\"answers\": {{{}, {}}}}}",
        answer(0, first),
        answer(1, second)
    )
}

#[test]
fn compare_usage_prices_each_answer_and_never_shows_a_missing_figure_as_zero() {
    let root = repo_root();
    let dir = tempfile::tempdir().unwrap();
    let ids: Vec<String> = key_rows().into_iter().map(|r| r.0).collect();
    let pricing = write(
        dir.path(),
        "pricing.json",
        r#"{"as_of": "2026-11-29", "models": [{"name": "model-a", "input_per_million": "3.00", "output_per_million": "15.00"}]}"#,
    );
    let a = write(
        dir.path(),
        "a.json",
        &recorded(
            Some("model-a"),
            r#", "input_tokens": 1000, "output_tokens": 200, "latency_ms": 1500"#,
            r#", "input_tokens": 2000, "output_tokens": 100, "latency_ms": 900"#,
        ),
    );
    let b = write(
        dir.path(),
        "b.json",
        &recorded(
            Some("model-z"),
            r#", "input_tokens": 1000, "output_tokens": 200"#,
            "",
        ),
    );
    let run = |args: &[&str]| {
        let mut all = vec!["bench", "compare"];
        all.extend(args);
        run_in(&root, &all, true)
    };

    let priced = run(&["--a", &a, "--b", &b, "--usage", "--pricing", &pricing]);
    assert_eq!(priced.code, 0, "{}", priced.stderr);
    let usage = priced.stdout.split_once("usage: ").unwrap().1;
    assert_eq!(
        usage,
        format!(
            "prices as of 2026-11-29 from the pricing file; a figure an answers file does not record reads not recorded\n\
             a repeat 1: {a}; model model-a; $3.00 input and $15.00 output per million tokens\n\
             a repeat 1 {}: cost $0.006 USD, latency 1500 ms\n\
             a repeat 1 {}: cost $0.0075 USD, latency 900 ms\n\
             a total over 2 answers: cost $0.0135 USD, latency 2400 ms\n\
             b repeat 1: {b}; model model-z; no price for model model-z\n\
             b repeat 1 {}: cost not recorded, latency not recorded\n\
             b repeat 1 {}: cost not recorded, latency not recorded\n\
             b total over 2 answers: cost not recorded (2 of 2 answers lack it), latency not recorded (2 of 2 answers lack it)\n",
            ids[0], ids[1], ids[0], ids[1]
        )
    );

    // No price table, no run.model and no answers: still never 0.
    let bare = write(dir.path(), "bare.json", r#"{"answers": {}}"#);
    let unpriced = run(&["--a", &a, "--b", &bare, "--usage"]);
    assert_eq!(unpriced.code, 0, "{}", unpriced.stderr);
    let out = &unpriced.stdout;
    for line in [
        "usage: no pricing file; ".to_string(),
        format!("a repeat 1: {a}; model model-a; price not recorded\n"),
        format!(
            "a repeat 1 {}: cost not recorded, latency 1500 ms\n",
            ids[0]
        ),
        "a total over 2 answers: cost not recorded (2 of 2 answers lack it), latency 2400 ms\n"
            .to_string(),
        format!("b repeat 1: {bare}; model not recorded; price not recorded\n"),
        "b total over 0 answers: cost not recorded, latency not recorded\n".to_string(),
    ] {
        assert!(out.contains(&line), "{line}\n{out}");
    }

    // A total over answers that only partly record a figure is no total, and
    // a cost below a millionth of a dollar is shown in full.
    let tiny = write(
        dir.path(),
        "tiny.json",
        r#"{"as_of": "2026-11-29", "models": [{"name": "model-a", "input_per_million": "0.01", "output_per_million": "0.01"}, {"name": "model-fine", "input_per_million": "0.0000000000000000000000000000000000001", "output_per_million": "0"}]}"#,
    );
    let fine = write(
        dir.path(),
        "fine.json",
        &recorded(
            Some("model-fine"),
            r#", "input_tokens": 1, "output_tokens": 0"#,
            "",
        ),
    );
    let mixed = write(
        dir.path(),
        "mixed.json",
        &recorded(
            Some("model-a"),
            r#", "input_tokens": 1, "output_tokens": 0, "latency_ms": 5"#,
            r#", "input_tokens": 1"#,
        ),
    );
    let partial = run(&["--a", &fine, "--b", &mixed, "--usage", "--pricing", &tiny]);
    assert_eq!(partial.code, 0, "{}", partial.stderr);
    for line in [
        format!(
            "a repeat 1 {}: cost $0.{}1 USD, latency not recorded
",
            ids[0],
            "0".repeat(42)
        ),
        format!("b repeat 1: {mixed}; model model-a; $0.01 input and $0.01 output per million tokens
"),
        format!("b repeat 1 {}: cost $0.00000001 USD, latency 5 ms
", ids[0]),
        "b total over 2 answers: cost not recorded (1 of 2 answers lack it), latency not recorded (1 of 2 answers lack it)
".to_string(),
    ] {
        assert!(partial.stdout.contains(&line), "{line}
{}", partial.stdout);
    }

    // Without --usage nothing changes.
    let plain = run(&["--a", &a, "--b", &b]);
    assert!(!plain.stdout.contains("usage:"), "{}", plain.stdout);

    let undated = write(
        dir.path(),
        "undated.json",
        r#"{"models": [{"name": "model-a", "input_per_million": "3.00", "output_per_million": "15.00"}]}"#,
    );
    let refused = run(&["--a", &a, "--b", &b, "--usage", "--pricing", &undated]);
    assert_eq!(refused.code, 2);
    assert!(
        refused
            .stderr
            .contains("as_of is needed for bench compare: the date the prices were read"),
        "{}",
        refused.stderr
    );
    let alone = run(&["--a", &a, "--b", &b, "--pricing", &pricing]);
    assert_eq!(alone.code, 2, "{}", alone.stderr);
}

#[test]
fn an_answer_records_usage_only_as_whole_numbers_and_pricing_dates_are_dates() {
    for (extra, field) in [
        (r#", "latency_ms": "fast""#, "latency_ms"),
        (r#", "input_tokens": -1"#, "input_tokens"),
        (r#", "output_tokens": 1.5"#, "output_tokens"),
    ] {
        let body = recorded(None, extra, "");
        let error = bench::score(&keys(), &pyjson::loads(&body).unwrap()).unwrap_err();
        assert!(
            error.ends_with(&format!("{field} must be a whole number")),
            "{error}"
        );
    }

    let dated = bench::load_pricing(
        r#"{"as_of": "2026-11-29", "models": [{"name": "m", "input_per_million": "1", "output_per_million": "2"}]}"#,
    )
    .unwrap();
    assert_eq!(dated.as_of.unwrap().isoformat(), "2026-11-29");
    for (bad, expected) in [
        (
            r#"{"as_of": "29 November", "models": [{"name": "m", "input_per_million": "1", "output_per_million": "2"}]}"#,
            "pricing file: as_of: 29 November is not a date",
        ),
        (
            r#"{"as_of": 2026, "models": [{"name": "m", "input_per_million": "1", "output_per_million": "2"}]}"#,
            "pricing file: as_of must be text",
        ),
    ] {
        assert_eq!(bench::load_pricing(bad).unwrap_err(), expected);
    }
}
