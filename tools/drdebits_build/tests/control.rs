// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: Apache-2.0

//! Stage, grant, fence, settle and recover control tests.

use std::cell::Cell;
use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Barrier};

use drdebits::control::{
    ApprovalPrompt, Clock, EXIT_BLOCKED, EXIT_INVALID, EXIT_OK, EXIT_PENDING, Entropy,
    GRANT_TTL_SECS, HostExecutionPolicy, STAGE_TTL_SECS, fence_with, grant_with,
    init_private_state_dir, recover_with, settle_with, stage_bytes_with, stage_with,
    write_host_policy_file,
};
use drdebits::error::Fail;

struct FixedClock(Cell<i64>);

impl FixedClock {
    fn new(now: i64) -> Self {
        Self(Cell::new(now))
    }

    fn set(&self, now: i64) {
        self.0.set(now);
    }
}

impl Clock for FixedClock {
    fn now_utc(&self) -> Result<i64, Fail> {
        Ok(self.0.get())
    }
}

struct SeqEntropy {
    next: Cell<u8>,
}

impl SeqEntropy {
    fn new(start: u8) -> Self {
        Self {
            next: Cell::new(start),
        }
    }
}

impl Entropy for SeqEntropy {
    fn random_id_hex(&self) -> Result<String, Fail> {
        let byte = self.next.get();
        self.next.set(byte.wrapping_add(1));
        Ok(format!("{byte:02x}").repeat(32))
    }
}

struct ScriptedPrompt {
    responses: VecDeque<Result<bool, Fail>>,
    exact_approve: bool,
    seen_summaries: Vec<String>,
    seen_phrases: Vec<String>,
}

impl ScriptedPrompt {
    fn approve_expected() -> Self {
        Self {
            responses: VecDeque::new(),
            exact_approve: true,
            seen_summaries: Vec::new(),
            seen_phrases: Vec::new(),
        }
    }

    fn decline() -> Self {
        let mut responses = VecDeque::new();
        responses.push_back(Ok(false));
        Self {
            responses,
            exact_approve: false,
            seen_summaries: Vec::new(),
            seen_phrases: Vec::new(),
        }
    }
}

impl ApprovalPrompt for ScriptedPrompt {
    fn confirm(&mut self, summary: &str, expected_phrase: &str) -> Result<bool, Fail> {
        self.seen_summaries.push(summary.to_string());
        self.seen_phrases.push(expected_phrase.to_string());
        if let Some(reply) = self.responses.pop_front() {
            return reply;
        }
        Ok(self.exact_approve)
    }
}

fn bin_run(args: &[&str], stdin_bytes: Option<&[u8]>) -> (i32, String, String) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_drdebits_build"));
    cmd.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
    if stdin_bytes.is_some() {
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }
    let mut child = cmd.spawn().unwrap();
    if let Some(input) = stdin_bytes {
        child.stdin.take().unwrap().write_all(input).unwrap();
    }
    let out = child.wait_with_output().unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn setup_state(base: &Path) -> PathBuf {
    let state = base.join("private_state");
    init_private_state_dir(&state).unwrap();
    state
}

fn write_file(dir: &Path, name: &str, body: &str) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, body).unwrap();
    p
}

fn setup_policy(state: &Path, entity: &str) -> HostExecutionPolicy {
    let policy = HostExecutionPolicy {
        bound_entity: entity.to_string(),
        lock_closed: false,
        lock_date: None,
        require_draft_status: false,
    };
    write_host_policy_file(state, &policy).unwrap();
    policy
}

fn sample_request_json(version: &str, amount: &str, note: &str) -> String {
    format!(
        r#"{{
  "schema_version": 1,
  "operation": {{
    "system": "ledger-bridge",
    "tool": "post_journal",
    "tenant": "fictional-practice-01",
    "environment": "sandbox",
    "target_key": {{"entity": "sample-client", "period": "2026-Q3"}}
  }},
  "desired": {{
    "action": "post_bas_adjustment",
    "mutation": {{"entity": "sample-client", "journal_amount": "{amount}", "note": "{note}", "status": "DRAFT"}},
    "expected_postcondition": {{"posted_version": "{version}", "status": "POSTED"}}
  }},
  "facts": {{
    "gst_collected": "{amount}",
    "items": ["row-1", "row-2"]
  }},
  "preconditions": {{
    "target_version": "{version}",
    "constraints": {{"lock_closed": false}}
  }}
}}"#
    )
}

#[test]
fn full_lifecycle_and_cli_gate_compatibility() {
    let dir = tempfile::tempdir().unwrap();
    let state = setup_state(dir.path());
    let _policy = setup_policy(&state, "sample-client");
    let req = write_file(
        dir.path(),
        "req.json",
        &sample_request_json("v7", "1100.00", "ok"),
    );
    let clock = FixedClock::new(1_800_000_000);
    let entropy = SeqEntropy::new(0x11);

    let staged = stage_with(&req, &state, &clock, &entropy);
    assert_eq!(staged.code, EXIT_PENDING, "{}", staged.message);
    let stage_id = staged
        .payload
        .get("stage_id")
        .unwrap()
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(stage_id.len(), 64);

    // Stage file must contain only opaque identifiers and digests, never plaintext facts/notes.
    let stage_disk =
        std::fs::read_to_string(state.join("stages").join(format!("{stage_id}.json"))).unwrap();
    assert!(!stage_disk.contains("1100.00"));
    assert!(!stage_disk.contains("fictional-practice-01"));

    // Fence before human grant must exit 3 (missing grant).
    let pre_fence = fence_with(&stage_id, &req, &state, &clock, &entropy);
    assert_eq!(pre_fence.code, EXIT_PENDING);

    // CLI grant rejects '--request-from -' (stdin reserved for interactive confirmation) AND non-TTY stdin.
    let (stdin_grant_code, _, stdin_grant_err) = bin_run(
        &[
            "grant",
            &stage_id,
            "--request-from",
            "-",
            "--state-dir",
            state.to_str().unwrap(),
        ],
        Some(b"{}"),
    );
    assert_eq!(
        stdin_grant_code,
        i32::from(EXIT_INVALID),
        "{stdin_grant_err}"
    );

    let phrase = format!("APPROVE {}", &stage_id[..8]);
    let (cli_code, _, cli_err) = bin_run(
        &[
            "grant",
            &stage_id,
            "--request-from",
            req.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
        ],
        Some(format!("{phrase}\n").as_bytes()),
    );
    assert_eq!(cli_code, i32::from(EXIT_INVALID), "{cli_err}");

    // Human interactive confirmation succeeds, surfaces host_bound_entity, and caps grant expiry cleanly.
    let mut prompt = ScriptedPrompt::approve_expected();
    clock.set(1_800_000_100);
    let granted = grant_with(&stage_id, &req, &state, &clock, &entropy, &mut prompt);
    assert_eq!(granted.code, EXIT_OK, "{}", granted.message);
    assert_eq!(prompt.seen_phrases, vec![phrase]);
    assert!(prompt.seen_summaries[0].contains("host_bound_entity: sample-client"));

    // Fence atomically consumes stage + grant and appends PENDING outbox event.
    clock.set(1_800_000_200);
    let fenced = fence_with(&stage_id, &req, &state, &clock, &entropy);
    assert_eq!(fenced.code, EXIT_OK, "{}", fenced.message);
    let attempt_id = fenced
        .payload
        .get("attempt_id")
        .unwrap()
        .as_str()
        .unwrap()
        .to_string();

    // Replay of second fence on consumed stage blocks with exit 1.
    let replayed = fence_with(&stage_id, &req, &state, &clock, &entropy);
    assert_eq!(replayed.code, EXIT_BLOCKED);

    // Recovery before settlement classifies unresolved PENDING as outcome_unknown (exit 3).
    let rec_pending = recover_with(&state);
    assert_eq!(rec_pending.code, EXIT_PENDING);
    assert!(rec_pending.message.contains("outcome_unknown"));

    // Settle SUCCEEDED requires verified read-back matching expected_postcondition.
    let bad_ev = write_file(
        dir.path(),
        "bad_ev.json",
        &format!(
            r#"{{"schema_version": 1, "attempt_id": "{attempt_id}", "status": "SUCCEEDED", "read_back_verified": true, "observed_postcondition": {{"posted_version": "v999", "status": "POSTED"}}}}"#
        ),
    );
    assert_eq!(
        settle_with(&attempt_id, &bad_ev, &state, &clock).code,
        EXIT_BLOCKED
    );

    let ok_ev = write_file(
        dir.path(),
        "ok_ev.json",
        &format!(
            r#"{{"schema_version": 1, "attempt_id": "{attempt_id}", "status": "SUCCEEDED", "read_back_verified": true, "observed_postcondition": {{"status": "POSTED", "posted_version": "v7"}}}}"#
        ),
    );
    let settled = settle_with(&attempt_id, &ok_ev, &state, &clock);
    assert_eq!(settled.code, EXIT_OK, "{}", settled.message);

    // Settling again after terminal SUCCEEDED blocks replay (exit 1).
    assert_eq!(
        settle_with(&attempt_id, &ok_ev, &state, &clock).code,
        EXIT_BLOCKED
    );

    // Recovery now reports 1 succeeded and exits 0.
    let rec_done = recover_with(&state);
    assert_eq!(rec_done.code, EXIT_OK);

    // Existing `gate --help` remains intact.
    let (gate_code, _, _) = bin_run(&["gate", "--help"], None);
    assert_eq!(gate_code, 0);
}

