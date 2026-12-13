use super::*;

#[test]
fn reads_only_the_expected_evidence_shape() {
    assert_eq!(parse_evidence(&b" []\n"[..], '[').unwrap(), json!([]));
    assert_eq!(parse_evidence(&b"{}"[..], '{').unwrap(), json!({}));
    for invalid in [&b"{}"[..], b"[", b"[] extra", b"null", b"[\xff]"] {
        assert!(parse_evidence(invalid, '[').is_err());
    }
    assert!(read("../outcomes.json").is_err());
}

const OK: &str = "test probe ... ok\ntest result: ok. 1 passed; 0 failed;";
const CAUGHT: &str =
    "test probe ... FAILED\nthread 'probe' panicked at src/lib.rs:1:1:\ntest result: FAILED.";
const BAD_BUILD: &str = "error[E0308]: mismatched types\n --> src/lib.rs:5:1";
const TIMEOUT: &str = "test probe ... ";

fn fixture(counts: [usize; 4]) -> (Value, Value) {
    let [caught, missed, timeout, unviable] = counts;
    let build = json!({"phase":"Build","process_status":"Success","argv":["cargo","test","--no-run","--package=demo@1.0.0","--locked"]});
    let test = json!({"phase":"Test","process_status":"Success","argv":["cargo","test","--package=demo@1.0.0","--locked"]});
    let mut rows =
        vec![json!({"scenario":"Baseline","summary":"Success","phase_results":[build,test]})];
    let mut plan = Vec::new();
    for (kind, n) in ["CaughtMutant", "MissedMutant", "Timeout", "Unviable"]
        .into_iter()
        .zip(counts)
    {
        for _ in 0..n {
            let m = json!({"name":format!("mutation {}", plan.len()),"file":"src/lib.rs","package":"demo"});
            let mut phases = json!([build, test]);
            match kind {
                "CaughtMutant" => phases[1]["process_status"] = json!({"Failure":101}),
                "Timeout" => phases[1]["process_status"] = json!("Timeout"),
                "Unviable" => {
                    phases = json!([build]);
                    phases[0]["process_status"] = json!({"Failure":101});
                }
                _ => {}
            }
            rows.push(json!({"scenario":{"Mutant":m},"summary":kind,"phase_results":phases}));
            plan.push(m);
        }
    }
    for (n, row) in rows.iter_mut().enumerate() {
        row["log_path"] = json!(format!("log/{n}.log"));
    }
    (
        json!(plan),
        json!({"start_time":"2026-01-01T00:00:00Z","end_time":"2026-01-01T00:02:00Z",
        "cargo_mutants_version":"27.1.0","total_mutants":plan.len(),"caught":caught,
        "timeout":timeout,"missed":missed,"unviable":unviable,"success":0,"outcomes":rows}),
    )
}

fn verify(plan: &Value, data: &Value, code: i32) -> Result<String> {
    let run = Run {
        package: "demo",
        file: "src/lib.rs",
        names: tests(OK, " ... ok"),
        code,
    };
    run.verify(plan, data, |row| {
        Ok(match row["summary"].as_str() {
            Some("CaughtMutant") => CAUGHT,
            Some("Unviable") => BAD_BUILD,
            Some("Timeout") => TIMEOUT,
            _ => OK,
        }
        .into())
    })
    .map(score)
}

#[test]
fn full_runs_and_floor() {
    for (n, code, display) in [
        ([8, 1, 1, 2], 3, "80.0%"),
        ([0, 1, 0, 0], 2, "0.0%"),
        ([1, 0, 0, 0], 0, "100.0%"),
        ([0, 0, 0, 2], 0, "N/A"),
        ([0, 0, 1, 0], 3, "0.0%"),
        ([2, 1, 0, 0], 2, "66.6%"),
    ] {
        let (plan, data) = fixture(n);
        assert_eq!(verify(&plan, &data, code).unwrap(), display);
    }
    assert_eq!(score([99999, 1, 0, 0]), "99.9%");
}

#[test]
fn reject_incomplete_or_wrong_run() {
    let (p, d) = fixture([2, 0, 0, 0]);
    for code in [1, 2, 3, 4, 124, 137] {
        assert!(verify(&p, &d, code).is_err());
    }
    for (key, bad) in [
        ("end_time", Value::Null),
        ("start_time", json!("")),
        ("success", json!(1)),
        ("caught", json!(1)),
        ("total_mutants", json!(1)),
        ("cargo_mutants_version", json!("28.0.0")),
    ] {
        let mut broken = d.clone();
        broken[key] = bad;
        assert!(verify(&p, &broken, 0).is_err(), "{key}");
    }
    let mut partial = d.clone();
    partial["outcomes"].as_array_mut().unwrap().pop();
    assert!(verify(&p, &partial, 0).is_err());
    let mut repeated = d.clone();
    repeated["outcomes"][2]["scenario"] = d["outcomes"][1]["scenario"].clone();
    assert!(verify(&p, &repeated, 0).is_err());
    let mut duplicate = d.clone();
    duplicate["outcomes"][2]["log_path"] = json!("log/1.log");
    assert!(verify(&p, &duplicate, 0).is_err());
    duplicate["outcomes"][2]["log_path"] = json!("../log/outside.log");
    assert!(verify(&p, &duplicate, 0).is_err());
    let mut wrong = p.clone();
    wrong[1]["file"] = json!("other.rs");
    assert!(verify(&wrong, &d, 0).is_err());
    assert!(verify(&Value::Null, &d, 0).is_err());
    assert!(verify(&json!([]), &d, 0).is_err());
}

#[test]
fn reject_check_only_failed_baseline_and_unknown_results() {
    let (p, d) = fixture([1, 0, 0, 0]);
    for (pointer, new) in [
        ("/outcomes/0/summary", json!("Failure")),
        ("/outcomes/0/phase_results/1/argv", Value::Null),
        (
            "/outcomes/0/phase_results/1/process_status",
            json!({"Failure":101}),
        ),
        ("/outcomes/1/summary", json!("Success")),
        ("/outcomes/1/summary", json!("NewStatus")),
        ("/outcomes/1/phase_results/0/phase", json!("Check")),
        (
            "/outcomes/1/phase_results/1/argv",
            json!(["cargo", "test", "other"]),
        ),
        (
            "/outcomes/1/phase_results/1/process_status",
            json!({"Signalled":9}),
        ),
    ] {
        let mut bad = d.clone();
        *bad.pointer_mut(pointer).unwrap() = new;
        assert!(verify(&p, &bad, 0).is_err(), "{pointer}");
    }
}

#[test]
fn reject_infrastructure_or_no_selected_tests() {
    let (_, data) = fixture([1, 1, 1, 1]);
    let names = tests(OK, " ... ok");
    assert!(check_scenario(&data["outcomes"][3], OK, &names, "src/lib.rs").is_err());
    assert!(
        check_scenario(
            &data["outcomes"][4],
            "warning: obsolete\n --> src/lib.rs:5:1\nerror[E0308]: types\n --> other.rs:1:1",
            &names,
            "src/lib.rs"
        )
        .is_err()
    );
    for (row, log) in data["outcomes"].as_array().unwrap().iter().zip([
        "test result: ok. 0 passed; 0 failed;",
        "could not execute process",
        "test wrong ... ok\ntest result: ok. 1 passed; 0 failed;",
        "compiler hung",
        "no space left on device",
    ]) {
        assert!(check_scenario(row, log, &names, "src/lib.rs").is_err());
    }
}
