// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: Apache-2.0

//! The docs-only CI selector and gate (ported from .github/ci/docs_only.py;
//! each expected line is what the Python script printed for the same tree).

mod git_fixture;

use git_fixture::fixture_command;
use std::path::Path;

use drdebits::docs_only::check_results;
use drdebits::pyjson::loads;

fn git(dir: &Path, args: &[&str]) {
    let status = fixture_command(dir, "git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
        .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
        .args(args)
        .output()
        .expect("run git")
        .status;
    assert!(status.success(), "git {args:?}");
}

fn put(dir: &Path, files: &[(&str, &str)]) {
    for (rel, text) in files {
        let path = dir.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

const BASE: &[(&str, &str)] = &[
    ("README.md", "See notes.md and guide.md.\n"),
    ("tool.txt", "reads guide.md\n"),
    ("src/a.md", "a\n"),
];

/// A repository whose HEAD merges a branch that wrote `change` (with
/// `strategy`, for example `-s ours`) into a commit holding `BASE`.
fn merged(change: &[(&str, &str)], strategy: &[&str]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    git(d, &["init", "-q", "-b", "main"]);
    put(d, BASE);
    git(d, &["add", "-A"]);
    git(d, &["commit", "-q", "-m", "base"]);
    git(d, &["checkout", "-q", "-b", "pr"]);
    put(d, change);
    git(d, &["add", "-A"]);
    git(d, &["commit", "-q", "-m", "change"]);
    git(d, &["checkout", "-q", "main"]);
    let mut merge = vec!["merge", "-q", "--no-ff", "-m", "merge"];
    merge.extend(strategy);
    merge.push("pr");
    git(d, &merge);
    dir
}

struct Run {
    code: i32,
    stdout: String,
    stderr: String,
}

fn run(dir: &Path, args: &[&str], env: &[(&str, &str)]) -> Run {
    let mut command = fixture_command(dir, env!("CARGO_BIN_EXE_drdebits_build"));
    // cargo-llvm-cov collects counters from the instrumented CLI as well as this test.
    if let Some(profile) = std::env::var_os("LLVM_PROFILE_FILE") {
        command.env("LLVM_PROFILE_FILE", profile);
    }
    command
        .arg("docs-only")
        .args(args)
        .envs(env.iter().copied());
    let out = command.output().expect("run drdebits_build");
    let text = |b: &[u8]| String::from_utf8_lossy(b).replace("\r\n", "\n");
    Run {
        code: out.status.code().unwrap(),
        stdout: text(&out.stdout),
        stderr: text(&out.stderr),
    }
}

const PR: (&str, &str) = ("GITHUB_EVENT_NAME", "pull_request");
const SELECT: &[&str] = &["select", "--checked", "src/", "--checked", "tools/"];

fn select(dir: &Path, env: &[(&str, &str)]) -> (String, String) {
    let out = run(dir, SELECT, env);
    assert_eq!(out.code, 0, "{}", out.stderr);
    (out.stdout, out.stderr)
}

fn assert_select(dir: &Path, env: &[(&str, &str)], selected: bool, reason: &str) {
    let word = if selected { "True" } else { "False" };
    assert_eq!(
        select(dir, env),
        (
            format!("docs-only={selected}\n"),
            format!("Documentation-only: {word} ({reason})\n")
        )
    );
}

#[test]
fn a_commit_hooks_git_environment_cannot_redirect_the_fixture() {
    let outer = tempfile::tempdir().unwrap();
    git(outer.path(), &["init", "-q", "-b", "main"]);
    let git_dir = outer.path().join(".git");
    let index = git_dir.join("index");
    let result = fixture_command(outer.path(), std::env::current_exe().unwrap())
        .args(["--exact", "unreferenced_documentation_skips"])
        .env("GIT_DIR", &git_dir)
        .env("GIT_INDEX_FILE", &index)
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&result.stdout);
    assert!(result.status.success() && log.contains("1 passed"), "{log}");
    assert!(!index.exists());
    let inside = fixture_command(outer.path(), "git")
        .args(["rev-parse", "--is-inside-work-tree"])
        .output()
        .unwrap();
    assert!(inside.status.success());
    assert_eq!(String::from_utf8_lossy(&inside.stdout).trim(), "true");
}

#[test]
fn unreferenced_documentation_skips() {
    let change = [
        ("notes.md", "n\n"),
        ("docs/x.txt", "x\n"),
        ("sub/llms.txt", "l\n"),
        ("CITATION.cff", "c\n"),
    ];
    let dir = merged(&change, &[]);
    let reason = "4 documentation file(s) that no check reads";
    assert_select(dir.path(), &[PR], true, reason);
}

#[test]
fn any_other_event_runs_every_job() {
    let dir = merged(&[("notes.md", "n\n")], &[]);
    assert_select(dir.path(), &[], false, "not a pull request");
    let push = [("GITHUB_EVENT_NAME", "push")];
    assert_select(dir.path(), &push, false, "not a pull request");
}

#[test]
fn head_must_be_a_two_parent_merge() {
    let dir = merged(&[("notes.md", "n\n")], &[]);
    git(dir.path(), &["checkout", "-q", "pr"]);
    let reason = "HEAD is not a pull request merge commit";
    assert_select(dir.path(), &[PR], false, reason);
    let empty = tempfile::tempdir().unwrap();
    git(empty.path(), &["init", "-q"]);
    assert_select(empty.path(), &[PR], false, reason);
}

#[test]
fn a_merge_with_no_changed_path_runs_every_job() {
    let dir = merged(&[("notes.md", "n\n")], &["-s", "ours"]);
    assert_select(dir.path(), &[PR], false, "cannot list the changed paths");
}

#[test]
fn code_checked_prefixes_and_referenced_files_run_every_job() {
    let code = merged(&[("notes.md", "n\n"), ("build.rs", "b\n")], &[]);
    assert_select(code.path(), &[PR], false, "build.rs is not documentation");
    let checked = merged(&[("src/a.md", "changed\n")], &[]);
    assert_select(checked.path(), &[PR], false, "checks read src/a.md");
    let named = merged(&[("guide.md", "g\n")], &[]);
    assert_select(named.path(), &[PR], false, "a tracked file names guide.md");
}

#[test]
fn select_without_git_fails() {
    let dir = merged(&[("notes.md", "n\n")], &[]);
    let out = run(dir.path(), SELECT, &[PR, ("PATH", "")]);
    assert_eq!((out.code, out.stdout.as_str()), (1, ""));
    assert!(out.stderr.starts_with("cannot run git: "), "{}", out.stderr);
}

#[cfg(unix)]
#[test]
fn a_name_with_a_line_break_counts_as_named() {
    for name in ["x\ny.md", "x\r.md"] {
        let dir = merged(&[(name, "n\n")], &[]);
        let reason = format!("a tracked file names {}", name.escape_debug());
        assert_select(dir.path(), &[PR], false, &reason);
    }
}

#[test]
fn a_failed_search_counts_as_named() {
    // An unreadable index leaves `git cat-file` and `git diff` working but
    // makes `git grep` exit 128.
    let dir = merged(&[("notes.md", "n\n")], &[]);
    let index = dir.path().join("garbage-index");
    std::fs::write(&index, b"not an index").unwrap();
    let env = [PR, ("GIT_INDEX_FILE", index.to_str().unwrap())];
    assert_select(dir.path(), &env, false, "a tracked file names notes.md");
}

#[cfg(unix)]
#[test]
fn a_path_git_cannot_give_as_utf8_runs_every_job() {
    use std::os::unix::ffi::OsStrExt;
    let dir = merged(&[("notes.md", "n\n")], &[]);
    let d = dir.path();
    git(d, &["checkout", "-q", "pr"]);
    std::fs::write(d.join(std::ffi::OsStr::from_bytes(b"bad\xff.md")), "b\n").unwrap();
    git(d, &["add", "-A"]);
    git(d, &["commit", "-q", "-m", "bad name"]);
    git(d, &["checkout", "-q", "main"]);
    git(d, &["merge", "-q", "--no-ff", "-m", "merge 2", "pr"]);
    assert_select(d, &[PR], false, "cannot list the changed paths");
}

fn gate(results: &str, event: Option<&str>) -> Result<(), String> {
    check_results(&loads(results).unwrap(), event)
}

const SKIPPED: &str = r#"{"changes": {"result": "success", "outputs": {"docs-only": "true"}},
    "verify": {"result": "skipped", "outputs": {}}}"#;

#[test]
fn gate_allows_skips_only_on_a_documentation_only_pull_request() {
    assert_eq!(gate(SKIPPED, Some("pull_request")), Ok(()));
    let push = gate(SKIPPED, Some("push"));
    assert_eq!(push, Err("Only a pull request can skip jobs".into()));
    let full = SKIPPED.replace("\"true\"", "\"false\"");
    let refused = gate(&full, Some("pull_request"));
    assert_eq!(refused, Err("Jobs did not succeed: verify".into()));
    let ran = full.replace("skipped", "success");
    assert_eq!(gate(&ran, None), Ok(()));
}

#[test]
fn gate_names_every_failed_job_in_order() {
    let results = r#"{"zeta": {"result": "failure"}, "changes": {"result": "success",
        "outputs": {"docs-only": "true"}}, "alpha": "success", "mid": {"result": null}}"#;
    let out = gate(results, Some("pull_request"));
    assert_eq!(out, Err("Jobs did not succeed: alpha, mid, zeta".into()));
}