#[test]
fn canonicalisation_expiry_clock_rollback_and_replay_invariants() {
    let dir = tempfile::tempdir().unwrap();
    let state = setup_state(dir.path());
    let _policy = setup_policy(&state, "sample-client");
    let clock = FixedClock::new(10_000);
    let entropy = SeqEntropy::new(0x41);

    // Reordered object keys yield identical stage_hash and operation_hash.
    let req_a = write_file(
        dir.path(),
        "a.json",
        &sample_request_json("v1", "500.00", "alpha"),
    );
    let req_b = write_file(
        dir.path(),
        "b.json",
        r#"{
  "preconditions": {"constraints": {"lock_closed": false}, "target_version": "v1"},
  "facts": {"items": ["row-1", "row-2"], "gst_collected": "500.00"},
  "desired": {"expected_postcondition": {"status": "POSTED", "posted_version": "v1"}, "mutation": {"status": "DRAFT", "note": "alpha", "journal_amount": "500.00", "entity": "sample-client"}, "action": "post_bas_adjustment"},
  "operation": {"target_key": {"period": "2026-Q3", "entity": "sample-client"}, "environment": "sandbox", "tenant": "fictional-practice-01", "tool": "post_journal", "system": "ledger-bridge"},
  "schema_version": 1
}"#,
    );
    let s1 = stage_with(&req_a, &state, &clock, &entropy);
    assert_eq!(s1.code, EXIT_PENDING);
    let s2 = stage_with(&req_b, &state, &clock, &entropy);
    assert_eq!(s2.code, EXIT_PENDING);
    assert_eq!(s1.payload.get("stage_hash"), s2.payload.get("stage_hash"));
    assert_eq!(
        s1.payload.get("operation_hash"),
        s2.payload.get("operation_hash")
    );

    let id1 = s1
        .payload
        .get("stage_id")
        .unwrap()
        .as_str()
        .unwrap()
        .to_string();
    let id2 = s2
        .payload
        .get("stage_id")
        .unwrap()
        .as_str()
        .unwrap()
        .to_string();

    // Terminal control escape in untrusted request field is escaped in prompt summary.
    let esc_req = write_file(
        dir.path(),
        "esc.json",
        &sample_request_json("v1", "500.00", r"line\u001b[31mred\rfake"),
    );
    let s_esc = stage_with(&esc_req, &state, &clock, &entropy);
    assert_eq!(s_esc.code, EXIT_PENDING, "{}", s_esc.message);
    let id_esc = s_esc
        .payload
        .get("stage_id")
        .unwrap()
        .as_str()
        .unwrap()
        .to_string();
    let mut esc_prompt = ScriptedPrompt::approve_expected();
    assert_eq!(
        grant_with(&id_esc, &esc_req, &state, &clock, &entropy, &mut esc_prompt).code,
        EXIT_OK
    );
    assert!(
        !esc_prompt.seen_summaries[0].contains('\x1b'),
        "{:?}",
        esc_prompt.seen_summaries[0]
    );

    // Grant capped at stage expiry, and exact boundary now >= expires_at rejects.
    clock.set(10_000 + STAGE_TTL_SECS - 120);
    let mut p = ScriptedPrompt::approve_expected();
    let g1 = grant_with(&id1, &req_a, &state, &clock, &entropy, &mut p);
    assert_eq!(g1.code, EXIT_OK);
    assert_eq!(
        g1.payload.get("expires_at"),
        Some(&drdebits::pyjson::Json::Int(
            (10_000 + STAGE_TTL_SECS).into()
        ))
    );

    // Grant expiry at now == expires_at fails AND persists expiry HWM.
    clock.set(10_000 + STAGE_TTL_SECS);
    assert_eq!(
        fence_with(&id1, &req_a, &state, &clock, &entropy).code,
        EXIT_BLOCKED
    );

    // Clock rollback after expiry observation fails with EXIT_INVALID (2).
    clock.set(10_000 + STAGE_TTL_SECS - 1);
    assert_eq!(
        fence_with(&id2, &req_b, &state, &clock, &entropy).code,
        EXIT_INVALID
    );

    // Grant at non-expired time for id2 with grant TTL boundary (599 passes, 600 fails).
    clock.set(20_000);
    let req_c = write_file(
        dir.path(),
        "c.json",
        &sample_request_json("v2", "500.00", "gamma"),
    );
    let s3 = stage_with(&req_c, &state, &clock, &entropy);
    let id3 = s3
        .payload
        .get("stage_id")
        .unwrap()
        .as_str()
        .unwrap()
        .to_string();
    let mut decline_p = ScriptedPrompt::decline();
    assert_eq!(
        grant_with(&id3, &req_c, &state, &clock, &entropy, &mut decline_p).code,
        EXIT_BLOCKED
    );

    let mut p3 = ScriptedPrompt::approve_expected();
    assert_eq!(
        grant_with(&id3, &req_c, &state, &clock, &entropy, &mut p3).code,
        EXIT_OK
    );
    // Changed target_version at fence blocks cleanly.
    let req_changed = write_file(
        dir.path(),
        "changed.json",
        &sample_request_json("v3", "500.00", "gamma"),
    );
    clock.set(20_000 + GRANT_TTL_SECS - 1);
    assert_eq!(
        fence_with(&id3, &req_changed, &state, &clock, &entropy).code,
        EXIT_BLOCKED
    );
    // Exact boundary grant_issued + GRANT_TTL_SECS blocks.
    clock.set(20_000 + GRANT_TTL_SECS);
    assert_eq!(
        fence_with(&id3, &req_c, &state, &clock, &entropy).code,
        EXIT_BLOCKED
    );

    // Invalid inputs: floats, unknown fields, duplicate keys.
    for (name, bad) in [
        (
            "float.json",
            sample_request_json("v1", "100", "x")
                .replace("\"schema_version\": 1", "\"schema_version\": 1.0"),
        ),
        (
            "unknown.json",
            sample_request_json("v1", "100", "x").replace(
                "\"constraints\": {\"lock_closed\": false}",
                "\"constraints\": {\"lock_closed\": false}, \"extra\": 1",
            ),
        ),
        (
            "dup.json",
            String::from(r#"{"schema_version": 1, "schema_version": 1}"#),
        ),
    ] {
        let p_bad = write_file(dir.path(), name, &bad);
        assert_eq!(
            stage_with(&p_bad, &state, &clock, &entropy).code,
            EXIT_INVALID,
            "{name}"
        );
    }
}

