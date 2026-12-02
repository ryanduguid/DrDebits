// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: Apache-2.0

use std::ffi::OsStr;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

const VERIFY: &str = ".github/workflows/verify.yml";
const DECLARED: &str = "# removed-jobs: verify-gates, changes, codecov, fuzzing, verify\n";

fn command(dir: &Path, program: impl AsRef<OsStr>) -> Command {
    let mut cmd = Command::new(program);
    cmd.current_dir(dir).env_clear();
    for key in ["PATH", "SYSTEMROOT", "TEMP", "TMP"] {
        if let Some(value) = std::env::var_os(key) {
            cmd.env(key, value);
        }
    }
    cmd.env("HOME", dir)
        .env("USERPROFILE", dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        );
    cmd
}

fn git(dir: &Path, args: &[&str]) -> Vec<u8> {
    let out = command(dir, "git")
        .args([
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.autocrlf=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}

fn fixture(repository: &Path) -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    let target = root.path().join(".github/workflows");
    fs::create_dir_all(&target).unwrap();
    for e in fs::read_dir(repository.join(".github/workflows")).unwrap() {
        let e = e.unwrap();
        if e.file_type().unwrap().is_file() {
            fs::copy(e.path(), target.join(e.file_name())).unwrap();
        }
    }
    git(root.path(), &["init", "-q", "-b", "main"]);
    git(root.path(), &["config", "core.quotePath", "true"]);
    root
}

fn start_change(dir: &Path) {
    git(dir, &["add", ".github/workflows"]);
    git(dir, &["commit", "-qm", "Base workflows"]);
    git(dir, &["checkout", "-qb", "change"]);
}

fn merge_change(dir: &Path) {
    git(dir, &["add", "-A", ".github/workflows"]);
    git(dir, &["commit", "--allow-empty", "-qm", "Head workflows"]);
    git(dir, &["checkout", "-q", "main"]);
    git(
        dir,
        &["commit", "--allow-empty", "-qm", "Advance first parent"],
    );
    git(
        dir,
        &["merge", "--no-ff", "-qm", "Merge workflows", "change"],
    );
    assert_eq!(
        String::from_utf8(git(dir, &["rev-list", "--parents", "-n", "1", "HEAD"]))
            .unwrap()
            .split_whitespace()
            .count(),
        3
    );
}

fn check(dir: &Path, policy: &Path, args: &[&str], results: &str) -> Output {
    command(dir, policy)
        .arg("check-gates")
        .args(args)
        .env("GITHUB_EVENT_NAME", "pull_request")
        .env("RESULTS", results)
        .output()
        .unwrap()
}

#[test]
fn both_native_gates_enforce_the_actual_workflow_contracts() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let policy = release_policy(&repo);
    let fixture = fixture(&repo);
    let dir = fixture.path();
    start_change(dir);
    merge_change(dir);
    for (args, results, missing) in [
        (
            &[
                VERIFY,
                "verify-gates",
                "--no-results",
                "--exempt",
                "codecov",
                "--exempt",
                "fuzzing",
            ][..],
            r#"{"changes":{"result":"success"},"verify":{"result":"skipped"}}"#,
            "changes, verify",
        ),
        (
            &[".github/workflows/codeql.yml", "codeql-gates"][..],
            r#"{"analyze":{"result":"success"}}"#,
            "analyze",
        ),
    ] {
        let text = fs::read_to_string(dir.join(args[0]))
            .unwrap()
            .replace("\r\n", "\n");
        assert!(text.contains(&format!("\n    needs: [{missing}]\n")));
        assert!(text.contains(&format!("\"$policy\" check-gates {}\n", args.join(" "))));
        let pass = check(dir, policy, args, results);
        assert!(
            pass.status.success(),
            "{}",
            String::from_utf8_lossy(&pass.stderr)
        );
        let refused = check(dir, policy, args, "{}");
        assert_eq!(refused.status.code(), Some(1));
        assert!(
            String::from_utf8_lossy(&refused.stderr)
                .contains(&format!("Add these jobs to needs: {missing}"))
        );
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Layout {
    Renamed,
    Occupied,
    TabComment,
    Quoted,
    SamePath,
    #[cfg(unix)]
    ControlChars,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Change {
    KeepName,
    Declared,
    NewName,
}

fn replacement(base: &str, argument: &str, target: &str, layout: Layout, change: Change) -> String {
    let aggregate = base.split_once("\n  verify-gates:\n").unwrap().1;
    assert!(aggregate.contains("    needs: [changes, verify]\n"));
    let aggregate = aggregate
        .replacen("    needs: [changes, verify]\n", "", 1)
        .replace(
            &format!("{argument} verify-gates"),
            &format!("{target} replacement"),
        );
    let name = if change == Change::NewName {
        "new-gates"
    } else {
        "verify-gates"
    };
    let declared = if change == Change::Declared {
        DECLARED
    } else {
        ""
    };
    let separator = if layout == Layout::TabComment {
        "\t# separator\n"
    } else {
        ""
    };
    let head = format!(
        "{declared}name: CI\n\non: pull_request\n\njobs:\n  replacement:\n{separator}    name: {name}\n{aggregate}"
    );
    assert!(head.contains(&format!("{target} replacement")));
    head
}

fn changed_workflows(
    dir: &Path,
    layout: Layout,
    change: Change,
) -> (String, String, String, String) {
    let source = match layout {
        Layout::Quoted => ".github/workflows/cí.yml",
        #[cfg(unix)]
        Layout::ControlChars => ".github/workflows/ci\r.yml",
        _ => VERIFY,
    };
    let target = match layout {
        Layout::Occupied => ".github/workflows/occupied.yml",
        Layout::SamePath => VERIFY,
        _ => ".github/workflows/renamed.yml",
    };
    let old = fs::read_to_string(dir.join(VERIFY))
        .unwrap()
        .replace("\r\n", "\n");
    let argument = if source.contains('\r') {
        "$'.github/workflows/ci\\r.yml'"
    } else {
        source
    };
    let base = old.replace(VERIFY, argument);
    fs::remove_file(dir.join(VERIFY)).unwrap();
    fs::write(dir.join(source), &base).unwrap();
    let unrelated = "name: CI\non: pull_request\njobs:\n  other:\n    name: unrelated\n    runs-on: ubuntu-latest\n    steps: [{run: 'true'}]\n";
    if layout == Layout::Occupied {
        fs::write(dir.join(target), unrelated).unwrap();
    }
    #[cfg(unix)]
    if layout == Layout::ControlChars {
        fs::write(dir.join(".github/workflows/ci\n.yml"), unrelated).unwrap();
    }
    start_change(dir);
    let head = replacement(&base, argument, target, layout, change);
    fs::remove_file(dir.join(source)).unwrap();
    fs::write(dir.join(target), &head).unwrap();
    (source.to_owned(), base, target.to_owned(), head)
}

fn check_history(layout: Layout, change: Change) {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let policy = release_policy(&repo);
    let fixture = fixture(&repo);
    let dir = fixture.path();
    let (source, base, target, head) = changed_workflows(dir, layout, change);
    merge_change(dir);
    assert_eq!(
        git(dir, &["show", &format!("HEAD^1:{source}")]),
        base.as_bytes()
    );
    assert_eq!(
        git(dir, &["show", &format!("HEAD^2:{target}")]),
        head.as_bytes()
    );
    let out = check(
        dir,
        policy,
        &[
            &target,
            "replacement",
            "--exempt",
            "codecov",
            "--exempt",
            "fuzzing",
        ],
        "{}",
    );
    if change == Change::KeepName {
        assert_eq!(out.status.code(), Some(1), "{layout:?}");
        let diagnostic = String::from_utf8_lossy(&out.stderr);
        assert!(
            diagnostic.contains("These jobs were removed") && diagnostic.contains("verify-gates"),
            "{layout:?}: {diagnostic}"
        );
    } else {
        assert!(
            out.status.success(),
            "{layout:?} {change:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn moved_verify_gate_reads_its_real_first_parent() {
    for layout in [
        Layout::Renamed,
        Layout::Occupied,
        Layout::TabComment,
        Layout::Quoted,
    ] {
        check_history(layout, Change::KeepName);
    }
    check_history(Layout::Quoted, Change::Declared);
    check_history(Layout::Quoted, Change::NewName);
    check_history(Layout::SamePath, Change::Declared);
}

#[cfg(unix)]
#[test]
fn distinct_cr_and_lf_workflow_names_preserve_the_predecessor() {
    for change in [Change::KeepName, Change::Declared, Change::NewName] {
        check_history(Layout::ControlChars, change);
    }
}

/// Resolve the same pinned release as the workflow before isolating the Git fixture.
fn release_policy(repository: &std::path::Path) -> &'static std::path::Path {
    static BINARY: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    BINARY.get_or_init(|| {
        #[cfg(windows)]
        let bash = {
            let git = std::process::Command::new("git")
                .args(["var", "GIT_SHELL_PATH"])
                .output()
                .expect("locate Git for Windows");
            assert!(git.status.success(), "git var GIT_SHELL_PATH");
            std::path::Path::new(std::str::from_utf8(&git.stdout).unwrap().trim())
                .with_file_name("bash.exe")
        };
        #[cfg(not(windows))]
        let bash = "bash";
        let output = std::process::Command::new(bash)
            .arg(".github/ci/release-policy.sh")
            .current_dir(repository)
            .output()
            .expect("run the release-policy installer");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        std::path::PathBuf::from(std::str::from_utf8(&output.stdout).unwrap().trim())
    })
}
