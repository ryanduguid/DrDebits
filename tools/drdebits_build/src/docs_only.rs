// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: Apache-2.0

//! Skip a workflow's jobs on documentation-only pull requests, and check the gate.
//!
//! `select` runs in the workflow's changes job on the pull request merge
//! commit, checked out with its parents (fetch-depth: 2), and prints
//! `docs-only=true` or `docs-only=false` for `$GITHUB_OUTPUT`. A pull request
//! is documentation-only when every changed path is a `*.md` file, under
//! `docs/`, or named `llms.txt` or `CITATION.cff`, and no check reads any of
//! them: a changed path under a `--checked` prefix, or whose file name appears
//! in a tracked file that is not documentation, runs every job. Any other
//! event, a commit that is not a two-parent merge or a failed git call also
//! runs every job.
//!
//! `gate` runs in the aggregate gate job with `RESULTS` set to
//! `toJSON(needs)`. The changes job must succeed. Every other job must
//! succeed, or on a documentation-only pull request may be skipped.

use std::process::Command as Process;

use crate::pyjson::{self, Json};

const DOCS_EXCLUDES: [&str; 4] = [
    ":(exclude,glob)**/*.md",
    ":(exclude)docs",
    ":(exclude,glob)**/llms.txt",
    ":(exclude,glob)**/CITATION.cff",
];

#[derive(clap::Args)]
pub struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(clap::Subcommand)]
enum Command {
    /// Print docs-only=true or docs-only=false for $GITHUB_OUTPUT.
    Select {
        /// A path prefix some check reads; a change under it runs every job.
        #[arg(long)]
        checked: Vec<String>,
    },
    /// Check the job results in RESULTS (toJSON(needs)) against the selection.
    Gate,
}

fn is_doc(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    path.ends_with(".md")
        || path.starts_with("docs/")
        || matches!(name, "llms.txt" | "CITATION.cff")
}

/// Run git; its exit code (None if killed) and its stdout. Output that is not
/// UTF-8 counts as a failed call, so every job runs.
fn git(args: &[&str]) -> Result<(Option<i32>, String), String> {
    let out = Process::new("git")
        .args(args)
        .output()
        .map_err(|e| format!("cannot run git: {e}"))?;
    Ok(match String::from_utf8(out.stdout) {
        Ok(stdout) => (out.status.code(), stdout),
        Err(_) => (None, String::new()),
    })
}

/// Whether a tracked file other than documentation names the file. A failed
/// search counts as a reference, so every job runs.
fn referenced(path: &str) -> Result<bool, String> {
    let name = path.rsplit('/').next().unwrap_or(path);
    // git grep reads a line break in a pattern as a second pattern, so a name
    // holding one cannot be searched for: count it as named.
    if name.contains(['\n', '\r']) {
        return Ok(true);
    }
    let mut args = vec!["grep", "-l", "-F", "-e", name, "--", "."];
    args.extend(DOCS_EXCLUDES);
    Ok(git(&args)?.0 != Some(1))
}

fn docs_only(event: Option<&str>, checked: &[String]) -> Result<(bool, String), String> {
    if event != Some("pull_request") {
        return Ok((false, "not a pull request".into()));
    }
    let (code, head) = git(&["cat-file", "-p", "HEAD"])?;
    let header = head.split("\n\n").next().unwrap_or_default();
    let parents = header.lines().filter(|l| l.starts_with("parent ")).count();
    if code != Some(0) || parents != 2 {
        return Ok((false, "HEAD is not a pull request merge commit".into()));
    }
    let (code, diff) = git(&[
        "diff",
        "--name-only",
        "--no-renames",
        "-z",
        "HEAD^1",
        "HEAD",
        "--",
    ])?;
    let paths: Vec<&str> = diff.split('\0').filter(|p| !p.is_empty()).collect();
    if code != Some(0) || paths.is_empty() {
        return Ok((false, "cannot list the changed paths".into()));
    }
    for path in &paths {
        // Escaped, so a name cannot write a line of its own into the log.
        let shown = path.escape_debug();
        if !is_doc(path) {
            return Ok((false, format!("{shown} is not documentation")));
        }
        if checked
            .iter()
            .any(|prefix| path.starts_with(prefix.as_str()))
        {
            return Ok((false, format!("checks read {shown}")));
        }
        if referenced(path)? {
            return Ok((false, format!("a tracked file names {shown}")));
        }
    }
    Ok((
        true,
        format!("{} documentation file(s) that no check reads", paths.len()),
    ))
}

fn result_is(job: &Json, allowed: &[&str]) -> bool {
    matches!(job.get("result"), Some(Json::Str(r)) if allowed.contains(&r.as_str()))
}

/// Check `toJSON(needs)` against the changes job's selection.
pub fn check_results(results: &Json, event: Option<&str>) -> Result<(), String> {
    let Json::Object(jobs) = results else {
        return Err("Job results must be an object".into());
    };
    let changes = results
        .get("changes")
        .filter(|c| result_is(c, &["success"]));
    let Some(changes) = changes else {
        return Err("The changes job did not succeed".into());
    };
    let selected = match changes.get("outputs").and_then(|o| o.get("docs-only")) {
        Some(Json::Str(s)) if s == "true" || s == "false" => s.as_str(),
        _ => return Err("The changes job gave no docs-only selection".into()),
    };
    if selected == "true" && event != Some("pull_request") {
        return Err("Only a pull request can skip jobs".into());
    }
    let allowed: &[&str] = if selected == "true" {
        &["success", "skipped"]
    } else {
        &["success"]
    };
    let mut failed: Vec<&str> = jobs
        .iter()
        .filter(|(_, job)| !result_is(job, allowed))
        .map(|(name, _)| name.as_str())
        .collect();
    if failed.is_empty() {
        return Ok(());
    }
    failed.sort_unstable();
    Err(format!("Jobs did not succeed: {}", failed.join(", ")))
}

pub fn main(args: Args) -> u8 {
    let event = std::env::var("GITHUB_EVENT_NAME").ok();
    let result = match args.command {
        Command::Select { checked } => {
            docs_only(event.as_deref(), &checked).map(|(selected, reason)| {
                let word = if selected { "True" } else { "False" };
                errln!("Documentation-only: {word} ({reason})");
                outln!("docs-only={selected}");
            })
        }
        // An unset or unreadable RESULTS is an empty document, which fails to parse.
        Command::Gate => pyjson::loads(&std::env::var("RESULTS").unwrap_or_default())
            .map_err(|e| e.0)
            .and_then(|results| check_results(&results, event.as_deref())),
    };
    match result {
        Ok(()) => 0,
        Err(e) => {
            errln!("{e}");
            1
        }
    }
}