#[test]
fn gate_refuses_a_malformed_changes_job() {
    let cases = [
        ("[]", "Job results must be an object"),
        ("{}", "The changes job did not succeed"),
        (
            r#"{"changes": "success"}"#,
            "The changes job did not succeed",
        ),
        (
            r#"{"changes": {"result": "failure"}}"#,
            "The changes job did not succeed",
        ),
        (
            r#"{"changes": {"result": "success"}}"#,
            "The changes job gave no docs-only selection",
        ),
        (
            r#"{"changes": {"result": "success", "outputs": []}}"#,
            "The changes job gave no docs-only selection",
        ),
        (
            r#"{"changes": {"result": "success", "outputs": {"docs-only": "yes"}}}"#,
            "The changes job gave no docs-only selection",
        ),
        (
            r#"{"changes": {"result": "success", "outputs": {"docs-only": true}}}"#,
            "The changes job gave no docs-only selection",
        ),
    ];
    for (results, error) in cases {
        assert_eq!(
            gate(results, Some("pull_request")),
            Err(error.into()),
            "{results}"
        );
    }
}

#[test]
fn gate_command_reads_results_and_the_event() {
    let dir = tempfile::tempdir().unwrap();
    let ok = run(dir.path(), &["gate"], &[PR, ("RESULTS", SKIPPED)]);
    assert_eq!(
        (ok.code, ok.stdout.as_str(), ok.stderr.as_str()),
        (0, "", "")
    );
    let push = run(dir.path(), &["gate"], &[("RESULTS", SKIPPED)]);
    assert_eq!(
        (push.code, push.stderr.as_str()),
        (1, "Only a pull request can skip jobs\n")
    );
    let unset = run(dir.path(), &["gate"], &[PR]);
    let expected = "Expecting value: line 1 column 1 (char 0)\n";
    assert_eq!((unset.code, unset.stderr.as_str()), (1, expected));
}

#[test]
fn unknown_forms_are_usage_errors() {
    let dir = tempfile::tempdir().unwrap();
    for args in [
        &[][..],
        &["check"],
        &["select", "--checked"],
        &["gate", "extra"],
    ] {
        assert_eq!(run(dir.path(), args, &[]).code, 2, "{args:?}");
    }
}