#[test]
fn concurrent_fence_allows_at_most_one_and_recovery_precedence_holds() {
    let dir = tempfile::tempdir().unwrap();
    let state = setup_state(dir.path());
    let _policy = setup_policy(&state, "sample-client");
    let req = write_file(
        dir.path(),
        "req.json",
        &sample_request_json("v5", "250.00", "concurrent"),
    );
    let clock = FixedClock::new(50_000);
    let entropy = SeqEntropy::new(0x70);

    let s = stage_with(&req, &state, &clock, &entropy);
    let stage_id = s
        .payload
        .get("stage_id")
        .unwrap()
        .as_str()
        .unwrap()
        .to_string();
    let mut prompt = ScriptedPrompt::approve_expected();
    assert_eq!(
        grant_with(&stage_id, &req, &state, &clock, &entropy, &mut prompt).code,
        EXIT_OK
    );

    let barrier = Arc::new(Barrier::new(6));
    let mut codes = Vec::new();
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..6)
            .map(|i| {
                let b = Arc::clone(&barrier);
                let req_p = req.clone();
                let st_p = state.clone();
                let sid = stage_id.clone();
                scope.spawn(move || {
                    let c = FixedClock::new(50_010);
                    let e = SeqEntropy::new(0x80 + i);
                    b.wait();
                    fence_with(&sid, &req_p, &st_p, &c, &e).code
                })
            })
            .collect();
        for h in handles {
            codes.push(h.join().unwrap());
        }
    });
    assert_eq!(
        codes.iter().filter(|&&c| c == EXIT_OK).count(),
        1,
        "{codes:?}"
    );
    assert_eq!(
        codes.iter().filter(|&&c| c == EXIT_BLOCKED).count(),
        5,
        "{codes:?}"
    );

    // Second stage settles OUTCOME_UNKNOWN -> FAILED; recover mixed precedence 2, 3, 1, 0.
    clock.set(50_020);
    let s_fail = stage_with(&req, &state, &clock, &entropy);
    assert_eq!(s_fail.code, EXIT_PENDING, "{}", s_fail.message);
    let sid_fail = s_fail
        .payload
        .get("stage_id")
        .unwrap()
        .as_str()
        .unwrap()
        .to_string();
    let mut p2 = ScriptedPrompt::approve_expected();
    assert_eq!(
        grant_with(&sid_fail, &req, &state, &clock, &entropy, &mut p2).code,
        EXIT_OK
    );
    let f_fail = fence_with(&sid_fail, &req, &state, &clock, &entropy);
    let aid_fail = f_fail
        .payload
        .get("attempt_id")
        .unwrap()
        .as_str()
        .unwrap()
        .to_string();
    let unk_ev = write_file(
        dir.path(),
        "unk.json",
        &format!(
            r#"{{"schema_version": 1, "attempt_id": "{aid_fail}", "status": "OUTCOME_UNKNOWN", "error_code": "TIMEOUT"}}"#
        ),
    );
    assert_eq!(
        settle_with(&aid_fail, &unk_ev, &state, &clock).code,
        EXIT_PENDING
    );

    let fail_ev = write_file(
        dir.path(),
        "fail.json",
        &format!(
            r#"{{"schema_version": 1, "attempt_id": "{aid_fail}", "status": "FAILED", "non_application_confirmed": true, "error_code": "HTTP_409"}}"#
        ),
    );
    assert_eq!(
        settle_with(&aid_fail, &fail_ev, &state, &clock).code,
        EXIT_BLOCKED
    );

    // Attempt 1 is still PENDING (unknown -> 3) whilst attempt 2 is FAILED (1): recover returns 3.
    assert_eq!(recover_with(&state).code, EXIT_PENDING);

    // Partial append / corruption makes recover return 2 without truncating.
    let journal = state.join("journal.jsonl");
    let before = std::fs::read(&journal).unwrap();
    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .open(&journal)
        .unwrap();
    f.write_all(b"{\"partial\":true").unwrap();
    drop(f);
    assert_eq!(recover_with(&state).code, EXIT_INVALID);
    assert!(std::fs::read(&journal).unwrap().len() > before.len());
}

#[test]
fn cli_subcommands_cover_text_and_json_modes() {
    let dir = tempfile::tempdir().unwrap();
    let state = setup_state(dir.path());
    let _policy = setup_policy(&state, "sample-client");
    let req_body = sample_request_json("v1", "10.00", "cli");
    let req = write_file(dir.path(), "req.json", &req_body);

    // Real system clock + real OS entropy stage in both text and JSON modes (including '--request-from -').
    let (c_txt, out_txt, err_txt) = bin_run(
        &[
            "stage",
            "--request-from",
            "-",
            "--state-dir",
            state.to_str().unwrap(),
        ],
        Some(req_body.as_bytes()),
    );
    assert_eq!(c_txt, 3, "{err_txt}");
    assert!(out_txt.contains("awaiting human grant"));

    let (c_json, out_json, err_json) = bin_run(
        &[
            "stage",
            "--request-from",
            req.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
            "--json",
        ],
        None,
    );
    assert_eq!(c_json, 3, "{err_json}");
    let parsed = drdebits::pyjson::loads(&out_json).unwrap();
    let stage_id = parsed
        .get("stage_id")
        .unwrap()
        .as_str()
        .unwrap()
        .to_string();

    // Removed caller-selected --policy CLI flag is rejected cleanly.
    let ext_policy = write_file(
        dir.path(),
        "ext_policy.json",
        r#"{"schema_version": 1, "bound_entity": "other-client", "lock_closed": false, "require_draft_status": false}"#,
    );
    let (c_removed, _, err_removed) = bin_run(
        &[
            "stage",
            "--request-from",
            req.to_str().unwrap(),
            "--policy",
            ext_policy.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
        ],
        None,
    );
    assert_ne!(c_removed, 0);
    assert!(err_removed.contains("--policy"), "{err_removed}");

    // Fence via CLI with missing grant exits 3 in both text and structured JSON modes (including '--request-from -').
    let (c_fence, out_fence, _) = bin_run(
        &[
            "fence",
            &stage_id,
            "--request-from",
            "-",
            "--state-dir",
            state.to_str().unwrap(),
        ],
        Some(req_body.as_bytes()),
    );
    assert_eq!(c_fence, 3);
    assert!(out_fence.contains("missing grant"));

    let (c_fence_j, out_fence_j, _) = bin_run(
        &[
            "fence",
            &stage_id,
            "--request-from",
            req.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
            "--json",
        ],
        None,
    );
    assert_eq!(c_fence_j, 3);
    let fj = drdebits::pyjson::loads(&out_fence_j).unwrap();
    assert_eq!(
        fj.get("schema_version"),
        Some(&drdebits::pyjson::Json::Int(1.into()))
    );
    assert_eq!(fj.get("status").and_then(|v| v.as_str()), Some("PENDING"));

    // Fence --json on blocked request mismatch emits structured BLOCKED JSON (never bare null).
    let req_mismatch = write_file(
        dir.path(),
        "req_mismatch.json",
        &sample_request_json("v9", "10.00", "cli"),
    );
    let (c_block_j, out_block_j, _) = bin_run(
        &[
            "fence",
            &stage_id,
            "--request-from",
            req_mismatch.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
            "--json",
        ],
        None,
    );
    assert_eq!(c_block_j, 1);
    let bj = drdebits::pyjson::loads(&out_block_j).unwrap();
    assert_eq!(
        bj.get("schema_version"),
        Some(&drdebits::pyjson::Json::Int(1.into()))
    );
    assert_eq!(bj.get("status").and_then(|v| v.as_str()), Some("BLOCKED"));

    // Stdin PII request is refused BEFORE creating any stage file or journal record.
    let sample_tfn = ["123", "456", "782"].join(" ");
    let pii_stdin = req_body.replace(
        r#""items": ["row-1", "row-2"]"#,
        &format!(r#""note": "{} {sample_tfn}""#, "tfn"),
    );
    let (c_pii, out_pii, _) = bin_run(
        &[
            "stage",
            "--request-from",
            "-",
            "--state-dir",
            state.to_str().unwrap(),
        ],
        Some(pii_stdin.as_bytes()),
    );
    assert_eq!(c_pii, 1);
    assert!(out_pii.contains("raw PII refused"));

    // Settle via CLI (`--evidence-from -`) with unknown attempt_id exits 2 cleanly on stderr.
    let missing_attempt = "f".repeat(64);
    let ev_body = format!(
        r#"{{"schema_version": 1, "attempt_id": "{missing_attempt}", "status": "OUTCOME_UNKNOWN"}}"#
    );
    let (c_settle, _, err_settle) = bin_run(
        &[
            "settle",
            &missing_attempt,
            "--evidence-from",
            "-",
            "--state-dir",
            state.to_str().unwrap(),
        ],
        Some(ev_body.as_bytes()),
    );
    assert_eq!(c_settle, 2);
    assert!(err_settle.contains("unknown attempt_id"));

    // Recover via CLI in text and JSON modes exits 0 when no unresolved attempts exist.
    let (c_rec, out_rec, _) = bin_run(&["recover", "--state-dir", state.to_str().unwrap()], None);
    assert_eq!(c_rec, 0);
    assert!(out_rec.contains("staged_unconsumed=2"));

    let (c_rec_j, out_rec_j, _) = bin_run(
        &["recover", "--state-dir", state.to_str().unwrap(), "--json"],
        None,
    );
    assert_eq!(c_rec_j, 0);
    assert!(out_rec_j.contains("\"staged_unconsumed\": 2"));
}

#[test]
fn server_side_execution_guards_refuse_and_escalate_before_persistence() {
    let dir = tempfile::tempdir().unwrap();
    let state = setup_state(dir.path());
    let clock = FixedClock::new(1_850_000_000);
    let entropy = SeqEntropy::new(0xa0);

    let host_policy = HostExecutionPolicy {
        bound_entity: "client-a".into(),
        lock_closed: false,
        lock_date: Some("2026-09-30".into()),
        require_draft_status: true,
    };
    write_host_policy_file(&state, &host_policy).unwrap();

    let make_req =
        |name: &str, target_key: &str, mutation: &str, facts: &str, constraints: &str| {
            write_file(
                dir.path(),
                name,
                &format!(
                    r#"{{
  "schema_version": 1,
  "operation": {{
    "system": "ledger-bridge",
    "tool": "ledger_write",
    "tenant": "fictional-practice-01",
    "environment": "sandbox",
    "target_key": {target_key}
  }},
  "desired": {{
    "action": "post_bill",
    "mutation": {mutation},
    "expected_postcondition": {{"status": "DRAFT"}}
  }},
  "facts": {facts},
  "preconditions": {{
    "target_version": "v1",
    "constraints": {constraints}
  }}
}}"#
                ),
            )
        };

    // 1. Wrong-entity & caller-controlled bound_entity bypasses all fail closed against HostExecutionPolicy.
    let wrong_entity = make_req(
        "wrong_entity.json",
        r#"{"entity": "client-b"}"#,
        r#"{"entity": "client-b", "transaction_date": "2026-10-05", "status": "DRAFT", "amount": "440.00"}"#,
        r#"{"total": "440.00"}"#,
        r#"{"bound_entity": "client-b"}"#,
    );
    let r_ent = stage_with(&wrong_entity, &state, &clock, &entropy);
    assert_eq!(r_ent.code, EXIT_BLOCKED, "{}", r_ent.message);
    assert!(r_ent.message.contains("cannot override host-bound entity"));

    // Even when target_key + mutation match host policy, caller constraints cannot inject a different bound_entity;
    // and when constraints omits bound_entity whilst target_key + mutation switch to client-b, host policy blocks.
    let mismatch_target = make_req(
        "mismatch_target.json",
        r#"{"entity": "client-b"}"#,
        r#"{"entity": "client-a", "transaction_date": "2026-10-05", "status": "DRAFT"}"#,
        r#"{}"#,
        r#"{}"#,
    );
    let r_mt = stage_with(&mismatch_target, &state, &clock, &entropy);
    assert_eq!(r_mt.code, EXIT_BLOCKED, "{}", r_mt.message);
    assert!(r_mt.message.contains("wrong-entity write refused"));

    let mismatch_mut = make_req(
        "mismatch_mut.json",
        r#"{"entity": "client-a"}"#,
        r#"{"entity": "client-b", "transaction_date": "2026-10-05", "status": "DRAFT"}"#,
        r#"{}"#,
        r#"{}"#,
    );
    assert_eq!(
        stage_with(&mismatch_mut, &state, &clock, &entropy).code,
        EXIT_BLOCKED
    );

    // Missing entity in target_key or mutation is refused fail-closed.
    for (name, tk, mut_body) in [
        (
            "missing_tk_entity.json",
            r#""acc-42""#,
            r#"{"entity": "client-a", "transaction_date": "2026-10-05", "status": "DRAFT"}"#,
        ),
        (
            "missing_mut_entity.json",
            r#"{"entity": "client-a"}"#,
            r#"{"transaction_date": "2026-10-05", "status": "DRAFT"}"#,
        ),
    ] {
        let p = make_req(name, tk, mut_body, r#"{}"#, r#"{}"#);
        assert_eq!(
            stage_with(&p, &state, &clock, &entropy).code,
            EXIT_BLOCKED,
            "{name}"
        );
    }

    // Non-string entity in target_key or mutation fails closed (EXIT_INVALID).
    for (name, tk, mut_body) in [
        (
            "non_str_tk_entity.json",
            r#"{"entity": ["client-a"]}"#,
            r#"{"entity": "client-a", "transaction_date": "2026-10-05", "status": "DRAFT"}"#,
        ),
        (
            "non_str_mut_entity.json",
            r#"{"entity": "client-a"}"#,
            r#"{"entity": 123, "transaction_date": "2026-10-05", "status": "DRAFT"}"#,
        ),
    ] {
        let p = make_req(name, tk, mut_body, r#"{}"#, r#"{}"#);
        assert_eq!(
            stage_with(&p, &state, &clock, &entropy).code,
            EXIT_INVALID,
            "{name}"
        );
    }

    // 2. Host lock_closed & lock_date cannot be omitted or weakened by caller constraints,
    //    and conflicting/shadowed transaction dates fail closed.
    let closed_host_policy = HostExecutionPolicy {
        lock_closed: true,
        ..host_policy.clone()
    };
    write_host_policy_file(&state, &closed_host_policy).unwrap();
    let omit_constraints_req = make_req(
        "omit_constraints.json",
        r#"{"entity": "client-a"}"#,
        r#"{"entity": "client-a", "transaction_date": "2026-10-05", "status": "DRAFT"}"#,
        r#"{}"#,
        r#"{}"#,
    );
    assert_eq!(
        stage_with(&omit_constraints_req, &state, &clock, &entropy).code,
        EXIT_BLOCKED
    );

    let try_open_lock = make_req(
        "try_open_lock.json",
        r#"{"entity": "client-a"}"#,
        r#"{"entity": "client-a", "transaction_date": "2026-10-05", "status": "DRAFT"}"#,
        r#"{}"#,
        r#"{"lock_closed": false}"#,
    );
    assert_eq!(
        stage_with(&try_open_lock, &state, &clock, &entropy).code,
        EXIT_BLOCKED
    );
    write_host_policy_file(&state, &host_policy).unwrap();

    let caller_closed_lock = make_req(
        "caller_closed_lock.json",
        r#"{"entity": "client-a"}"#,
        r#"{"entity": "client-a", "transaction_date": "2026-10-05", "status": "DRAFT"}"#,
        r#"{}"#,
        r#"{"lock_closed": true}"#,
    );
    assert_eq!(
        stage_with(&caller_closed_lock, &state, &clock, &entropy).code,
        EXIT_BLOCKED
    );

    let conflict_dates = make_req(
        "conflict_dates.json",
        r#"{"entity": "client-a"}"#,
        r#"{"entity": "client-a", "date": "2026-10-06", "status": "DRAFT"}"#,
        r#"{}"#,
        r#"{"transaction_date": "2026-10-05"}"#,
    );
    let r_cd = stage_with(&conflict_dates, &state, &clock, &entropy);
    assert_eq!(r_cd.code, EXIT_BLOCKED);
    assert!(r_cd.message.contains("conflicting transaction dates"));

    let pre_lock = make_req(
        "pre_lock.json",
        r#"{"entity": "client-a"}"#,
        r#"{"entity": "client-a", "date": "2026-09-30", "status": "DRAFT"}"#,
        r#"{}"#,
        r#"{}"#,
    );
    let r_lock = stage_with(&pre_lock, &state, &clock, &entropy);
    assert_eq!(r_lock.code, EXIT_BLOCKED, "{}", r_lock.message);
    assert!(r_lock.message.contains("pre-lock-date write refused"));

    let weaker_lock_date = make_req(
        "weaker_lock_date.json",
        r#"{"entity": "client-a"}"#,
        r#"{"entity": "client-a", "date": "2026-09-30", "status": "DRAFT"}"#,
        r#"{}"#,
        r#"{"lock_date": "2026-09-01"}"#,
    );
    assert_eq!(
        stage_with(&weaker_lock_date, &state, &clock, &entropy).code,
        EXIT_BLOCKED
    );

    // Date shadowing bypass (`constraints.transaction_date` after lock, `mutation.date` before lock)
    // and conflicting supplied dates both fail closed.
    let shadowed_date = make_req(
        "shadowed_date.json",
        r#"{"entity": "client-a"}"#,
        r#"{"entity": "client-a", "date": "2026-09-25", "status": "DRAFT"}"#,
        r#"{}"#,
        r#"{"transaction_date": "2026-10-05"}"#,
    );
    assert_eq!(
        stage_with(&shadowed_date, &state, &clock, &entropy).code,
        EXIT_BLOCKED
    );

    let missing_tx_date = make_req(
        "missing_tx_date.json",
        r#"{"entity": "client-a"}"#,
        r#"{"entity": "client-a", "status": "DRAFT"}"#,
        r#"{}"#,
        r#"{}"#,
    );
    assert_eq!(
        stage_with(&missing_tx_date, &state, &clock, &entropy).code,
        EXIT_BLOCKED
    );

    // 3. Draft-by-default enforced by HostExecutionPolicy even when omitted or weakened in constraints.
    let non_draft_omitted = make_req(
        "non_draft_omitted.json",
        r#"{"entity": "client-a"}"#,
        r#"{"entity": "client-a", "transaction_date": "2026-10-05", "status": "AUTHORISED"}"#,
        r#"{}"#,
        r#"{}"#,
    );
    let r_draft = stage_with(&non_draft_omitted, &state, &clock, &entropy);
    assert_eq!(r_draft.code, EXIT_BLOCKED, "{}", r_draft.message);
    assert!(r_draft.message.contains("draft-by-default"));

    let non_draft_weaken = make_req(
        "non_draft_weaken.json",
        r#"{"entity": "client-a"}"#,
        r#"{"entity": "client-a", "transaction_date": "2026-10-05", "status": "AUTHORISED"}"#,
        r#"{}"#,
        r#"{"require_draft_status": false}"#,
    );
    assert_eq!(
        stage_with(&non_draft_weaken, &state, &clock, &entropy).code,
        EXIT_BLOCKED
    );

    let bad_status_type = make_req(
        "bad_status_type.json",
        r#"{"entity": "client-a"}"#,
        r#"{"entity": "client-a", "transaction_date": "2026-10-05", "status": 1}"#,
        r#"{}"#,
        r#"{}"#,
    );
    assert_eq!(
        stage_with(&bad_status_type, &state, &clock, &entropy).code,
        EXIT_INVALID
    );

    // 4. Duplicate bill escalation + non-string bill_key / existing_bill_keys rejection.
    let dup_key = make_req(
        "dup_key.json",
        r#"{"entity": "client-a"}"#,
        r#"{"entity": "client-a", "transaction_date": "2026-10-05", "bill_key": "sup-01-inv-9042", "status": "DRAFT"}"#,
        r#"{}"#,
        r#"{"existing_bill_keys": ["sup-01-inv-9042"]}"#,
    );
    let r_dup = stage_with(&dup_key, &state, &clock, &entropy);
    assert_eq!(r_dup.code, EXIT_PENDING, "{}", r_dup.message);
    assert_eq!(
        r_dup.payload.get("status").and_then(|v| v.as_str()),
        Some("ESCALATED_REVIEW_TASK")
    );
    assert_eq!(
        stage_with(
            &make_req(
                "dup_flag.json",
                r#"{"entity": "client-a"}"#,
                r#"{"entity": "client-a", "transaction_date": "2026-10-05", "status": "DRAFT"}"#,
                r#"{}"#,
                r#"{"duplicate_detected": true}"#,
            ),
            &state,
            &clock,
            &entropy
        )
        .code,
        EXIT_PENDING
    );
    for (name, mut_json, con_json) in [
        (
            "bad_bill_key.json",
            r#"{"entity": "client-a", "transaction_date": "2026-10-05", "bill_key": 123, "status": "DRAFT"}"#,
            r#"{}"#,
        ),
        (
            "bad_existing_key_item.json",
            r#"{"entity": "client-a", "transaction_date": "2026-10-05", "bill_key": "k1", "status": "DRAFT"}"#,
            r#"{"existing_bill_keys": ["ok", 99]}"#,
        ),
    ] {
        let p = make_req(
            name,
            r#"{"entity": "client-a"}"#,
            mut_json,
            r#"{}"#,
            con_json,
        );
        assert_eq!(
            stage_with(&p, &state, &clock, &entropy).code,
            EXIT_INVALID,
            "{name}"
        );
    }

    // 5. Raw unmasked PII (nested sensitive objects/arrays, unlabelled IDs, mask bypasses, keys)
    //    is refused BEFORE disk persistence (including in-memory stage_bytes_with).
    let sample_tfn = ["123", "456", "782"].join(" ");
    let joined_tfn = ["123", "456", "782"].join("");
    let sample_bsb = ["062", "000"].join("-");
    let joined_bsb = ["062", "000"].join("");
    let sample_abn = ["51", "824", "753", "556"].join(" ");
    let joined_abn = ["51", "824", "753", "556"].join("");
    let sample_med = ["2123", "45678", "1"].join(" ");
    let joined_med = ["2123", "45678", "1"].join("");
    for (label, facts) in [
        ("tfn_key", format!(r#"{{"{}": "{sample_tfn}"}}"#, "tfn")),
        (
            "tfn_nested_obj",
            format!(r#"{{"{}": {{"nested": ["123"]}}}}"#, "tfn"),
        ),
        (
            "bank_nested_int",
            r#"{"bank_account": {"sub": {"acct": 998877}}}"#.to_string(),
        ),
        (
            "contact_name_x_bypass",
            r#"{"contact_name": "Alex Citizen"}"#.to_string(),
        ),
        (
            "full_name_xavier_bypass",
            r#"{"full_name": "Xavier Smith"}"#.to_string(),
        ),
        (
            "name_partial_digits",
            r#"{"employee_name": "***-000"}"#.to_string(),
        ),
        (
            "salary_approx_bypass",
            r#"{"salary": "approx 5000"}"#.to_string(),
        ),
        ("short_x_mask", r#"{"account_number": "x1234"}"#.to_string()),
        ("empty_tfn", format!(r#"{{"{}": ""}}"#, "tfn")),
        (
            "unlabelled_tfn",
            format!(r#"{{"note": "Ref {joined_tfn}"}}"#),
        ),
        (
            "unlabelled_bsb_hyphen",
            format!(r#"{{"note": "Pay {sample_bsb}"}}"#),
        ),
        (
            "unlabelled_bsb_joined",
            format!(r#"{{"note": "Pay {joined_bsb}"}}"#),
        ),
        (
            "unlabelled_abn_joined",
            format!(r#"{{"note": "Supplier {joined_abn}"}}"#),
        ),
        (
            "unlabelled_med_joined",
            format!(r#"{{"note": "Card {joined_med}"}}"#),
        ),
        (
            "bsb_text",
            format!(r#"{{"note": "Pay {} {sample_bsb} now"}}"#, "BSB"),
        ),
        (
            "abn_text",
            format!(r#"{{"note": "Supplier {sample_abn}"}}"#),
        ),
        ("medicare", format!(r#"{{"note": "Card {sample_med}"}}"#)),
        ("salary_int", r#"{"salary": 120000}"#.to_string()),
        ("bad_mask_order", r#"{"bsb": "062-***"}"#.to_string()),
        (
            "too_many_digits",
            r#"{"bank_account": "****12345"}"#.to_string(),
        ),
    ] {
        let pii_req = make_req(
            &format!("pii_{label}.json"),
            r#"{"entity": "client-a"}"#,
            r#"{"entity": "client-a", "transaction_date": "2026-10-05", "status": "DRAFT"}"#,
            &facts,
            r#"{}"#,
        );
        let bytes = std::fs::read(&pii_req).unwrap();
        let res_mem = stage_bytes_with(&bytes, &state, &clock, &entropy);
        let res = stage_with(&pii_req, &state, &clock, &entropy);
        for outcome in [&res_mem, &res] {
            assert_eq!(outcome.code, EXIT_BLOCKED, "{label}: {}", outcome.message);
            assert!(
                outcome.message.contains("raw PII refused"),
                "{label}: {}",
                outcome.message
            );
            assert!(!outcome.message.contains(&sample_tfn), "{label}");
            assert!(!outcome.message.contains(&joined_tfn), "{label}");
            assert!(!outcome.message.contains(&sample_bsb), "{label}");
        }
    }
    // Nothing was staged or appended to journal.jsonl across all prior refusals/escalations.
    assert!(
        std::fs::read_dir(state.join("stages"))
            .unwrap()
            .next()
            .is_none()
    );
    assert_eq!(
        std::fs::metadata(state.join("journal.jsonl"))
            .unwrap()
            .len(),
        0
    );

    // 6. Malformed policy constraint types & conflicting dates fail closed (EXIT_INVALID / EXIT_BLOCKED).
    for (name, bad_c) in [
        ("bad_bound", r#"{"bound_entity": 123}"#),
        ("bad_closed", r#"{"lock_closed": "false"}"#),
        ("bad_lock_str", r#"{"lock_date": 20260930}"#),
        ("bad_lock_len", r#"{"lock_date": "20260930"}"#),
        ("bad_lock_iso", r#"{"lock_date": "2026-99-99"}"#),
        ("bad_draft", r#"{"require_draft_status": "true"}"#),
        ("bad_dup", r#"{"duplicate_detected": 1}"#),
        ("bad_keys", r#"{"existing_bill_keys": "inv-1"}"#),
    ] {
        let bad_req = make_req(
            &format!("{name}.json"),
            r#"{"entity": "client-a"}"#,
            r#"{"entity": "client-a", "transaction_date": "2026-10-05", "status": "DRAFT"}"#,
            r#"{}"#,
            bad_c,
        );
        assert_eq!(
            stage_with(&bad_req, &state, &clock, &entropy).code,
            EXIT_INVALID,
            "{name}"
        );
    }

    // 7. Properly masked PII (including pure mask on name + masked digits + safe decimal amounts)
    //    and valid post-lock-date DRAFT bound-entity request succeeds end-to-end;
    //    host policy drift (tightening OR weakening) between stage/grant and fence blocks fail-closed;
    //    evidence carrying raw PII fails settle before journal write.
    let valid = make_req(
        "valid_masked.json",
        r#"{"entity": "client-a"}"#,
        r#"{"entity": "client-a", "transaction_date": "2026-10-01", "status": "DRAFT"}"#,
        r#"{"tfn": "[REDACTED]", "bsb": "***-000", "contact_name": "****", "amount": "123456789.00", "epoch": "1850000000", "items": ["ok"], "extra": null}"#,
        r#"{"bound_entity": "client-a", "lock_closed": false, "lock_date": "2026-09-30", "require_draft_status": true, "existing_bill_keys": ["other-bill"]}"#,
    );
    let staged = stage_with(&valid, &state, &clock, &entropy);
    assert_eq!(staged.code, EXIT_PENDING, "{}", staged.message);
    let stage_id = staged
        .payload
        .get("stage_id")
        .unwrap()
        .as_str()
        .unwrap()
        .to_string();

    // Grant & fence reject a swapped request violating execution policy or drifted host policy.
    let swapped = make_req(
        "swapped_bad.json",
        r#"{"entity": "client-b"}"#,
        r#"{"entity": "client-b", "transaction_date": "2026-10-01", "status": "DRAFT"}"#,
        r#"{}"#,
        r#"{}"#,
    );
    let mut prompt = ScriptedPrompt::approve_expected();
    assert_eq!(
        grant_with(&stage_id, &swapped, &state, &clock, &entropy, &mut prompt).code,
        EXIT_BLOCKED
    );
    assert_eq!(
        fence_with(&stage_id, &swapped, &state, &clock, &entropy).code,
        EXIT_BLOCKED
    );

    // Weakening host-policy.json between stage and grant blocks grant fail-closed.
    let weakened_between_stage_and_grant = HostExecutionPolicy {
        lock_date: None,
        require_draft_status: false,
        ..host_policy.clone()
    };
    write_host_policy_file(&state, &weakened_between_stage_and_grant).unwrap();
    let r_grant_drift = grant_with(&stage_id, &valid, &state, &clock, &entropy, &mut prompt);
    assert_eq!(
        r_grant_drift.code, EXIT_BLOCKED,
        "{}",
        r_grant_drift.message
    );
    assert!(
        r_grant_drift
            .message
            .contains("host policy changed since request was staged")
    );
    write_host_policy_file(&state, &host_policy).unwrap();

    let g = grant_with(&stage_id, &valid, &state, &clock, &entropy, &mut prompt);
    assert_eq!(g.code, EXIT_OK, "{}", g.message);

    // If host-policy.json drifts (either tightened or weakened) between grant and fence, fence fails closed!
    for drifted in [
        HostExecutionPolicy {
            lock_date: Some("2026-10-02".into()),
            ..host_policy.clone()
        },
        HostExecutionPolicy {
            require_draft_status: false,
            ..host_policy.clone()
        },
        HostExecutionPolicy {
            bound_entity: "client-b".into(),
            ..host_policy.clone()
        },
    ] {
        write_host_policy_file(&state, &drifted).unwrap();
        let r_fence_drift = fence_with(&stage_id, &valid, &state, &clock, &entropy);
        assert_eq!(
            r_fence_drift.code, EXIT_BLOCKED,
            "{}",
            r_fence_drift.message
        );
        assert!(
            r_fence_drift
                .message
                .contains("host policy changed since request was staged")
        );
    }
    write_host_policy_file(&state, &host_policy).unwrap();

    let f = fence_with(&stage_id, &valid, &state, &clock, &entropy);
    assert_eq!(f.code, EXIT_OK, "{}", f.message);
    let attempt_id = f
        .payload
        .get("attempt_id")
        .unwrap()
        .as_str()
        .unwrap()
        .to_string();

    let pii_ev = write_file(
        dir.path(),
        "pii_ev.json",
        &format!(
            r#"{{"schema_version": 1, "attempt_id": "{attempt_id}", "status": "OUTCOME_UNKNOWN", "error_code": "{} {sample_tfn}"}}"#,
            "TFN"
        ),
    );
    assert_eq!(
        settle_with(&attempt_id, &pii_ev, &state, &clock).code,
        EXIT_BLOCKED
    );
}

#[test]
fn state_anchored_host_policy_missing_hardlink_and_tamper_fail_closed() {
    let dir = tempfile::tempdir().unwrap();
    let state = setup_state(dir.path());
    let clock = FixedClock::new(1_860_000_000);
    let entropy = SeqEntropy::new(0xc0);
    let req = write_file(
        dir.path(),
        "req.json",
        &sample_request_json("v1", "100.00", "anchored"),
    );

    // 1. Missing <state_dir>/host-policy.json fails closed (EXIT_INVALID) on both API and CLI.
    assert_eq!(
        stage_with(&req, &state, &clock, &entropy).code,
        EXIT_INVALID
    );
    let (cli_missing, _, err_missing) = bin_run(
        &[
            "stage",
            "--request-from",
            req.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
        ],
        None,
    );
    assert_eq!(cli_missing, i32::from(EXIT_INVALID), "{err_missing}");
    assert!(err_missing.contains("host-policy.json"), "{err_missing}");

    // 2. Extra hardlink to <state_dir>/host-policy.json (nlink > 1) fails closed (EXIT_INVALID).
    let policy = setup_policy(&state, "sample-client");
    let alias = dir.path().join("host-policy-hardlink.json");
    std::fs::hard_link(state.join("host-policy.json"), &alias).unwrap();
    assert_eq!(
        stage_with(&req, &state, &clock, &entropy).code,
        EXIT_INVALID
    );
    std::fs::remove_file(&alias).unwrap();

    // 3. Stage, grant and fence bind identical policy_hash end-to-end.
    let staged = stage_with(&req, &state, &clock, &entropy);
    assert_eq!(staged.code, EXIT_PENDING, "{}", staged.message);
    let stage_id = staged
        .payload
        .get("stage_id")
        .unwrap()
        .as_str()
        .unwrap()
        .to_string();
    let staged_policy_hash = staged
        .payload
        .get("policy_hash")
        .unwrap()
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(staged_policy_hash.len(), 64);

    let mut prompt = ScriptedPrompt::approve_expected();
    let granted = grant_with(&stage_id, &req, &state, &clock, &entropy, &mut prompt);
    assert_eq!(granted.code, EXIT_OK, "{}", granted.message);
    assert_eq!(
        granted.payload.get("policy_hash").and_then(|v| v.as_str()),
        Some(staged_policy_hash.as_str())
    );

    // 4. Weakening <state_dir>/host-policy.json before fence blocks even when request matches.
    write_host_policy_file(
        &state,
        &HostExecutionPolicy {
            lock_date: Some("2020-01-01".into()),
            ..policy.clone()
        },
    )
    .unwrap();
    assert_eq!(
        fence_with(&stage_id, &req, &state, &clock, &entropy).code,
        EXIT_BLOCKED
    );

    write_host_policy_file(&state, &policy).unwrap();
    let fenced = fence_with(&stage_id, &req, &state, &clock, &entropy);
    assert_eq!(fenced.code, EXIT_OK, "{}", fenced.message);
    assert_eq!(
        fenced.payload.get("policy_hash").and_then(|v| v.as_str()),
        Some(staged_policy_hash.as_str())
    );
}

#[test]
fn concurrent_policy_update_serialises_behind_journal_lock_on_grant_and_fence() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    struct SpawnPolicyWriterOnEntropy {
        state: PathBuf,
        new_policy: HostExecutionPolicy,
        byte: u8,
        done: Arc<AtomicBool>,
        handle: std::cell::RefCell<Option<std::thread::JoinHandle<()>>>,
    }

    impl Entropy for SpawnPolicyWriterOnEntropy {
        fn random_id_hex(&self) -> Result<String, Fail> {
            let (tx, rx) = std::sync::mpsc::channel();
            let st = self.state.clone();
            let pol = self.new_policy.clone();
            let done = Arc::clone(&self.done);
            let h = std::thread::spawn(move || {
                tx.send(()).unwrap();
                write_host_policy_file(&st, &pol).unwrap();
                done.store(true, Ordering::SeqCst);
            });
            rx.recv().unwrap();
            std::thread::sleep(std::time::Duration::from_millis(50));
            assert!(
                !self.done.load(Ordering::SeqCst),
                "write_host_policy_file bypassed journal lock before durable commit"
            );
            *self.handle.borrow_mut() = Some(h);
            Ok(format!("{:02x}", self.byte).repeat(32))
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let state = setup_state(dir.path());
    let strong_policy = HostExecutionPolicy {
        bound_entity: "sample-client".into(),
        lock_closed: false,
        lock_date: Some("2026-01-01".into()),
        require_draft_status: true,
    };
    let weak_policy = HostExecutionPolicy {
        lock_date: None,
        require_draft_status: false,
        ..strong_policy.clone()
    };
    write_host_policy_file(&state, &strong_policy).unwrap();

    let req = write_file(
        dir.path(),
        "req.json",
        &sample_request_json("v1", "100.00", "lock-race").replace(
            r#""status": "DRAFT""#,
            r#""status": "DRAFT", "transaction_date": "2026-02-01""#,
        ),
    );
    let clock = FixedClock::new(1_860_100_000);
    let entropy = SeqEntropy::new(0xd0);

    let staged = stage_with(&req, &state, &clock, &entropy);
    assert_eq!(staged.code, EXIT_PENDING, "{}", staged.message);
    let stage_id = staged
        .payload
        .get("stage_id")
        .unwrap()
        .as_str()
        .unwrap()
        .to_string();

    // 1. Mid-grant exclusive lock serialises concurrent write_host_policy_file until GRANTED commits.
    let grant_done = Arc::new(AtomicBool::new(false));
    let grant_ent = SpawnPolicyWriterOnEntropy {
        state: state.clone(),
        new_policy: weak_policy.clone(),
        byte: 0x33,
        done: Arc::clone(&grant_done),
        handle: std::cell::RefCell::new(None),
    };
    let mut prompt = ScriptedPrompt::approve_expected();
    let granted = grant_with(&stage_id, &req, &state, &clock, &grant_ent, &mut prompt);
    assert_eq!(granted.code, EXIT_OK, "{}", granted.message);
    grant_ent
        .handle
        .borrow_mut()
        .take()
        .unwrap()
        .join()
        .unwrap();
    assert!(grant_done.load(Ordering::SeqCst));

    // Post-grant policy update before fence deterministically fails closed with EXIT_BLOCKED.
    let blocked_fence = fence_with(&stage_id, &req, &state, &clock, &entropy);
    assert_eq!(
        blocked_fence.code, EXIT_BLOCKED,
        "{}",
        blocked_fence.message
    );
    assert!(
        blocked_fence
            .message
            .contains("host policy changed since request was staged")
    );

    // 2. Restore original policy and verify mid-fence exclusive lock serialises write_host_policy_file
    //    until OUTBOX PENDING commits cleanly, whilst a fresh post-stage update before grant fails closed.
    write_host_policy_file(&state, &strong_policy).unwrap();
    let fence_done = Arc::new(AtomicBool::new(false));
    let fence_ent = SpawnPolicyWriterOnEntropy {
        state: state.clone(),
        new_policy: weak_policy.clone(),
        byte: 0x44,
        done: Arc::clone(&fence_done),
        handle: std::cell::RefCell::new(None),
    };
    let fenced = fence_with(&stage_id, &req, &state, &clock, &fence_ent);
    assert_eq!(fenced.code, EXIT_OK, "{}", fenced.message);
    fence_ent
        .handle
        .borrow_mut()
        .take()
        .unwrap()
        .join()
        .unwrap();
    assert!(fence_done.load(Ordering::SeqCst));
    assert_eq!(recover_with(&state).code, EXIT_PENDING);

    // 3. Post-stage policy weakening before grant also deterministically rejects with EXIT_BLOCKED.
    write_host_policy_file(&state, &strong_policy).unwrap();
    let s2 = stage_with(&req, &state, &clock, &entropy);
    assert_eq!(s2.code, EXIT_PENDING, "{}", s2.message);
    let sid2 = s2
        .payload
        .get("stage_id")
        .unwrap()
        .as_str()
        .unwrap()
        .to_string();
    write_host_policy_file(&state, &weak_policy).unwrap();
    let mut prompt2 = ScriptedPrompt::approve_expected();
    let blocked_grant = grant_with(&sid2, &req, &state, &clock, &entropy, &mut prompt2);
    assert_eq!(
        blocked_grant.code, EXIT_BLOCKED,
        "{}",
        blocked_grant.message
    );
    assert!(
        blocked_grant
            .message
            .contains("host policy changed since request was staged")
    );
}
