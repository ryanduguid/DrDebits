// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: Apache-2.0

//! Stage, grant, fence, settle and recover control for external writes.
//!
//! Security boundary note: a same-principal CLI cannot isolate credentials or
//! forge-proof approval from an automated agent running as the same OS user.
//! Deploy this control inside a trusted host boundary: keep external-write
//! credentials and write access to the private state directory under a
//! separate trusted principal, mint grants only from an independently
//! authenticated human surface, and dispatch conditional writes against the
//! verified target version inside the trusted adapter only after `fence`
//! succeeds.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{File, Metadata, OpenOptions};
use std::io::{self, BufRead, IsTerminal, Read as _, Seek, SeekFrom, Write as _};
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;
use std::time::{SystemTime, UNIX_EPOCH};

use num_bigint::BigInt;
use regex::Regex;
use sha2::{Digest, Sha256};

use crate::error::{Fail, fault};
use crate::pyjson::{self, Json};

pub const SCHEMA_VERSION: i64 = 1;
pub const STAGE_TTL_SECS: i64 = 30 * 60;
pub const GRANT_TTL_SECS: i64 = 10 * 60;

pub const EXIT_OK: u8 = 0;
pub const EXIT_BLOCKED: u8 = 1;
pub const EXIT_INVALID: u8 = 2;
pub const EXIT_PENDING: u8 = 3;

const MAX_INPUT_BYTES: u64 = 1 << 20;
const MAX_JOURNAL_BYTES: u64 = 16 << 20;
const MAX_JSON_DEPTH: usize = 64;
const MAX_IDENT_CHARS: usize = 256;
const MAX_ERROR_CODE_CHARS: usize = 128;
const MAX_INT_DIGITS: usize = 128;
const MAX_PROMPT_LINE_BYTES: u64 = 256;

const DOMAIN_OPERATION: &str = "drdebits.control.operation.v1";
const DOMAIN_STAGE_REQUEST: &str = "drdebits.control.stage_request.v1";
const DOMAIN_POSTCONDITION: &str = "drdebits.control.postcondition.v1";
const DOMAIN_EVIDENCE: &str = "drdebits.control.evidence.v1";
const DOMAIN_JOURNAL_RECORD: &str = "drdebits.control.journal_record.v1";
const DOMAIN_HOST_POLICY: &str = "drdebits.control.host_policy.v1";
const HOST_POLICY_FILENAME: &str = "host-policy.json";

#[derive(clap::Args)]
pub struct StageArgs {
    /// Path to the versioned stage request JSON file, or '-' to read stdin in memory before persistence.
    #[arg(long)]
    request_from: String,
    /// Path to the pre-provisioned private control state directory holding `host-policy.json`.
    #[arg(long)]
    state_dir: String,
    /// Print structured JSON output.
    #[arg(long)]
    json: bool,
}

#[derive(clap::Args)]
pub struct GrantArgs {
    /// 64-character hex stage identifier to approve.
    stage_id: String,
    /// Path to the versioned request JSON file being approved.
    #[arg(long)]
    request_from: String,
    /// Path to the pre-provisioned private control state directory holding `host-policy.json`.
    #[arg(long)]
    state_dir: String,
    /// Print structured JSON output.
    #[arg(long)]
    json: bool,
}

#[derive(clap::Args)]
pub struct FenceArgs {
    /// 64-character hex stage identifier to fence before dispatch.
    stage_id: String,
    /// Path to the live-checked request JSON file at dispatch time, or '-' to read stdin in memory.
    #[arg(long)]
    request_from: String,
    /// Path to the pre-provisioned private control state directory holding `host-policy.json`.
    #[arg(long)]
    state_dir: String,
    /// Print structured JSON output.
    #[arg(long)]
    json: bool,
}

#[derive(clap::Args)]
pub struct SettleArgs {
    /// 64-character hex attempt identifier returned by `fence`.
    attempt_id: String,
    /// Path to the settlement evidence JSON file, or '-' to read stdin in memory before journal write.
    #[arg(long)]
    evidence_from: String,
    /// Path to the pre-provisioned private control state directory.
    #[arg(long)]
    state_dir: String,
    /// Print structured JSON output.
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostExecutionPolicy {
    pub bound_entity: String,
    pub lock_closed: bool,
    pub lock_date: Option<String>,
    pub require_draft_status: bool,
}

#[derive(clap::Args)]
pub struct RecoverArgs {
    /// Path to the pre-provisioned private control state directory.
    #[arg(long)]
    state_dir: String,
    /// Print structured JSON output.
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    pub code: u8,
    pub payload: Json,
    pub message: String,
}

impl Outcome {
    fn of(code: u8, payload: Json, message: impl Into<String>) -> Self {
        Self {
            code,
            payload,
            message: message.into(),
        }
    }
}

fn run_outcome(cmd: &str, f: impl FnOnce() -> Result<Outcome, Fail>) -> Outcome {
    match f() {
        Ok(out) => out,
        Err(e) => Outcome::of(EXIT_INVALID, Json::Null, format!("{cmd}: {e}")),
    }
}

pub trait Clock {
    fn now_utc(&self) -> Result<i64, Fail>;
}

pub struct SystemClock;

impl Clock for SystemClock {
    fn now_utc(&self) -> Result<i64, Fail> {
        epoch_seconds(SystemTime::now())
    }
}

fn epoch_seconds(now: SystemTime) -> Result<i64, Fail> {
    let dur = now
        .duration_since(UNIX_EPOCH)
        .map_err(|_| Fail::Os("system clock is before Unix epoch".into()))?;
    Ok(i64::try_from(dur.as_secs()).unwrap_or(i64::MAX))
}

pub trait Entropy {
    fn random_id_hex(&self) -> Result<String, Fail>;
}

pub struct OsEntropy;

fn entropy_err(err: getrandom::Error) -> Fail {
    Fail::Os(format!("OS randomness failed: {err}"))
}

impl Entropy for OsEntropy {
    fn random_id_hex(&self) -> Result<String, Fail> {
        fault_err("control_entropy")?;
        let mut buf = [0u8; 32];
        getrandom::fill(&mut buf).map_err(entropy_err)?;
        Ok(hex_encode(&buf))
    }
}

pub trait ApprovalPrompt {
    fn confirm(&mut self, summary: &str, expected_phrase: &str) -> Result<bool, Fail>;
}

pub struct TerminalApproval;

impl ApprovalPrompt for TerminalApproval {
    fn confirm(&mut self, summary: &str, expected_phrase: &str) -> Result<bool, Fail> {
        let tty_ok = io::stdin().is_terminal() && io::stderr().is_terminal();
        confirm_tty_or_with(
            tty_ok,
            io::stdin().lock(),
            io::stderr().lock(),
            summary,
            expected_phrase,
        )
    }
}

fn confirm_tty_or_with<R: BufRead, W: io::Write>(
    tty_ok: bool,
    reader: R,
    writer: W,
    summary: &str,
    expected_phrase: &str,
) -> Result<bool, Fail> {
    if !tty_ok {
        return Err(Fail::Harness(
            "grant requires an interactive terminal on stdin and stderr".into(),
        ));
    }
    confirm_with_io(reader, writer, summary, expected_phrase)
}

fn confirm_with_io<R: BufRead, W: io::Write>(
    reader: R,
    mut writer: W,
    summary: &str,
    expected_phrase: &str,
) -> Result<bool, Fail> {
    ctx_io(
        writeln!(
            writer,
            "{summary}\nType exactly '{expected_phrase}' to approve:"
        )
        .and_then(|()| writer.flush()),
        "writing approval prompt",
    )?;
    let mut bytes = Vec::new();
    ctx_io(
        reader
            .take(MAX_PROMPT_LINE_BYTES + 1)
            .read_until(b'\n', &mut bytes),
        "reading approval confirmation",
    )?;
    if bytes.len() as u64 > MAX_PROMPT_LINE_BYTES {
        return Ok(false);
    }
    let Ok(line) = std::str::from_utf8(&bytes) else {
        return Ok(false);
    };
    Ok(line.trim_end_matches(['\r', '\n']) == expected_phrase)
}

fn io_err<T>(res: io::Result<T>, op: &str, path: &Path) -> Result<T, Fail> {
    res.map_err(|e| Fail::Os(format!("{op} {}: {e}", path.display())))
}

fn ctx_io<T>(res: io::Result<T>, ctx: &str) -> Result<T, Fail> {
    res.map_err(|e| Fail::Os(format!("{ctx}: {e}")))
}

fn fault_err(step: &str) -> Result<(), Fail> {
    fault(step).map_err(|e| Fail::Os(e.to_string()))
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

fn domain_sha256(domain: &str, payload: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update((domain.len() as u64).to_be_bytes());
    h.update(domain.as_bytes());
    h.update((payload.len() as u64).to_be_bytes());
    h.update(payload);
    hex_encode(&h.finalize())
}

fn is_valid_hex_id(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Control and format characters and line and paragraph separators, which can
/// hide or reorder the text around them.
static UNPRINTABLE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]").expect("pattern"));

fn escape_terminal(text: &str) -> String {
    UNPRINTABLE_RE
        .replace_all(text, |c: &regex::Captures<'_>| {
            c[0].escape_unicode().to_string()
        })
        .into_owned()
}

// --- Iterative strict JSON validation & canonicalisation ---

enum EmitStep<'a> {
    Val(&'a Json, usize),
    Raw(&'static str),
    Key(&'a str),
}

fn write_canon_str(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

fn canonical_json(root: &Json) -> Result<String, Fail> {
    let mut out = String::new();
    let mut stack = vec![EmitStep::Val(root, 1)];
    while let Some(step) = stack.pop() {
        match step {
            EmitStep::Raw(s) => out.push_str(s),
            EmitStep::Key(k) => write_canon_str(k, &mut out),
            EmitStep::Val(val, depth) => {
                if depth > MAX_JSON_DEPTH {
                    return Err(Fail::Model(format!(
                        "JSON nesting exceeds {MAX_JSON_DEPTH} levels"
                    )));
                }
                match val {
                    Json::Null => out.push_str("null"),
                    Json::Bool(true) => out.push_str("true"),
                    Json::Bool(false) => out.push_str("false"),
                    Json::Int(n) => {
                        let s = n.to_string();
                        if s.trim_start_matches('-').len() > MAX_INT_DIGITS {
                            return Err(Fail::Model("integer exceeds maximum digit bound".into()));
                        }
                        out.push_str(&s);
                    }
                    Json::Float(_) => {
                        return Err(Fail::Model(
                            "floating-point numbers are refused; encode exact decimals as strings"
                                .into(),
                        ));
                    }
                    Json::Str(s) => write_canon_str(s, &mut out),
                    Json::Array(items) => {
                        stack.push(EmitStep::Raw("]"));
                        for (idx, item) in items.iter().enumerate().rev() {
                            stack.push(EmitStep::Val(item, depth + 1));
                            if idx > 0 {
                                stack.push(EmitStep::Raw(","));
                            }
                        }
                        out.push('[');
                    }
                    Json::Object(pairs) => {
                        let mut sorted: Vec<&(String, Json)> = pairs.iter().collect();
                        sorted.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
                        stack.push(EmitStep::Raw("}"));
                        for (idx, (k, v)) in sorted.into_iter().enumerate().rev() {
                            stack.push(EmitStep::Val(v, depth + 1));
                            stack.push(EmitStep::Raw(":"));
                            stack.push(EmitStep::Key(k));
                            if idx > 0 {
                                stack.push(EmitStep::Raw(","));
                            }
                        }
                        out.push('{');
                    }
                }
            }
        }
    }
    Ok(out)
}

fn check_closed_keys<'a>(
    obj: &'a [(String, Json)],
    required: &[&str],
    optional: &[&str],
    label: &str,
) -> Result<BTreeMap<&'a str, &'a Json>, Fail> {
    let mut map = BTreeMap::new();
    for (k, v) in obj {
        if !required.contains(&k.as_str()) && !optional.contains(&k.as_str()) {
            return Err(Fail::Model(format!("{label}: unknown field '{k}'")));
        }
        map.insert(k.as_str(), v);
    }
    for req in required {
        if !map.contains_key(req) {
            return Err(Fail::Model(format!(
                "{label}: missing required field '{req}'"
            )));
        }
    }
    Ok(map)
}

fn closed_obj<'a>(
    val: &'a Json,
    required: &[&str],
    optional: &[&str],
    label: &str,
) -> Result<BTreeMap<&'a str, &'a Json>, Fail> {
    check_closed_keys(as_obj(val, label)?, required, optional, label)
}

fn as_obj<'a>(val: &'a Json, label: &str) -> Result<&'a [(String, Json)], Fail> {
    match val {
        Json::Object(pairs) => Ok(pairs),
        _ => Err(Fail::Model(format!("{label}: expected JSON object"))),
    }
}

fn non_empty_ident_str(s: &str, max_chars: usize, label: &str) -> Result<String, Fail> {
    if s.trim().is_empty() || s.chars().count() > max_chars || s.chars().any(char::is_control) {
        return Err(Fail::Model(format!(
            "{label}: must be a non-empty single-line string within {max_chars} chars"
        )));
    }
    Ok(s.to_string())
}

fn non_empty_ident(val: &Json, max_chars: usize, label: &str) -> Result<String, Fail> {
    let s = val
        .as_str()
        .ok_or_else(|| Fail::Model(format!("{label}: expected string")))?;
    non_empty_ident_str(s, max_chars, label)
}

fn require_schema_v1(val: &Json, label: &str) -> Result<(), Fail> {
    match val {
        Json::Int(n) if *n == BigInt::from(SCHEMA_VERSION) => Ok(()),
        _ => Err(Fail::Model(format!(
            "{label}: schema_version must be integer {SCHEMA_VERSION}"
        ))),
    }
}

fn require_hex_field(val: &Json, label: &str) -> Result<String, Fail> {
    let s = val
        .as_str()
        .ok_or_else(|| Fail::Model(format!("{label}: expected hex string")))?;
    if !is_valid_hex_id(s) {
        return Err(Fail::Model(format!(
            "{label}: expected 64 lower-case hex characters"
        )));
    }
    Ok(s.to_string())
}

fn require_i64(val: &Json, label: &str) -> Result<i64, Fail> {
    match val {
        Json::Int(n) => i64::try_from(n).map_err(|_| Fail::Model(format!("{label}: int overflow"))),
        _ => Err(Fail::Model(format!("{label}: expected integer"))),
    }
}

fn require_u64(val: &Json, label: &str) -> Result<u64, Fail> {
    match val {
        Json::Int(n) => u64::try_from(n).map_err(|_| Fail::Model(format!("{label}: u64 invalid"))),
        _ => Err(Fail::Model(format!("{label}: expected integer"))),
    }
}

fn validate_non_null_value(val: &Json, label: &str) -> Result<(), Fail> {
    match val {
        Json::Null => Err(Fail::Model(format!("{label}: must not be null"))),
        Json::Str(s) if s.trim().is_empty() => {
            Err(Fail::Model(format!("{label}: string must not be empty")))
        }
        _ => Ok(()),
    }
}

struct ParsedRequest {
    operation_hash: String,
    stage_hash: String,
    postcondition_hash: String,
    summary: String,
}

fn parse_request(root: &Json) -> Result<ParsedRequest, Fail> {
    let canon_req = canonical_json(root)?;
    let top = closed_obj(
        root,
        &[
            "schema_version",
            "operation",
            "desired",
            "facts",
            "preconditions",
        ],
        &[],
        "request",
    )?;
    require_schema_v1(top["schema_version"], "request")?;

    let op = closed_obj(
        top["operation"],
        &["system", "tool", "tenant", "environment", "target_key"],
        &[],
        "operation",
    )?;
    let system = non_empty_ident(op["system"], MAX_IDENT_CHARS, "operation.system")?;
    let tool = non_empty_ident(op["tool"], MAX_IDENT_CHARS, "operation.tool")?;
    let tenant = non_empty_ident(op["tenant"], MAX_IDENT_CHARS, "operation.tenant")?;
    let environment = non_empty_ident(op["environment"], MAX_IDENT_CHARS, "operation.environment")?;
    match op["target_key"] {
        Json::Str(_) => {
            non_empty_ident(op["target_key"], MAX_IDENT_CHARS, "operation.target_key")?;
        }
        Json::Object(pairs) if !pairs.is_empty() => {}
        _ => {
            return Err(Fail::Model(
                "operation.target_key: must be a non-empty string or object".into(),
            ));
        }
    }

    let des = closed_obj(
        top["desired"],
        &["action", "mutation", "expected_postcondition"],
        &[],
        "desired",
    )?;
    let action = non_empty_ident(des["action"], MAX_IDENT_CHARS, "desired.action")?;
    validate_non_null_value(des["mutation"], "desired.mutation")?;
    validate_non_null_value(
        des["expected_postcondition"],
        "desired.expected_postcondition",
    )?;

    as_obj(top["facts"], "facts")?;
    let pre = check_closed_keys(
        as_obj(top["preconditions"], "preconditions")?,
        &["target_version", "constraints"],
        &[],
        "preconditions",
    )?;
    let target_version = match pre["target_version"] {
        Json::Str(_) => non_empty_ident(
            pre["target_version"],
            MAX_IDENT_CHARS,
            "preconditions.target_version",
        )?,
        Json::Int(n) => n.to_string(),
        _ => {
            return Err(Fail::Model(
                "preconditions.target_version: expected non-empty string or integer".into(),
            ));
        }
    };
    as_obj(pre["constraints"], "preconditions.constraints")?;

    let canon_op = canonical_json(top["operation"])?;
    let canon_post = canonical_json(des["expected_postcondition"])?;
    let operation_hash = domain_sha256(DOMAIN_OPERATION, canon_op.as_bytes());
    let stage_hash = domain_sha256(DOMAIN_STAGE_REQUEST, canon_req.as_bytes());
    let postcondition_hash = domain_sha256(DOMAIN_POSTCONDITION, canon_post.as_bytes());
    let canon_target = canonical_json(op["target_key"])?;
    let canon_mutation = canonical_json(des["mutation"])?;
    let summary = format!(
        "Approval target summary:\n  system: {}\n  tool: {}\n  tenant: {}\n  environment: {}\n  action: {}\n  target_key: {}\n  target_version: {}\n  mutation: {}\n  operation_hash: {operation_hash}\n  stage_hash: {stage_hash}",
        escape_terminal(&system),
        escape_terminal(&tool),
        escape_terminal(&tenant),
        escape_terminal(&environment),
        escape_terminal(&action),
        escape_terminal(&canon_target),
        escape_terminal(&target_version),
        escape_terminal(&canon_mutation),
    );
    Ok(ParsedRequest {
        operation_hash,
        stage_hash,
        postcondition_hash,
        summary,
    })
}

static RAW_PII_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?ix)
        \b(?:tfn|tax[_\s-]?file[_\s-]?(?:number|no\.?)|abn|australian[_\s-]?business[_\s-]?number|bsb|bank[_\s-]?account|account[_\s-]?(?:number|no\.?)|medicare(?:[_\s-]?(?:number|no\.?|card))?)\b
        \s*[:=\x23-]?\s*\d[\d\s-]{4,}
        | \b\d{3}[\s-]\d{3}[\s-]\d{2,3}\b
        | \b\d{2}[\s-]\d{3}[\s-]\d{3}[\s-]\d{3}\b
        | \b[2-6]\d{3}[\s-]\d{5}[\s-]\d\b
        | \b\d{3}-\d{3}\b",
    )
    .expect("pii pattern")
});

#[derive(Clone, Copy, PartialEq, Eq)]
enum SensitiveKind {
    None,
    NumericOrId,
    Name,
}

fn key_sensitive_kind(key: &str) -> SensitiveKind {
    let norm: String = key
        .chars()
        .map(|c| {
            if matches!(c, '-' | ' ') {
                '_'
            } else {
                c.to_ascii_lowercase()
            }
        })
        .collect();
    match norm.as_str() {
        "contact_name" | "full_name" | "employee_name" | "client_name" | "first_name"
        | "last_name" | "given_name" | "family_name" | "payee_name" | "person_name" => {
            SensitiveKind::Name
        }
        "tfn"
        | "tax_file_number"
        | "tax_file_no"
        | "abn"
        | "australian_business_number"
        | "bsb"
        | "bank_account"
        | "bank_account_number"
        | "account_number"
        | "account_no"
        | "medicare"
        | "medicare_number"
        | "medicare_no"
        | "medicare_card"
        | "salary"
        | "payroll_salary"
        | "gross_salary" => SensitiveKind::NumericOrId,
        _ => SensitiveKind::None,
    }
}

fn has_contiguous_pii_digits(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() {
            let start = i;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            let left_ok = start == 0
                || (!b[start - 1].is_ascii_alphanumeric() && !matches!(b[start - 1], b'.' | b'_'));
            let right_ok =
                i == b.len() || (!b[i].is_ascii_alphanumeric() && !matches!(b[i], b'.' | b'_'));
            if left_ok && right_ok {
                let run = &b[start..i];
                match run.len() {
                    6 if run[0] == b'0' => return true,
                    9 | 11 => return true,
                    10 if matches!(run[0], b'2'..=b'6') => return true,
                    _ => {}
                }
            }
        } else {
            i += 1;
        }
    }
    false
}

fn has_pii_text(s: &str) -> bool {
    RAW_PII_RE.is_match(s) || has_contiguous_pii_digits(s)
}

fn is_masked_pii_value(s: &str, name_only_mask: bool) -> bool {
    let trimmed = s.trim();
    if trimmed.eq_ignore_ascii_case("[REDACTED]") {
        return true;
    }
    let mut mask_count = 0usize;
    let mut trailing_digits = 0usize;
    let mut seen_digit = false;
    for b in trimmed.bytes() {
        if matches!(b, b'*' | b'x' | b'X') {
            if seen_digit {
                return false;
            }
            mask_count += 1;
        } else if b.is_ascii_digit() {
            if name_only_mask {
                return false;
            }
            seen_digit = true;
            trailing_digits += 1;
        } else if !matches!(b, b'-' | b' ') {
            return false;
        }
    }
    mask_count >= 2 && trailing_digits <= 4
}

fn find_raw_pii(root: &Json, root_label: &str) -> Option<String> {
    let mut stack = vec![(root_label.to_string(), root, SensitiveKind::None)];
    while let Some((path, node, ctx)) = stack.pop() {
        match node {
            Json::Str(s) => {
                if has_pii_text(s)
                    || (ctx != SensitiveKind::None
                        && !is_masked_pii_value(s, ctx == SensitiveKind::Name))
                {
                    return Some(path);
                }
            }
            Json::Int(n) => {
                if ctx != SensitiveKind::None || has_contiguous_pii_digits(&n.to_string()) {
                    return Some(path);
                }
            }
            Json::Float(f) => {
                if ctx != SensitiveKind::None || has_contiguous_pii_digits(&f.to_string()) {
                    return Some(path);
                }
            }
            Json::Array(items) => {
                for (i, item) in items.iter().enumerate().rev() {
                    stack.push((format!("{path}[{i}]"), item, ctx));
                }
            }
            Json::Object(pairs) => {
                for (k, v) in pairs.iter().rev() {
                    if has_pii_text(k) {
                        return Some(format!("{path}.<redacted_key>"));
                    }
                    let child_ctx = match key_sensitive_kind(k) {
                        SensitiveKind::None => ctx,
                        own => own,
                    };
                    stack.push((format!("{path}.{k}"), v, child_ctx));
                }
            }
            Json::Null | Json::Bool(_) => {}
        }
    }
    None
}

fn strict_iso_date_str<'a>(s: &'a str, label: &str) -> Result<((i32, u32, u32), &'a str), Fail> {
    let bytes = s.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return Err(Fail::Model(format!(
            "{label}: expected ISO date YYYY-MM-DD"
        )));
    }
    let d = crate::py::Date::fromisoformat(s)
        .ok_or_else(|| Fail::Model(format!("{label}: invalid ISO date '{s}'")))?;
    Ok(((d.year, d.month, d.day), s))
}

fn strict_iso_date<'a>(val: &'a Json, label: &str) -> Result<((i32, u32, u32), &'a str), Fail> {
    let s = val
        .as_str()
        .ok_or_else(|| Fail::Model(format!("{label}: expected ISO date YYYY-MM-DD")))?;
    strict_iso_date_str(s, label)
}

fn require_bool(val: &Json, label: &str) -> Result<bool, Fail> {
    match val {
        Json::Bool(b) => Ok(*b),
        _ => Err(Fail::Model(format!("{label}: expected boolean"))),
    }
}

pub fn parse_host_policy(val: &Json) -> Result<HostExecutionPolicy, Fail> {
    let m = closed_obj(
        val,
        &[
            "schema_version",
            "bound_entity",
            "lock_closed",
            "require_draft_status",
        ],
        &["lock_date"],
        "policy",
    )?;
    require_schema_v1(m["schema_version"], "policy")?;
    let bound_entity = non_empty_ident(m["bound_entity"], MAX_IDENT_CHARS, "policy.bound_entity")?;
    let lock_closed = require_bool(m["lock_closed"], "policy.lock_closed")?;
    let require_draft_status =
        require_bool(m["require_draft_status"], "policy.require_draft_status")?;
    let lock_date = match m.get("lock_date") {
        None | Some(Json::Null) => None,
        Some(v) => Some(strict_iso_date(v, "policy.lock_date")?.1.to_string()),
    };
    Ok(HostExecutionPolicy {
        bound_entity,
        lock_closed,
        lock_date,
        require_draft_status,
    })
}

fn host_policy_to_json(policy: &HostExecutionPolicy) -> Result<Json, Fail> {
    let bound = non_empty_ident_str(&policy.bound_entity, MAX_IDENT_CHARS, "policy.bound_entity")?;
    let lock_date = match policy.lock_date.as_deref() {
        Some(d) => Json::str_obj(strict_iso_date_str(d, "policy.lock_date")?.1),
        None => Json::Null,
    };
    Ok(Json::Object(vec![
        ("schema_version".into(), Json::Int(SCHEMA_VERSION.into())),
        ("bound_entity".into(), Json::str_obj(&bound)),
        ("lock_closed".into(), Json::Bool(policy.lock_closed)),
        ("lock_date".into(), lock_date),
        (
            "require_draft_status".into(),
            Json::Bool(policy.require_draft_status),
        ),
    ]))
}

fn compute_policy_hash(policy: &HostExecutionPolicy) -> Result<String, Fail> {
    let canon = canonical_json(&host_policy_to_json(policy)?)?;
    Ok(domain_sha256(DOMAIN_HOST_POLICY, canon.as_bytes()))
}

fn load_host_policy_from_abs(abs_state: &Path) -> Result<(HostExecutionPolicy, String), Fail> {
    let policy_path = abs_state.join(HOST_POLICY_FILENAME);
    preflight_regular_file(&policy_path, HOST_POLICY_FILENAME)?;
    let mut f = open_no_follow(&policy_path, true, HOST_POLICY_FILENAME)?;
    check_open_file_private(&f, &policy_path)?;
    let text = read_limited_utf8(&mut f, MAX_INPUT_BYTES, HOST_POLICY_FILENAME)?;
    let json = parse_strict_json_str(&text, HOST_POLICY_FILENAME)?;
    let policy = parse_host_policy(&json)?;
    let hash = compute_policy_hash(&policy)?;
    Ok((policy, hash))
}

#[cfg(unix)]
fn durable_replace_file(tmp: &Path, dest: &Path) -> Result<(), Fail> {
    io_err(std::fs::rename(tmp, dest), "rename", dest)?;
    let dir = dest.parent().expect("policy file parent directory");
    io_err(File::open(dir).and_then(|d| d.sync_all()), "sync", dir)
}

#[cfg(windows)]
fn durable_replace_file(tmp: &Path, dest: &Path) -> Result<(), Fail> {
    use windows_sys::Win32::Storage::FileSystem::{
        MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    };
    let w_tmp = win_acl::wide_path(tmp);
    let w_dest = win_acl::wide_path(dest);
    // SAFETY: `w_tmp` and `w_dest` are NUL-terminated UTF-16 paths valid for the call duration.
    let ok = unsafe {
        MoveFileExW(
            w_tmp.as_ptr(),
            w_dest.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    win_acl::bool_check(ok, "MoveFileExW")
}

pub fn write_host_policy_file(state_dir: &Path, policy: &HostExecutionPolicy) -> Result<(), Fail> {
    let bytes = format!("{}\n", canonical_json(&host_policy_to_json(policy)?)?);
    let abs = resolve_abs_no_parent_dot(state_dir)?;
    if std::fs::symlink_metadata(&abs)
        .err()
        .is_some_and(|e| e.kind() == io::ErrorKind::NotFound)
    {
        init_private_state_dir(&abs)?;
    }
    let identity = verify_dir_tree_and_identity(&abs)?;
    let (abs_locked, journal_lock, _) = open_locked_journal(&abs, false)?;
    let tmp = abs_locked.join(format!("{HOST_POLICY_FILENAME}.tmp"));
    let dest = abs_locked.join(HOST_POLICY_FILENAME);
    write_private_file(&tmp, bytes.as_bytes(), false)?;
    durable_replace_file(&tmp, &dest)?;
    verify_state_not_swapped(&abs_locked, identity)?;
    drop(journal_lock);
    Ok(())
}

fn check_bound_entity(
    obj: Option<&Json>,
    obj_label: &str,
    expected: &str,
    cmd: &str,
) -> Result<Option<Outcome>, Fail> {
    match obj.and_then(|v| v.get("entity")) {
        None => Ok(Some(blocked_outcome(
            cmd,
            &format!(
                "wrong-entity write refused: missing {obj_label}.entity for host-bound entity '{}'",
                escape_terminal(expected)
            ),
        ))),
        Some(Json::Str(s)) if !s.trim().is_empty() => {
            if s != expected {
                Ok(Some(blocked_outcome(
                    cmd,
                    &format!(
                        "wrong-entity write refused: {obj_label}.entity '{}' does not match host-bound entity '{}'",
                        escape_terminal(s),
                        escape_terminal(expected)
                    ),
                )))
            } else {
                Ok(None)
            }
        }
        Some(_) => Err(Fail::Model(format!(
            "{obj_label}.entity: expected non-empty string"
        ))),
    }
}

fn enforce_execution_policy(
    root: &Json,
    cmd: &str,
    parsed: &ParsedRequest,
    policy: &HostExecutionPolicy,
) -> Result<Option<Outcome>, Fail> {
    let bound = non_empty_ident_str(&policy.bound_entity, MAX_IDENT_CHARS, "policy.bound_entity")?;
    let policy_lock = match policy.lock_date.as_deref() {
        Some(d) => Some(strict_iso_date_str(d, "policy.lock_date")?),
        None => None,
    };

    if let Some(field_path) = find_raw_pii(root, "request") {
        return Ok(Some(blocked_outcome(
            cmd,
            &format!("raw PII refused before persistence under {field_path}"),
        )));
    }
    let pre = root.get("preconditions").expect("validated");
    let constraints = pre.get("constraints").expect("validated");
    let op_target = root.get("operation").and_then(|o| o.get("target_key"));
    let mutation = root.get("desired").and_then(|d| d.get("mutation"));

    if let Some(bound_val) = constraints.get("bound_entity") {
        let caller_bound = non_empty_ident(
            bound_val,
            MAX_IDENT_CHARS,
            "preconditions.constraints.bound_entity",
        )?;
        if caller_bound != bound {
            return Ok(Some(blocked_outcome(
                cmd,
                &format!(
                    "caller constraint bound_entity '{}' cannot override host-bound entity '{}'",
                    escape_terminal(&caller_bound),
                    escape_terminal(&bound)
                ),
            )));
        }
    }
    for (obj, obj_label) in [
        (op_target, "operation.target_key"),
        (mutation, "desired.mutation"),
    ] {
        if let Some(refused) = check_bound_entity(obj, obj_label, &bound, cmd)? {
            return Ok(Some(refused));
        }
    }

    if let Some(closed_val) = constraints.get("lock_closed") {
        let closed = require_bool(closed_val, "preconditions.constraints.lock_closed")?;
        if !closed && policy.lock_closed {
            return Ok(Some(blocked_outcome(
                cmd,
                "caller constraint lock_closed=false cannot weaken host closed period lock",
            )));
        }
        if closed {
            return Ok(Some(blocked_outcome(cmd, "period lock is closed")));
        }
    }
    if policy.lock_closed {
        return Ok(Some(blocked_outcome(cmd, "period lock is closed")));
    }

    let caller_lock = match constraints.get("lock_date") {
        None => None,
        Some(v) => Some(strict_iso_date(v, "preconditions.constraints.lock_date")?),
    };
    let effective_lock = match (policy_lock, caller_lock) {
        (Some((p_ymd, p_s)), Some((c_ymd, c_s))) => {
            if c_ymd < p_ymd {
                return Ok(Some(blocked_outcome(
                    cmd,
                    &format!("caller lock_date {c_s} cannot weaken host lock_date {p_s}"),
                )));
            }
            Some((c_ymd, c_s))
        }
        (p, c) => p.or(c),
    };

    let mut tx_dates = Vec::new();
    for (label, maybe_val) in [
        (
            "preconditions.constraints.transaction_date",
            constraints.get("transaction_date"),
        ),
        (
            "desired.mutation.transaction_date",
            mutation.and_then(|m| m.get("transaction_date")),
        ),
        (
            "desired.mutation.date",
            mutation.and_then(|m| m.get("date")),
        ),
    ] {
        if let Some(v) = maybe_val {
            tx_dates.push(strict_iso_date(v, label)?);
        }
    }
    if tx_dates.windows(2).any(|w| w[0].0 != w[1].0) {
        return Ok(Some(blocked_outcome(
            cmd,
            "conflicting transaction dates supplied across request fields",
        )));
    }
    if let Some((lock_ymd, lock_s)) = effective_lock {
        if tx_dates.is_empty() {
            return Ok(Some(blocked_outcome(
                cmd,
                "pre-lock-date write refused: missing transaction_date",
            )));
        }
        let (tx_ymd, tx_s) = tx_dates[0];
        if tx_ymd <= lock_ymd {
            return Ok(Some(blocked_outcome(
                cmd,
                &format!(
                    "pre-lock-date write refused: transaction_date {tx_s} is on or before lock_date {lock_s}"
                ),
            )));
        }
    }

    let caller_req_draft = match constraints.get("require_draft_status") {
        None => false,
        Some(v) => {
            let b = require_bool(v, "preconditions.constraints.require_draft_status")?;
            if !b && policy.require_draft_status {
                return Ok(Some(blocked_outcome(
                    cmd,
                    "caller constraint require_draft_status=false cannot weaken host draft-by-default policy",
                )));
            }
            b
        }
    };
    if policy.require_draft_status || caller_req_draft {
        match mutation.and_then(|m| m.get("status")) {
            Some(Json::Str(s)) if s == "DRAFT" => {}
            None | Some(Json::Str(_)) => {
                return Ok(Some(blocked_outcome(
                    cmd,
                    "draft-by-default control requires desired.mutation.status='DRAFT'",
                )));
            }
            Some(_) => {
                return Err(Fail::Model(
                    "desired.mutation.status: expected string".into(),
                ));
            }
        }
    }

    let dup_flag = match constraints.get("duplicate_detected") {
        None => false,
        Some(v) => require_bool(v, "preconditions.constraints.duplicate_detected")?,
    };
    let existing_keys: Option<Vec<&str>> = match constraints.get("existing_bill_keys") {
        None => None,
        Some(Json::Array(items)) => Some(
            items
                .iter()
                .enumerate()
                .map(|(i, v)| match v {
                    Json::Str(s) if !s.trim().is_empty() => Ok(s.as_str()),
                    _ => Err(Fail::Model(format!(
                        "preconditions.constraints.existing_bill_keys[{i}]: expected non-empty string"
                    ))),
                })
                .collect::<Result<Vec<_>, _>>()?,
        ),
        Some(_) => {
            return Err(Fail::Model(
                "preconditions.constraints.existing_bill_keys: expected array".into(),
            ));
        }
    };
    let bill_key = match mutation.and_then(|m| m.get("bill_key")) {
        None => None,
        Some(Json::Str(s)) if !s.trim().is_empty() => Some(s.as_str()),
        Some(_) => {
            return Err(Fail::Model(
                "desired.mutation.bill_key: expected non-empty string".into(),
            ));
        }
    };
    let bill_match = existing_keys
        .zip(bill_key)
        .is_some_and(|(existing, key)| existing.contains(&key));
    if dup_flag || bill_match {
        let payload = Json::Object(vec![
            ("schema_version".into(), Json::Int(SCHEMA_VERSION.into())),
            ("status".into(), Json::str_obj("ESCALATED_REVIEW_TASK")),
            (
                "review_reason".into(),
                Json::str_obj("duplicate_bill_detected"),
            ),
            (
                "operation_hash".into(),
                Json::str_obj(&parsed.operation_hash),
            ),
            ("stage_hash".into(), Json::str_obj(&parsed.stage_hash)),
        ]);
        return Ok(Some(Outcome::of(
            EXIT_PENDING,
            payload,
            format!(
                "{cmd}: duplicate bill escalated to review task (stage_hash={})",
                parsed.stage_hash
            ),
        )));
    }
    Ok(None)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SettlementStatus {
    Succeeded,
    Failed,
    OutcomeUnknown,
}

impl From<SettlementStatus> for OutboxStatus {
    fn from(s: SettlementStatus) -> Self {
        match s {
            SettlementStatus::Succeeded => OutboxStatus::Succeeded,
            SettlementStatus::Failed => OutboxStatus::Failed,
            SettlementStatus::OutcomeUnknown => OutboxStatus::OutcomeUnknown,
        }
    }
}

enum EvidenceOutcome {
    Apply {
        status: SettlementStatus,
        evidence_hash: String,
        error_code: Option<String>,
    },
    Blocked(String),
}

fn optional_bool(
    map: &BTreeMap<&str, &Json>,
    key: &str,
    label: &str,
) -> Result<Option<bool>, Fail> {
    match map.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(Fail::Model(format!(
            "{label}.{key}: expected boolean or null"
        ))),
    }
}

fn parse_evidence(
    root: &Json,
    cli_attempt_id: &str,
    expected_postcondition_hash: &str,
) -> Result<EvidenceOutcome, Fail> {
    let canon_ev = canonical_json(root)?;
    let map = closed_obj(
        root,
        &["schema_version", "attempt_id", "status"],
        &[
            "read_back_verified",
            "observed_postcondition",
            "non_application_confirmed",
            "error_code",
        ],
        "evidence",
    )?;
    require_schema_v1(map["schema_version"], "evidence")?;
    let attempt_id = require_hex_field(map["attempt_id"], "evidence.attempt_id")?;
    let status_str = non_empty_ident(map["status"], 32, "evidence.status")?;
    let status = match status_str.as_str() {
        "SUCCEEDED" => SettlementStatus::Succeeded,
        "FAILED" => SettlementStatus::Failed,
        "OUTCOME_UNKNOWN" => SettlementStatus::OutcomeUnknown,
        other => {
            return Err(Fail::Model(format!(
                "evidence.status: unsupported settlement status '{other}'"
            )));
        }
    };
    let read_back_verified = optional_bool(&map, "read_back_verified", "evidence")?;
    let non_app_confirmed = optional_bool(&map, "non_application_confirmed", "evidence")?;
    let error_code = match map.get("error_code") {
        None | Some(Json::Null) => None,
        Some(val) => Some(non_empty_ident(
            val,
            MAX_ERROR_CODE_CHARS,
            "evidence.error_code",
        )?),
    };
    let observed = match map.get("observed_postcondition") {
        None | Some(Json::Null) => None,
        Some(val) => Some(*val),
    };

    if attempt_id != cli_attempt_id {
        return Ok(EvidenceOutcome::Blocked(
            "evidence attempt_id does not match command ATTEMPT_ID".into(),
        ));
    }

    match status {
        SettlementStatus::Succeeded => {
            if read_back_verified != Some(true)
                || non_app_confirmed == Some(true)
                || error_code.is_some()
            {
                return Ok(EvidenceOutcome::Blocked(
                    "SUCCEEDED requires read_back_verified=true and no error_code".into(),
                ));
            }
            let Some(obs) = observed else {
                return Ok(EvidenceOutcome::Blocked(
                    "SUCCEEDED requires observed_postcondition matching expected postcondition"
                        .into(),
                ));
            };
            let obs_hash = domain_sha256(DOMAIN_POSTCONDITION, canonical_json(obs)?.as_bytes());
            if obs_hash != expected_postcondition_hash {
                return Ok(EvidenceOutcome::Blocked(
                    "observed_postcondition does not match intended stage postcondition".into(),
                ));
            }
        }
        SettlementStatus::Failed => {
            if non_app_confirmed != Some(true)
                || error_code.is_none()
                || read_back_verified == Some(true)
                || observed.is_some()
            {
                return Ok(EvidenceOutcome::Blocked(
                    "FAILED requires non_application_confirmed=true and error_code without verified read-back".into(),
                ));
            }
        }
        SettlementStatus::OutcomeUnknown => {
            if read_back_verified == Some(true)
                || observed.is_some()
                || non_app_confirmed == Some(true)
            {
                return Ok(EvidenceOutcome::Blocked(
                    "OUTCOME_UNKNOWN cannot assert confirmed application or non-application".into(),
                ));
            }
        }
    }

    Ok(EvidenceOutcome::Apply {
        status,
        evidence_hash: domain_sha256(DOMAIN_EVIDENCE, canon_ev.as_bytes()),
        error_code,
    })
}

// --- Filesystem, permissions & protected-ancestor guards ---

fn fs_symlink_meta(path: &Path) -> Result<Metadata, Fail> {
    io_err(std::fs::symlink_metadata(path), "cannot stat", path)
}

#[cfg(unix)]
fn has_redirect_meta(meta: &Metadata) -> bool {
    meta.file_type().is_symlink()
}

#[cfg(windows)]
fn has_redirect_meta(meta: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    check_reparse_attrs(meta.file_type().is_symlink(), meta.file_attributes())
}

#[cfg(windows)]
fn check_reparse_attrs(is_symlink: bool, attrs: u32) -> bool {
    use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
    is_symlink || (attrs & FILE_ATTRIBUTE_REPARSE_POINT) != 0
}

fn read_limited_utf8_from<R: io::Read>(
    reader: R,
    max_bytes: u64,
    label: &str,
) -> Result<String, Fail> {
    fault_err("control_read")?;
    let mut bytes = Vec::new();
    ctx_io(reader.take(max_bytes + 1).read_to_end(&mut bytes), label)?;
    if bytes.len() as u64 > max_bytes {
        return Err(Fail::Model(format!(
            "{label}: exceeds maximum {max_bytes} bytes"
        )));
    }
    String::from_utf8(bytes).map_err(|e| Fail::Decode(format!("{label}: invalid UTF-8: {e}")))
}

fn read_limited_utf8(file: &mut File, max_bytes: u64, label: &str) -> Result<String, Fail> {
    read_limited_utf8_from(file, max_bytes, label)
}

fn ensure_regular(meta: &Metadata, msg: &str) -> Result<(), Fail> {
    if !meta.is_file() {
        return Err(Fail::Os(msg.to_string()));
    }
    Ok(())
}

fn check_single_link(nlink: u64, label: &str) -> Result<(), Fail> {
    if nlink != 1 {
        return Err(Fail::Os(format!(
            "{label}: hardlinked file refused (link count {nlink} != 1)"
        )));
    }
    Ok(())
}

fn preflight_regular_file(path: &Path, label: &str) -> Result<(), Fail> {
    let meta = fs_symlink_meta(path)?;
    if has_redirect_meta(&meta) {
        return Err(Fail::Os(format!(
            "{label}: symbolic links or reparse points are refused"
        )));
    }
    ensure_regular(&meta, &format!("{label}: must be a regular file"))
}

#[cfg(unix)]
fn check_open_regular_single_link(file: &File, path: &Path, label: &str) -> Result<(), Fail> {
    use std::os::unix::fs::MetadataExt;
    let meta = io_err(file.metadata(), "stat", path)?;
    ensure_regular(&meta, &format!("{label}: must be a regular file"))?;
    check_single_link(meta.nlink(), label)
}

#[cfg(windows)]
fn check_open_regular_single_link(file: &File, path: &Path, label: &str) -> Result<(), Fail> {
    let meta = io_err(file.metadata(), "stat", path)?;
    ensure_regular(&meta, &format!("{label}: must be a regular file"))?;
    check_single_link(
        u64::from(win_acl::handle_file_info(file, path)?.nNumberOfLinks),
        label,
    )
}

fn parse_strict_json_str(text: &str, label: &str) -> Result<Json, Fail> {
    let parsed = pyjson::loads(text).map_err(|e| Fail::Model(format!("{label}: {e}")))?;
    canonical_json(&parsed)?;
    Ok(parsed)
}

enum JsonInput<'a> {
    File(&'a Path),
    Bytes(&'a [u8]),
    Stdin,
}

fn read_strict_json_input(input: JsonInput<'_>, label: &str) -> Result<Json, Fail> {
    let text = match input {
        JsonInput::File(path) => {
            preflight_regular_file(path, label)?;
            let mut f = open_no_follow(path, true, label)?;
            check_open_regular_single_link(&f, path, label)?;
            read_limited_utf8(&mut f, MAX_INPUT_BYTES, label)?
        }
        JsonInput::Bytes(bytes) => read_limited_utf8_from(bytes, MAX_INPUT_BYTES, label)?,
        JsonInput::Stdin => read_limited_utf8_from(io::stdin().lock(), MAX_INPUT_BYTES, label)?,
    };
    parse_strict_json_str(&text, label)
}

#[cfg(unix)]
fn open_no_follow(path: &Path, read_only: bool, label: &str) -> Result<File, Fail> {
    use std::os::unix::fs::OpenOptionsExt;
    let res = OpenOptions::new()
        .read(true)
        .write(!read_only)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path);
    ctx_io(res, &format!("{label}: cannot open"))
}

#[cfg(windows)]
fn open_no_follow(path: &Path, read_only: bool, label: &str) -> Result<File, Fail> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
    let f = ctx_io(
        OpenOptions::new()
            .read(true)
            .write(!read_only)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path),
        &format!("{label}: cannot open"),
    )?;
    let info = win_acl::handle_file_info(&f, path)?;
    win_acl::reject_handle_reparse(&info, label)?;
    Ok(f)
}

fn ensure_abs_path(path: &Path, raw: &Path) -> Result<(), Fail> {
    if !path.is_absolute() {
        return Err(Fail::Model(format!(
            "state directory path must resolve to an absolute path: {}",
            raw.display()
        )));
    }
    Ok(())
}

fn resolve_abs_no_parent_dot(path: &Path) -> Result<PathBuf, Fail> {
    if path.as_os_str().is_empty() {
        return Err(Fail::Model("state directory path cannot be empty".into()));
    }
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(Fail::Model(
            "state directory path must not contain '..' components".into(),
        ));
    }
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        fault_err("control_cwd")?;
        ctx_io(std::env::current_dir(), "current directory")?.join(path)
    };
    ensure_abs_path(&abs, path)?;
    Ok(abs.components().map(Component::as_os_str).collect())
}

fn ancestor_prefixes(path: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut cur = PathBuf::new();
    for c in path.components() {
        cur.push(c.as_os_str());
        out.extend((!matches!(c, Component::Prefix(_))).then(|| cur.clone()));
    }
    out
}

fn write_and_sync_file(
    file: &mut File,
    bytes: &[u8],
    fault_step: &str,
    path: &Path,
) -> Result<(), Fail> {
    io_err(file.write_all(bytes), "write", path)?;
    fault_err(fault_step)?;
    io_err(file.sync_all(), "sync", path)
}

#[cfg(unix)]
fn current_euid() -> u32 {
    // SAFETY: POSIX `geteuid` takes no arguments and cannot fail.
    unsafe { libc::geteuid() }
}

#[cfg(unix)]
fn check_ancestor_uid(uid: u32, euid: u32, path: &Path) -> Result<(), Fail> {
    if uid != 0 && uid != euid {
        return Err(Fail::Os(format!(
            "unsafe ancestor owner on {}",
            path.display()
        )));
    }
    Ok(())
}

fn check_same_identity<T: PartialEq>(before: T, after: T) -> Result<(), Fail> {
    if before != after {
        return Err(Fail::Os("state directory changed concurrently".into()));
    }
    Ok(())
}

#[cfg(unix)]
fn check_dir_mode(meta: &Metadata, path: &Path, is_ancestor: bool) -> Result<(), Fail> {
    use std::os::unix::fs::MetadataExt;
    if has_redirect_meta(meta) || !meta.is_dir() {
        return Err(Fail::Os(format!(
            "unsafe state path (must be real directory): {}",
            path.display()
        )));
    }
    let euid = current_euid();
    let uid = meta.uid();
    let mode = meta.mode();
    if is_ancestor {
        check_ancestor_uid(uid, euid, path)?;
        let group_or_other_write = (mode & 0o022) != 0;
        let sticky_root = uid == 0 && (mode & 0o1000) != 0;
        if group_or_other_write && !sticky_root {
            return Err(Fail::Os(format!(
                "unsafe writable ancestor without root sticky bit on {}",
                path.display()
            )));
        }
    } else if uid != euid || (mode & 0o777) != 0o700 {
        return Err(Fail::Os(format!(
            "state directory must be owned by caller with mode 0700: {}",
            path.display()
        )));
    }
    Ok(())
}

#[cfg(unix)]
fn check_open_file_private(file: &File, path: &Path) -> Result<(), Fail> {
    use std::os::unix::fs::MetadataExt;
    let meta = io_err(file.metadata(), "stat", path)?;
    let euid = current_euid();
    if !meta.is_file() || meta.uid() != euid || (meta.mode() & 0o777) != 0o600 {
        return Err(Fail::Os(format!(
            "control file must be regular, owned by caller and mode 0600: {}",
            path.display()
        )));
    }
    check_single_link(meta.nlink(), &path.display().to_string())
}

#[cfg(unix)]
fn verify_dir_tree_and_identity(abs_state: &Path) -> Result<(u64, u64), Fail> {
    use std::os::unix::fs::MetadataExt;
    let prefixes = ancestor_prefixes(abs_state);
    for (idx, p) in prefixes.iter().enumerate() {
        check_dir_mode(&fs_symlink_meta(p)?, p, idx + 1 < prefixes.len())?;
    }
    let st_meta = fs_symlink_meta(abs_state)?;
    let stages = abs_state.join("stages");
    check_dir_mode(&fs_symlink_meta(&stages)?, &stages, false)?;
    Ok((st_meta.dev(), st_meta.ino()))
}

#[cfg(unix)]
fn verify_state_not_swapped(abs_state: &Path, expected_id: (u64, u64)) -> Result<(), Fail> {
    use std::os::unix::fs::MetadataExt;
    let meta = fs_symlink_meta(abs_state)?;
    check_dir_mode(&meta, abs_state, false)?;
    check_same_identity(expected_id, (meta.dev(), meta.ino()))?;
    let stages = abs_state.join("stages");
    check_dir_mode(&fs_symlink_meta(&stages)?, &stages, false)
}

#[cfg(unix)]
fn mkdir_private(dir: &Path) -> Result<(), Fail> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    io_err(
        std::fs::DirBuilder::new().mode(0o700).create(dir),
        "create",
        dir,
    )?;
    io_err(
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)),
        "chmod",
        dir,
    )
}

#[cfg(unix)]
fn open_create_new_private(path: &Path) -> Result<File, Fail> {
    use std::os::unix::fs::OpenOptionsExt;
    let res = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path);
    io_err(res, "create", path)
}

#[cfg(unix)]
pub fn init_private_state_dir(dir: &Path) -> Result<(), Fail> {
    let abs = resolve_abs_no_parent_dot(dir)?;
    let prefixes = ancestor_prefixes(&abs);
    for p in prefixes.iter().take(prefixes.len().saturating_sub(1)) {
        check_dir_mode(&fs_symlink_meta(p)?, p, true)?;
    }
    mkdir_private(&abs)?;
    mkdir_private(&abs.join("stages"))?;
    let journal = abs.join("journal.jsonl");
    let f = open_create_new_private(&journal)?;
    io_err(f.sync_all(), "sync", &journal)
}

#[cfg(unix)]
fn write_private_file(path: &Path, content: &[u8], create_new_only: bool) -> Result<(), Fail> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let mut opts = OpenOptions::new();
    opts.write(true).mode(0o600).custom_flags(libc::O_NOFOLLOW);
    if create_new_only {
        opts.create_new(true);
    } else {
        opts.create(true);
    }
    let mut f = io_err(opts.open(path), "create", path)?;
    io_err(
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)),
        "chmod",
        path,
    )?;
    check_open_file_private(&f, path)?;
    if !create_new_only {
        io_err(f.set_len(0), "truncate", path)?;
    }
    write_and_sync_file(&mut f, content, "control_stage_sync", path)
}

#[cfg(unix)]
fn create_stage_file(path: &Path, content: &[u8]) -> Result<(), Fail> {
    write_private_file(path, content, true)
}

#[cfg(windows)]
mod win_acl {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_SUCCESS, GENERIC_ALL, GENERIC_WRITE, GetLastError, HANDLE, HLOCAL,
        INVALID_HANDLE_VALUE, LocalFree,
    };
    use windows_sys::Win32::Security::Authorization::{
        GetSecurityInfo, SE_FILE_OBJECT, SetNamedSecurityInfoW,
    };
    use windows_sys::Win32::Security::{
        ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, ACL_REVISION, ACL_SIZE_INFORMATION,
        AclSizeInformation, AddAccessAllowedAceEx, CONTAINER_INHERIT_ACE, CreateWellKnownSid,
        DACL_SECURITY_INFORMATION, EqualSid, GetAce, GetAclInformation, GetLengthSid,
        GetTokenInformation, INHERIT_ONLY_ACE, InitializeAcl, IsValidSid, OBJECT_INHERIT_ACE,
        OWNER_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR,
        PSID, TOKEN_OWNER, TOKEN_QUERY, TOKEN_USER, TokenOwner, TokenUser,
        WinBuiltinAdministratorsSid, WinLocalSystemSid,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, DELETE, FILE_ALL_ACCESS, FILE_ATTRIBUTE_DIRECTORY,
        FILE_DELETE_CHILD, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_READ_ATTRIBUTES, FILE_WRITE_DATA, GetFileInformationByHandle, READ_CONTROL, WRITE_DAC,
        WRITE_OWNER,
    };
    use windows_sys::Win32::System::SystemServices::ACCESS_ALLOWED_ACE_TYPE;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    pub(super) struct LocalSd(pub(super) PSECURITY_DESCRIPTOR);
    impl Drop for LocalSd {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: `self.0` was allocated by `GetNamedSecurityInfoW` or `GetSecurityInfo`.
                unsafe {
                    LocalFree(self.0 as HLOCAL);
                }
            }
        }
    }

    pub(super) struct OwnedHandle(pub(super) HANDLE);
    impl Drop for OwnedHandle {
        fn drop(&mut self) {
            if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
                // SAFETY: `self.0` is an owned process token handle.
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
    }

    pub(super) fn win32_err_check(code: u32, ctx: &str) -> Result<(), Fail> {
        if code == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(Fail::Os(format!("{ctx}: Win32 error {code}")))
        }
    }

    pub(super) fn bool_check(ok: i32, ctx: &str) -> Result<(), Fail> {
        if ok != 0 {
            Ok(())
        } else {
            // SAFETY: reads thread-local last error immediately after failed Win32 call.
            let code = unsafe { GetLastError() };
            Err(Fail::Os(format!("{ctx}: Win32 error {code}")))
        }
    }

    pub(super) fn wide_path(path: &Path) -> Vec<u16> {
        path.as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    // Canonical fixed SID for `NT SERVICE\TrustedInstaller` (`S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464`).
    pub(super) const TRUSTED_INSTALLER_SID: [u32; 8] = [
        u32::from_le_bytes([1, 6, 0, 0]),
        u32::from_le_bytes([0, 0, 0, 5]),
        80,
        956_008_885,
        3_418_522_649,
        1_831_038_044,
        1_853_292_631,
        2_271_478_464,
    ];

    pub(super) struct TrustedSids {
        user_buf: Vec<u64>,
        owner_buf: Vec<u64>,
        system_buf: Vec<u64>,
        admins_buf: Vec<u64>,
    }

    impl TrustedSids {
        pub(super) fn user_psid(&self) -> PSID {
            // SAFETY: `user_buf` is 8-byte aligned and holds a `TOKEN_USER` from `GetTokenInformation`.
            unsafe { (*(self.user_buf.as_ptr() as *const TOKEN_USER)).User.Sid }
        }

        fn owner_psid(&self) -> PSID {
            // SAFETY: `owner_buf` is 8-byte aligned and holds a `TOKEN_OWNER` from `GetTokenInformation`.
            unsafe { (*(self.owner_buf.as_ptr() as *const TOKEN_OWNER)).Owner }
        }

        pub(super) fn is_trusted_sid(&self, sid: PSID, is_ancestor: bool) -> bool {
            let mut candidates = vec![
                self.user_psid(),
                self.owner_psid(),
                self.system_buf.as_ptr() as PSID,
                self.admins_buf.as_ptr() as PSID,
            ];
            if is_ancestor {
                candidates.push(TRUSTED_INSTALLER_SID.as_ptr() as PSID);
            }
            candidates.into_iter().any(|c| {
                // SAFETY: `sid` comes from a valid ACL/owner and `c` is a valid trusted SID buffer.
                unsafe { IsValidSid(sid) != 0 && EqualSid(sid, c) != 0 }
            })
        }
    }

    fn u64_words_for_bytes(bytes: usize) -> usize {
        bytes.div_ceil(std::mem::size_of::<u64>()).max(1)
    }

    fn query_token_info(token: HANDLE, class: i32, ctx: &str) -> Result<Vec<u64>, Fail> {
        let mut needed: u32 = 0;
        // SAFETY: queries required buffer size for current process token.
        unsafe {
            GetTokenInformation(token, class, std::ptr::null_mut(), 0, &mut needed);
        }
        let words = u64_words_for_bytes(usize::try_from(needed.max(64)).unwrap_or(64));
        let mut buf = vec![0u64; words];
        let cap = (buf.len() * std::mem::size_of::<u64>()) as u32;
        // SAFETY: `buf` is 8-byte aligned and at least `needed` bytes for `class`.
        let ok =
            unsafe { GetTokenInformation(token, class, buf.as_mut_ptr().cast(), cap, &mut needed) };
        bool_check(ok, ctx)?;
        Ok(buf)
    }

    fn well_known_sid(kind: i32, ctx: &str) -> Result<Vec<u64>, Fail> {
        let mut buf = vec![0u64; u64_words_for_bytes(68)];
        let mut size = (buf.len() * std::mem::size_of::<u64>()) as u32;
        // SAFETY: writes well-known SID into 8-byte aligned `buf`.
        let ok = unsafe {
            CreateWellKnownSid(
                kind,
                std::ptr::null_mut(),
                buf.as_mut_ptr().cast(),
                &mut size,
            )
        };
        bool_check(ok, ctx)?;
        Ok(buf)
    }

    fn trusted_sids() -> Result<TrustedSids, Fail> {
        let mut raw_token: HANDLE = std::ptr::null_mut();
        // SAFETY: opens query handle to the current process token.
        let ok = unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut raw_token) };
        bool_check(ok, "OpenProcessToken")?;
        let token = OwnedHandle(raw_token);
        Ok(TrustedSids {
            user_buf: query_token_info(token.0, TokenUser, "TokenUser")?,
            owner_buf: query_token_info(token.0, TokenOwner, "TokenOwner")?,
            system_buf: well_known_sid(WinLocalSystemSid, "WinLocalSystemSid")?,
            admins_buf: well_known_sid(WinBuiltinAdministratorsSid, "WinBuiltinAdministratorsSid")?,
        })
    }

    pub(super) fn check_ace(
        trusted_sid: bool,
        ace_type: u8,
        ace_flags: u8,
        mask: u32,
        is_ancestor: bool,
        path: &Path,
    ) -> Result<(), Fail> {
        if ace_type != ACCESS_ALLOWED_ACE_TYPE as u8 {
            return Err(Fail::Os(format!(
                "unsupported ACE type {ace_type} on {}",
                path.display()
            )));
        }
        if trusted_sid {
            return Ok(());
        }
        if !is_ancestor {
            return Err(Fail::Os(format!(
                "untrusted principal in private DACL on {}",
                path.display()
            )));
        }
        let inherit_only = (ace_flags & INHERIT_ONLY_ACE as u8) != 0;
        let write_bits = FILE_WRITE_DATA
            | FILE_DELETE_CHILD
            | DELETE
            | WRITE_DAC
            | WRITE_OWNER
            | GENERIC_WRITE
            | GENERIC_ALL;
        if !inherit_only && (mask & write_bits) != 0 {
            return Err(Fail::Os(format!(
                "unsafe writable ancestor DACL on {}",
                path.display()
            )));
        }
        Ok(())
    }

    pub(super) fn validate_sd(
        owner: PSID,
        dacl: *const ACL,
        sids: &TrustedSids,
        is_ancestor: bool,
        path: &Path,
    ) -> Result<(), Fail> {
        if owner.is_null() || !sids.is_trusted_sid(owner, is_ancestor) {
            return Err(Fail::Os(format!("untrusted owner on {}", path.display())));
        }
        if dacl.is_null() {
            return Err(Fail::Os(format!(
                "null DACL grants unrestricted access on {}",
                path.display()
            )));
        }
        let mut info = ACL_SIZE_INFORMATION {
            AceCount: 0,
            AclBytesInUse: 0,
            AclBytesFree: 0,
        };
        // SAFETY: `dacl` is non-null from security info query.
        let ok = unsafe {
            GetAclInformation(
                dacl,
                (&mut info as *mut ACL_SIZE_INFORMATION).cast(),
                std::mem::size_of::<ACL_SIZE_INFORMATION>() as u32,
                AclSizeInformation,
            )
        };
        bool_check(ok, "GetAclInformation")?;
        for idx in 0..info.AceCount {
            let mut raw_ace: *mut core::ffi::c_void = std::ptr::null_mut();
            // SAFETY: `idx < info.AceCount` for valid `dacl`.
            let got = unsafe { GetAce(dacl, idx, &mut raw_ace) };
            bool_check(got, "GetAce")?;
            // SAFETY: every ACE begins with `ACE_HEADER`; `ACCESS_ALLOWED_ACE` carries `Mask` + `SidStart`.
            let header = unsafe { &*(raw_ace as *const ACE_HEADER) };
            if header.AceType != ACCESS_ALLOWED_ACE_TYPE as u8 {
                return check_ace(false, header.AceType, 0, 0, is_ancestor, path);
            }
            // SAFETY: verified `ACCESS_ALLOWED_ACE_TYPE`, so ACE starts with `ACCESS_ALLOWED_ACE`.
            let ace = unsafe { &*(raw_ace as *const ACCESS_ALLOWED_ACE) };
            let sid = (&ace.SidStart as *const u32) as PSID;
            check_ace(
                sids.is_trusted_sid(sid, is_ancestor),
                header.AceType,
                header.AceFlags,
                ace.Mask,
                is_ancestor,
                path,
            )?;
        }
        Ok(())
    }

    pub(super) fn trusted_sids_ref() -> Result<TrustedSids, Fail> {
        trusted_sids()
    }

    pub(super) fn handle_file_info(
        file: &File,
        path: &Path,
    ) -> Result<BY_HANDLE_FILE_INFORMATION, Fail> {
        let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::zeroed();
        // SAFETY: queries handle attributes, link count and volume/file index on open handle.
        let ok = unsafe {
            GetFileInformationByHandle(file.as_raw_handle() as HANDLE, info.as_mut_ptr())
        };
        bool_check(
            ok,
            &format!("GetFileInformationByHandle({})", path.display()),
        )?;
        // SAFETY: `GetFileInformationByHandle` succeeded and initialized `info`.
        Ok(unsafe { info.assume_init() })
    }

    pub(super) fn reject_handle_reparse(
        info: &BY_HANDLE_FILE_INFORMATION,
        label: &str,
    ) -> Result<(), Fail> {
        if check_reparse_attrs(false, info.dwFileAttributes) {
            return Err(Fail::Os(format!("{label}: reparse point refused")));
        }
        Ok(())
    }

    pub(super) fn open_dir_handle_no_follow(
        path: &Path,
    ) -> Result<(File, BY_HANDLE_FILE_INFORMATION), Fail> {
        use std::os::windows::fs::OpenOptionsExt;
        let handle = ctx_io(
            OpenOptions::new()
                .access_mode(FILE_READ_ATTRIBUTES | READ_CONTROL)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
                .open(path),
            &format!("unsafe state path (cannot open): {}", path.display()),
        )?;
        let info = handle_file_info(&handle, path)?;
        reject_handle_reparse(&info, &format!("unsafe state path {}", path.display()))?;
        if (info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) == 0 {
            return Err(Fail::Os(format!(
                "unsafe non-directory state path: {}",
                path.display()
            )));
        }
        Ok((handle, info))
    }

    fn validate_handle_sd(
        file: &File,
        is_ancestor: bool,
        sids: &TrustedSids,
        path: &Path,
    ) -> Result<(), Fail> {
        let mut owner: PSID = std::ptr::null_mut();
        let mut dacl: *mut ACL = std::ptr::null_mut();
        let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        // SAFETY: reads owner and DACL from the open handle without resolving a path.
        let rc = unsafe {
            GetSecurityInfo(
                file.as_raw_handle() as HANDLE,
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                &mut owner,
                std::ptr::null_mut(),
                &mut dacl,
                std::ptr::null_mut(),
                &mut sd,
            )
        };
        let _sd_guard = LocalSd(sd);
        win32_err_check(rc, &format!("GetSecurityInfo({})", path.display()))?;
        validate_sd(owner, dacl, sids, is_ancestor, path)
    }

    pub(super) fn check_open_file_private_win(file: &File, path: &Path) -> Result<(), Fail> {
        let info = handle_file_info(file, path)?;
        reject_handle_reparse(&info, &format!("control file {}", path.display()))?;
        let sids = trusted_sids()?;
        validate_handle_sd(file, false, &sids, path)
    }

    pub(super) fn set_owner_only_dacl(path: &Path, is_dir: bool) -> Result<(), Fail> {
        let sids = trusted_sids()?;
        let user_sid = sids.user_psid();
        // SAFETY: computes byte length of valid `user_sid`.
        let user_len = unsafe { GetLengthSid(user_sid) };
        let acl_size = std::mem::size_of::<ACL>() as u32
            + std::mem::size_of::<ACCESS_ALLOWED_ACE>() as u32
            + user_len;
        let mut acl_buf = vec![0u64; u64_words_for_bytes(acl_size as usize)];
        let pacl = acl_buf.as_mut_ptr() as *mut ACL;
        // SAFETY: `acl_buf` is 8-byte aligned and sized for one `ACCESS_ALLOWED_ACE` with `user_sid`.
        let init_ok = unsafe { InitializeAcl(pacl, acl_size, ACL_REVISION) };
        bool_check(init_ok, "InitializeAcl")?;
        let flags = if is_dir {
            CONTAINER_INHERIT_ACE | OBJECT_INHERIT_ACE
        } else {
            0
        };
        // SAFETY: adds `FILE_ALL_ACCESS` ACE for current user SID only.
        let add_ok =
            unsafe { AddAccessAllowedAceEx(pacl, ACL_REVISION, flags, FILE_ALL_ACCESS, user_sid) };
        bool_check(add_ok, "AddAccessAllowedAceEx")?;
        let wide = wide_path(path);
        // SAFETY: sets protected owner-only DACL blocking inheritance from parents.
        let rc = unsafe {
            SetNamedSecurityInfoW(
                wide.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                pacl,
                std::ptr::null(),
            )
        };
        win32_err_check(rc, &format!("SetNamedSecurityInfoW({})", path.display()))
    }

    pub(super) fn verify_ancestors_win(abs_state: &Path, sids: &TrustedSids) -> Result<(), Fail> {
        let prefixes = ancestor_prefixes(abs_state);
        for p in prefixes.iter().take(prefixes.len().saturating_sub(1)) {
            let (dir_handle, _info) = open_dir_handle_no_follow(p)?;
            validate_handle_sd(&dir_handle, true, sids, p)?;
        }
        Ok(())
    }

    pub(super) fn verify_dir_tree_win(abs_state: &Path) -> Result<WinDirToken, Fail> {
        let sids = trusted_sids()?;
        verify_ancestors_win(abs_state, &sids)?;
        let (state_handle, state_info) = open_dir_handle_no_follow(abs_state)?;
        validate_handle_sd(&state_handle, false, &sids, abs_state)?;
        let stages = abs_state.join("stages");
        let (stages_handle, _sinfo) = open_dir_handle_no_follow(&stages)?;
        validate_handle_sd(&stages_handle, false, &sids, &stages)?;
        Ok(WinDirToken(
            state_info.dwVolumeSerialNumber,
            (u64::from(state_info.nFileIndexHigh) << 32) | u64::from(state_info.nFileIndexLow),
        ))
    }
}

#[cfg(windows)]
fn check_open_file_private(file: &File, path: &Path) -> Result<(), Fail> {
    check_open_regular_single_link(file, path, &format!("control file {}", path.display()))?;
    win_acl::check_open_file_private_win(file, path)
}

#[cfg(windows)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct WinDirToken(u32, u64);

#[cfg(windows)]
fn verify_dir_tree_and_identity(abs_state: &Path) -> Result<WinDirToken, Fail> {
    win_acl::verify_dir_tree_win(abs_state)
}

#[cfg(windows)]
fn verify_state_not_swapped(abs_state: &Path, expected_id: WinDirToken) -> Result<(), Fail> {
    let current_id = win_acl::verify_dir_tree_win(abs_state)?;
    check_same_identity(expected_id, current_id)
}

#[cfg(windows)]
pub fn init_private_state_dir(dir: &Path) -> Result<(), Fail> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
    let abs = resolve_abs_no_parent_dot(dir)?;
    let sids = win_acl::trusted_sids_ref()?;
    win_acl::verify_ancestors_win(&abs, &sids)?;
    io_err(std::fs::create_dir(&abs), "create", &abs)?;
    win_acl::set_owner_only_dacl(&abs, true)?;
    let stages = abs.join("stages");
    io_err(std::fs::create_dir(&stages), "create", &stages)?;
    win_acl::set_owner_only_dacl(&stages, true)?;
    let journal = abs.join("journal.jsonl");
    let f = io_err(
        OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(&journal),
        "create",
        &journal,
    )?;
    win_acl::set_owner_only_dacl(&journal, false)?;
    check_open_file_private(&f, &journal)?;
    io_err(f.sync_all(), "sync", &journal)?;
    win_acl::verify_dir_tree_win(&abs).map(|_| ())
}

#[cfg(windows)]
fn write_private_file(path: &Path, content: &[u8], create_new_only: bool) -> Result<(), Fail> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
    let mut opts = OpenOptions::new();
    opts.read(true)
        .write(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    if create_new_only {
        opts.create_new(true);
    } else {
        opts.create(true);
    }
    let mut f = io_err(opts.open(path), "create", path)?;
    let info = win_acl::handle_file_info(&f, path)?;
    win_acl::reject_handle_reparse(&info, "private control file")?;
    win_acl::set_owner_only_dacl(path, false)?;
    check_open_file_private(&f, path)?;
    if !create_new_only {
        io_err(f.set_len(0), "truncate", path)?;
    }
    write_and_sync_file(&mut f, content, "control_stage_sync", path)
}

#[cfg(windows)]
fn create_stage_file(path: &Path, content: &[u8]) -> Result<(), Fail> {
    write_private_file(path, content, true)
}

// --- Journal & outbox state machine ---

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OutboxStatus {
    Pending,
    Succeeded,
    Failed,
    OutcomeUnknown,
}

impl OutboxStatus {
    fn as_str(self) -> &'static str {
        match self {
            OutboxStatus::Pending => "PENDING",
            OutboxStatus::Succeeded => "SUCCEEDED",
            OutboxStatus::Failed => "FAILED",
            OutboxStatus::OutcomeUnknown => "OUTCOME_UNKNOWN",
        }
    }

    fn from_str(s: &str) -> Result<Self, Fail> {
        match s {
            "PENDING" => Ok(OutboxStatus::Pending),
            "SUCCEEDED" => Ok(OutboxStatus::Succeeded),
            "FAILED" => Ok(OutboxStatus::Failed),
            "OUTCOME_UNKNOWN" => Ok(OutboxStatus::OutcomeUnknown),
            _ => Err(Fail::Model(format!("unknown outbox status '{s}'"))),
        }
    }
}

#[derive(Clone)]
struct StagedEntry {
    stage_id: String,
    operation_hash: String,
    stage_hash: String,
    policy_hash: String,
    postcondition_hash: String,
    issued_at: i64,
    expires_at: i64,
}

#[derive(Clone)]
struct GrantedEntry {
    grant_id: String,
    stage_id: String,
    operation_hash: String,
    stage_hash: String,
    policy_hash: String,
    expires_at: i64,
}

#[derive(Clone)]
struct OutboxEntry {
    sequence: u64,
    attempt_id: String,
    stage_id: String,
    grant_id: String,
    operation_hash: String,
    stage_hash: String,
    policy_hash: String,
    timestamp: i64,
    status: OutboxStatus,
    evidence_hash: Option<String>,
    error_code: Option<String>,
}

struct JournalState {
    next_seq: u64,
    prev_hash: String,
    hwm: Option<i64>,
    stages: BTreeMap<String, StagedEntry>,
    grants: BTreeMap<String, Vec<GrantedEntry>>,
    grants_by_id: BTreeMap<String, GrantedEntry>,
    consumed_stages: BTreeSet<String>,
    consumed_grants: BTreeSet<String>,
    attempts: BTreeMap<String, Vec<OutboxEntry>>,
}

impl JournalState {
    fn empty() -> Self {
        Self {
            next_seq: 1,
            prev_hash: "0".repeat(64),
            hwm: None,
            stages: BTreeMap::new(),
            grants: BTreeMap::new(),
            grants_by_id: BTreeMap::new(),
            consumed_stages: BTreeSet::new(),
            consumed_grants: BTreeSet::new(),
            attempts: BTreeMap::new(),
        }
    }

    fn check_hwm(&self, now: i64) -> Result<(), Fail> {
        if let Some(prev) = self.hwm
            && now < prev
        {
            return Err(Fail::Model(format!(
                "clock moved backwards: observed {now} < high-water mark {prev}"
            )));
        }
        Ok(())
    }
}

fn opt_str_or_null(val: &Json, label: &str) -> Result<Option<String>, Fail> {
    match val {
        Json::Null => Ok(None),
        _ => Ok(Some(non_empty_ident(val, MAX_ERROR_CODE_CHARS, label)?)),
    }
}

fn opt_hex_or_null(val: &Json, label: &str) -> Result<Option<String>, Fail> {
    match val {
        Json::Null => Ok(None),
        _ => Ok(Some(require_hex_field(val, label)?)),
    }
}

fn verify_journal_envelope(
    m: &BTreeMap<&str, &Json>,
    state: &mut JournalState,
) -> Result<i64, Fail> {
    require_schema_v1(m["schema_version"], "journal record")?;
    let seq = require_u64(m["sequence"], "sequence")?;
    if seq != state.next_seq {
        return Err(Fail::Model(format!(
            "journal sequence gap: expected {}, got {seq}",
            state.next_seq
        )));
    }
    if require_hex_field(m["prev_hash"], "prev_hash")? != state.prev_hash {
        return Err(Fail::Model("journal prev_hash chain mismatch".into()));
    }
    let ts = require_i64(m["timestamp"], "timestamp")?;
    state.check_hwm(ts)?;
    state.hwm = Some(ts);
    Ok(ts)
}

fn parse_validity_window(
    m: &BTreeMap<&str, &Json>,
    label: &str,
    record_ts: i64,
    max_ttl: i64,
) -> Result<(i64, i64), Fail> {
    let issued_at = require_i64(m["issued_at"], "issued_at")?;
    let expires_at = require_i64(m["expires_at"], "expires_at")?;
    if issued_at != record_ts {
        return Err(Fail::Model(format!(
            "{label} record issued_at ({issued_at}) does not match timestamp ({record_ts})"
        )));
    }
    if issued_at > expires_at || expires_at > issued_at.saturating_add(max_ttl) {
        return Err(Fail::Model(format!(
            "{label} record validity window [{issued_at}, {expires_at}] exceeds {max_ttl}s TTL"
        )));
    }
    Ok((issued_at, expires_at))
}

fn check_digest_triple(
    label: &str,
    expected_op: &str,
    expected_stage: &str,
    expected_policy: &str,
    actual_op: &str,
    actual_stage: &str,
    actual_policy: &str,
) -> Result<(), Fail> {
    if actual_op != expected_op
        || actual_stage != expected_stage
        || actual_policy != expected_policy
    {
        return Err(Fail::Model(format!(
            "{label} operation_hash, stage_hash or policy_hash mismatch in journal"
        )));
    }
    Ok(())
}

fn verify_outbox_ownership<'a>(
    state: &'a JournalState,
    entry: &OutboxEntry,
) -> Result<(&'a StagedEntry, &'a GrantedEntry), Fail> {
    let staged = require_staged(&state.stages, &entry.stage_id)?;
    let granted = state.grants_by_id.get(&entry.grant_id).ok_or_else(|| {
        Fail::Model(format!(
            "OUTBOX references unknown grant_id {}",
            entry.grant_id
        ))
    })?;
    if granted.stage_id != entry.stage_id {
        return Err(Fail::Model(format!(
            "OUTBOX references grant {} not issued for stage {}",
            entry.grant_id, entry.stage_id
        )));
    }
    check_digest_triple(
        "OUTBOX staged",
        &staged.operation_hash,
        &staged.stage_hash,
        &staged.policy_hash,
        &entry.operation_hash,
        &entry.stage_hash,
        &entry.policy_hash,
    )?;
    check_digest_triple(
        "OUTBOX granted",
        &granted.operation_hash,
        &granted.stage_hash,
        &granted.policy_hash,
        &entry.operation_hash,
        &entry.stage_hash,
        &entry.policy_hash,
    )?;
    Ok((staged, granted))
}

fn verify_and_apply_line(state: &mut JournalState, line: &str) -> Result<(), Fail> {
    let parsed = pyjson::loads(line).map_err(|e| Fail::Model(format!("corrupt journal: {e}")))?;
    let pairs = as_obj(&parsed, "journal record")?;
    let mut without_hash = Vec::with_capacity(pairs.len());
    let mut record_hash: Option<String> = None;
    for (k, v) in pairs {
        if k == "record_hash" {
            record_hash = Some(require_hex_field(v, "record_hash")?);
        } else {
            without_hash.push((k.clone(), v.clone()));
        }
    }
    let rec_hash =
        record_hash.ok_or_else(|| Fail::Model("journal record missing record_hash".into()))?;
    let canon_body = canonical_json(&Json::Object(without_hash))?;
    if rec_hash != domain_sha256(DOMAIN_JOURNAL_RECORD, canon_body.as_bytes()) {
        return Err(Fail::Model("journal record checksum mismatch".into()));
    }

    let kind_val = pairs
        .iter()
        .find(|(k, _)| k == "kind")
        .map(|(_, v)| v)
        .ok_or_else(|| Fail::Model("journal record missing kind".into()))?;
    let kind = non_empty_ident(kind_val, 32, "journal.kind")?;
    match kind.as_str() {
        "CLOCK" => {
            let m = check_closed_keys(
                pairs,
                &[
                    "schema_version",
                    "sequence",
                    "kind",
                    "timestamp",
                    "prev_hash",
                    "record_hash",
                ],
                &[],
                "CLOCK record",
            )?;
            verify_journal_envelope(&m, state)?;
        }
        "STAGED" => {
            let m = check_closed_keys(
                pairs,
                &[
                    "schema_version",
                    "sequence",
                    "kind",
                    "timestamp",
                    "stage_id",
                    "operation_hash",
                    "stage_hash",
                    "policy_hash",
                    "postcondition_hash",
                    "issued_at",
                    "expires_at",
                    "prev_hash",
                    "record_hash",
                ],
                &[],
                "STAGED record",
            )?;
            let ts = verify_journal_envelope(&m, state)?;
            let sid = require_hex_field(m["stage_id"], "stage_id")?;
            if state.stages.contains_key(&sid) {
                return Err(Fail::Model("duplicate stage_id in journal".into()));
            }
            let (issued_at, expires_at) = parse_validity_window(&m, "STAGED", ts, STAGE_TTL_SECS)?;
            state.stages.insert(
                sid.clone(),
                StagedEntry {
                    stage_id: sid,
                    operation_hash: require_hex_field(m["operation_hash"], "operation_hash")?,
                    stage_hash: require_hex_field(m["stage_hash"], "stage_hash")?,
                    policy_hash: require_hex_field(m["policy_hash"], "policy_hash")?,
                    postcondition_hash: require_hex_field(
                        m["postcondition_hash"],
                        "postcondition_hash",
                    )?,
                    issued_at,
                    expires_at,
                },
            );
        }
        "GRANTED" => {
            let m = check_closed_keys(
                pairs,
                &[
                    "schema_version",
                    "sequence",
                    "kind",
                    "timestamp",
                    "grant_id",
                    "stage_id",
                    "operation_hash",
                    "stage_hash",
                    "policy_hash",
                    "issued_at",
                    "expires_at",
                    "prev_hash",
                    "record_hash",
                ],
                &[],
                "GRANTED record",
            )?;
            let ts = verify_journal_envelope(&m, state)?;
            let sid = require_hex_field(m["stage_id"], "stage_id")?;
            let staged = require_staged(&state.stages, &sid)?;
            ensure_not_consumed(&state.consumed_stages, &sid, "stage_id")?;
            let grant_id = require_hex_field(m["grant_id"], "grant_id")?;
            if state.grants_by_id.contains_key(&grant_id) {
                return Err(Fail::Model(format!(
                    "duplicate grant_id {grant_id} in journal"
                )));
            }
            let (issued_at, expires_at) = parse_validity_window(&m, "GRANTED", ts, GRANT_TTL_SECS)?;
            if issued_at >= staged.expires_at || expires_at > staged.expires_at {
                return Err(Fail::Model(
                    "GRANTED validity window escapes STAGED window".into(),
                ));
            }
            let operation_hash = require_hex_field(m["operation_hash"], "operation_hash")?;
            let stage_hash = require_hex_field(m["stage_hash"], "stage_hash")?;
            let policy_hash = require_hex_field(m["policy_hash"], "policy_hash")?;
            check_digest_triple(
                "GRANTED",
                &staged.operation_hash,
                &staged.stage_hash,
                &staged.policy_hash,
                &operation_hash,
                &stage_hash,
                &policy_hash,
            )?;
            let granted = GrantedEntry {
                grant_id: grant_id.clone(),
                stage_id: sid.clone(),
                operation_hash,
                stage_hash,
                policy_hash,
                expires_at,
            };
            state.grants_by_id.insert(grant_id, granted.clone());
            state.grants.entry(sid).or_default().push(granted);
        }
        "OUTBOX" => {
            let m = check_closed_keys(
                pairs,
                &[
                    "schema_version",
                    "sequence",
                    "kind",
                    "attempt_id",
                    "stage_id",
                    "grant_id",
                    "operation_hash",
                    "stage_hash",
                    "policy_hash",
                    "timestamp",
                    "status",
                    "evidence_hash",
                    "error_code",
                    "prev_hash",
                    "record_hash",
                ],
                &[],
                "OUTBOX record",
            )?;
            let ts = verify_journal_envelope(&m, state)?;
            let status =
                OutboxStatus::from_str(&non_empty_ident(m["status"], 32, "outbox.status")?)?;
            let attempt_id = require_hex_field(m["attempt_id"], "attempt_id")?;
            let stage_id = require_hex_field(m["stage_id"], "stage_id")?;
            let grant_id = require_hex_field(m["grant_id"], "grant_id")?;
            let entry = OutboxEntry {
                sequence: state.next_seq,
                attempt_id: attempt_id.clone(),
                stage_id: stage_id.clone(),
                grant_id: grant_id.clone(),
                operation_hash: require_hex_field(m["operation_hash"], "operation_hash")?,
                stage_hash: require_hex_field(m["stage_hash"], "stage_hash")?,
                policy_hash: require_hex_field(m["policy_hash"], "policy_hash")?,
                timestamp: ts,
                status,
                evidence_hash: opt_hex_or_null(m["evidence_hash"], "evidence_hash")?,
                error_code: opt_str_or_null(m["error_code"], "error_code")?,
            };
            let (staged, granted) = verify_outbox_ownership(state, &entry)?;
            let grant_expires_at = granted.expires_at;
            let stage_expires_at = staged.expires_at;
            let hist = state.attempts.entry(attempt_id).or_default();
            match (hist.last().map(|e| e.status), status) {
                (None, OutboxStatus::Pending) => {
                    ensure_not_consumed(&state.consumed_stages, &stage_id, "stage_id")?;
                    ensure_not_consumed(&state.consumed_grants, &grant_id, "grant_id")?;
                    if ts >= grant_expires_at || ts >= stage_expires_at {
                        return Err(Fail::Model(
                            "OUTBOX PENDING timestamp exceeds grant or stage expiry".into(),
                        ));
                    }
                    if entry.evidence_hash.is_some() || entry.error_code.is_some() {
                        return Err(Fail::Model(
                            "OUTBOX PENDING cannot include evidence_hash or error_code".into(),
                        ));
                    }
                    state.consumed_stages.insert(stage_id);
                    state.consumed_grants.insert(grant_id);
                }
                (
                    Some(OutboxStatus::Pending),
                    OutboxStatus::Succeeded | OutboxStatus::Failed | OutboxStatus::OutcomeUnknown,
                )
                | (
                    Some(OutboxStatus::OutcomeUnknown),
                    OutboxStatus::Succeeded | OutboxStatus::Failed,
                ) => {
                    if hist.last().is_some_and(|prev| {
                        prev.stage_id != stage_id
                            || prev.grant_id != grant_id
                            || prev.operation_hash != entry.operation_hash
                            || prev.stage_hash != entry.stage_hash
                            || prev.policy_hash != entry.policy_hash
                    }) {
                        return Err(Fail::Model(
                            "OUTBOX settlement metadata mismatch against attempt".into(),
                        ));
                    }
                    if entry.evidence_hash.is_none()
                        || (status == OutboxStatus::Succeeded && entry.error_code.is_some())
                        || (status == OutboxStatus::Failed && entry.error_code.is_none())
                    {
                        return Err(Fail::Model(
                            "OUTBOX settlement evidence_hash or error_code invariant violated"
                                .into(),
                        ));
                    }
                }
                _ => return Err(Fail::Model("invalid outbox transition in journal".into())),
            }
            hist.push(entry);
        }
        other => {
            return Err(Fail::Model(format!(
                "unknown journal record kind '{other}'"
            )));
        }
    }

    state.next_seq += 1;
    state.prev_hash = rec_hash;
    Ok(())
}

fn parse_journal_text(text: &str) -> Result<JournalState, Fail> {
    if text.is_empty() {
        return Ok(JournalState::empty());
    }
    if !text.ends_with('\n') {
        return Err(Fail::Model(
            "journal ends with partial unterminated record".into(),
        ));
    }
    let mut state = JournalState::empty();
    for line in text.split('\n').filter(|l| !l.is_empty()) {
        if line.contains('\r') {
            return Err(Fail::Model(
                "journal line contains invalid carriage return".into(),
            ));
        }
        verify_and_apply_line(&mut state, line)?;
    }
    Ok(state)
}

fn open_locked_journal(
    state_dir: &Path,
    read_only: bool,
) -> Result<(PathBuf, File, JournalState), Fail> {
    let abs = resolve_abs_no_parent_dot(state_dir)?;
    let identity = verify_dir_tree_and_identity(&abs)?;
    let journal_path = abs.join("journal.jsonl");
    preflight_regular_file(&journal_path, "journal.jsonl")?;
    let mut file = open_no_follow(&journal_path, read_only, "journal.jsonl")?;
    fault_err("control_lock")?;
    let lock_res = if read_only {
        file.lock_shared()
    } else {
        file.lock()
    };
    io_err(lock_res, "lock", &journal_path)?;
    check_open_file_private(&file, &journal_path)?;
    verify_state_not_swapped(&abs, identity)?;
    io_err(file.seek(SeekFrom::Start(0)), "seek", &journal_path)?;
    let text = read_limited_utf8(&mut file, MAX_JOURNAL_BYTES, "journal.jsonl")?;
    let parsed = parse_journal_text(&text)?;
    Ok((abs, file, parsed))
}

fn open_locked_state_with_policy(
    state_dir: &Path,
    read_only: bool,
) -> Result<(PathBuf, File, JournalState, HostExecutionPolicy, String), Fail> {
    let (abs, file, jstate) = open_locked_journal(state_dir, read_only)?;
    let (policy, policy_hash) = load_host_policy_from_abs(&abs)?;
    verify_dir_tree_and_identity(&abs)?;
    Ok((abs, file, jstate, policy, policy_hash))
}

fn append_journal_record(
    file: &mut File,
    state: &mut JournalState,
    mut fields: Vec<(String, Json)>,
) -> Result<u64, Fail> {
    let seq = state.next_seq;
    fields.push(("schema_version".into(), Json::Int(SCHEMA_VERSION.into())));
    fields.push(("sequence".into(), Json::Int(seq.into())));
    fields.push(("prev_hash".into(), Json::str_obj(&state.prev_hash)));
    let body_canon = canonical_json(&Json::Object(fields.clone()))?;
    let rec_hash = domain_sha256(DOMAIN_JOURNAL_RECORD, body_canon.as_bytes());
    fields.push(("record_hash".into(), Json::str_obj(&rec_hash)));
    let mut line = canonical_json(&Json::Object(fields))?;
    line.push('\n');
    ctx_io(file.seek(SeekFrom::End(0)), "seek journal end")?;
    write_and_sync_file(
        file,
        line.as_bytes(),
        "control_journal_sync",
        Path::new("journal.jsonl"),
    )?;
    state.next_seq += 1;
    state.prev_hash = rec_hash;
    Ok(seq)
}

fn persist_clock_if_newer(file: &mut File, state: &mut JournalState, now: i64) -> Result<(), Fail> {
    if state.hwm.is_none_or(|prev| now > prev) {
        append_journal_record(
            file,
            state,
            vec![
                ("kind".into(), Json::str_obj("CLOCK")),
                ("timestamp".into(), Json::Int(now.into())),
            ],
        )?;
        state.hwm = Some(now);
    }
    Ok(())
}

fn load_verified_stage_file(
    abs_state: &Path,
    stage_id: &str,
    expected: &StagedEntry,
) -> Result<(), Fail> {
    let stage_path = abs_state.join("stages").join(format!("{stage_id}.json"));
    preflight_regular_file(&stage_path, "stage file")?;
    let mut f = open_no_follow(&stage_path, true, "stage file")?;
    check_open_file_private(&f, &stage_path)?;
    let text = read_limited_utf8(&mut f, MAX_INPUT_BYTES, "stage file")?;
    let json = pyjson::loads(&text).map_err(|e| Fail::Model(format!("stage file: {e}")))?;
    let m = closed_obj(
        &json,
        &[
            "schema_version",
            "stage_id",
            "operation_hash",
            "stage_hash",
            "policy_hash",
            "issued_at",
            "expires_at",
        ],
        &[],
        "stage file",
    )?;
    require_schema_v1(m["schema_version"], "stage file")?;
    let matches = require_hex_field(m["stage_id"], "stage_id")? == expected.stage_id
        && require_hex_field(m["operation_hash"], "operation_hash")? == expected.operation_hash
        && require_hex_field(m["stage_hash"], "stage_hash")? == expected.stage_hash
        && require_hex_field(m["policy_hash"], "policy_hash")? == expected.policy_hash
        && require_i64(m["issued_at"], "issued_at")? == expected.issued_at
        && require_i64(m["expires_at"], "expires_at")? == expected.expires_at;
    if !matches {
        return Err(Fail::Model(
            "stage file contents do not match journal STAGED record".into(),
        ));
    }
    Ok(())
}

fn outbox_payload(entry: &OutboxEntry) -> Json {
    Json::Object(vec![
        ("schema_version".into(), Json::Int(SCHEMA_VERSION.into())),
        ("sequence".into(), Json::Int(entry.sequence.into())),
        ("attempt_id".into(), Json::str_obj(&entry.attempt_id)),
        ("stage_id".into(), Json::str_obj(&entry.stage_id)),
        ("grant_id".into(), Json::str_obj(&entry.grant_id)),
        (
            "operation_hash".into(),
            Json::str_obj(&entry.operation_hash),
        ),
        ("stage_hash".into(), Json::str_obj(&entry.stage_hash)),
        ("policy_hash".into(), Json::str_obj(&entry.policy_hash)),
        ("timestamp".into(), Json::Int(entry.timestamp.into())),
        ("status".into(), Json::str_obj(entry.status.as_str())),
        (
            "evidence_hash".into(),
            entry
                .evidence_hash
                .as_deref()
                .map_or(Json::Null, Json::str_obj),
        ),
        (
            "error_code".into(),
            entry
                .error_code
                .as_deref()
                .map_or(Json::Null, Json::str_obj),
        ),
    ])
}

fn valid_hex_id(id: &str, name: &str) -> Result<(), Fail> {
    if is_valid_hex_id(id) {
        Ok(())
    } else {
        Err(Fail::Model(format!(
            "{name} must be 64 lower-case hex characters"
        )))
    }
}

fn generate_hex_id(entropy: &dyn Entropy, label: &str) -> Result<String, Fail> {
    let id = entropy.random_id_hex()?;
    if !is_valid_hex_id(&id) {
        return Err(Fail::Os(format!("entropy returned invalid {label}")));
    }
    Ok(id)
}

fn record_outbox_entry(
    journal_file: &mut File,
    jstate: &mut JournalState,
    mut entry: OutboxEntry,
) -> Result<(u64, Json), Fail> {
    let fields = vec![
        ("kind".into(), Json::str_obj("OUTBOX")),
        ("attempt_id".into(), Json::str_obj(&entry.attempt_id)),
        ("stage_id".into(), Json::str_obj(&entry.stage_id)),
        ("grant_id".into(), Json::str_obj(&entry.grant_id)),
        (
            "operation_hash".into(),
            Json::str_obj(&entry.operation_hash),
        ),
        ("stage_hash".into(), Json::str_obj(&entry.stage_hash)),
        ("policy_hash".into(), Json::str_obj(&entry.policy_hash)),
        ("timestamp".into(), Json::Int(entry.timestamp.into())),
        ("status".into(), Json::str_obj(entry.status.as_str())),
        (
            "evidence_hash".into(),
            entry
                .evidence_hash
                .as_deref()
                .map_or(Json::Null, Json::str_obj),
        ),
        (
            "error_code".into(),
            entry
                .error_code
                .as_deref()
                .map_or(Json::Null, Json::str_obj),
        ),
    ];
    let seq = append_journal_record(journal_file, jstate, fields)?;
    entry.sequence = seq;
    Ok((seq, outbox_payload(&entry)))
}

fn blocked_outcome(cmd: &str, reason: &str) -> Outcome {
    Outcome::of(EXIT_BLOCKED, Json::Null, format!("{cmd}: {reason}"))
}

fn check_stage_usable(
    cmd: &str,
    stage_id: &str,
    parsed: &ParsedRequest,
    jstate: &mut JournalState,
    staged: &StagedEntry,
    now: i64,
    persist_target: Option<&mut File>,
) -> Result<Option<Outcome>, Fail> {
    if jstate.consumed_stages.contains(stage_id) {
        return Ok(Some(blocked_outcome(cmd, "stage already consumed")));
    }
    if parsed.operation_hash != staged.operation_hash || parsed.stage_hash != staged.stage_hash {
        let msg = if cmd == "fence" {
            "live request preconditions or facts do not match staged hash"
        } else {
            "request does not match staged operation or facts hash"
        };
        return Ok(Some(blocked_outcome(cmd, msg)));
    }
    if now >= staged.expires_at {
        if let Some(jf) = persist_target {
            persist_clock_if_newer(jf, jstate, now)?;
        }
        return Ok(Some(blocked_outcome(cmd, "stage expired")));
    }
    Ok(None)
}

fn require_staged<'a>(
    stages: &'a BTreeMap<String, StagedEntry>,
    stage_id: &str,
) -> Result<&'a StagedEntry, Fail> {
    stages
        .get(stage_id)
        .ok_or_else(|| Fail::Model(format!("unknown stage_id {stage_id}")))
}

fn ensure_not_consumed(set: &BTreeSet<String>, id: &str, label: &str) -> Result<(), Fail> {
    if set.contains(id) {
        return Err(Fail::Model(format!("{label} already consumed in journal")));
    }
    Ok(())
}

struct StageOpData {
    parsed: ParsedRequest,
    policy: HostExecutionPolicy,
    now: i64,
    journal_file: File,
    jstate: JournalState,
    staged: StagedEntry,
}

enum StageOpPrep {
    Ready(Box<StageOpData>),
    Refused(Outcome),
}

fn prepare_stage_op(
    cmd: &str,
    stage_id: &str,
    request_input: JsonInput<'_>,
    state_dir: &Path,
    clock: &dyn Clock,
    read_only: bool,
) -> Result<StageOpPrep, Fail> {
    valid_hex_id(stage_id, "STAGE_ID")?;
    let req_json = read_strict_json_input(request_input, "request")?;
    let parsed = parse_request(&req_json)?;
    let now = clock.now_utc()?;
    let (abs_state, journal_file, jstate, policy, policy_hash) =
        open_locked_state_with_policy(state_dir, read_only)?;
    jstate.check_hwm(now)?;
    let staged = require_staged(&jstate.stages, stage_id)?.clone();
    load_verified_stage_file(&abs_state, stage_id, &staged)?;
    if policy_hash != staged.policy_hash {
        return Ok(StageOpPrep::Refused(blocked_outcome(
            cmd,
            "host policy changed since request was staged",
        )));
    }
    if let Some(refused) = enforce_execution_policy(&req_json, cmd, &parsed, &policy)? {
        return Ok(StageOpPrep::Refused(refused));
    }
    Ok(StageOpPrep::Ready(Box::new(StageOpData {
        parsed,
        policy,
        now,
        journal_file,
        jstate,
        staged,
    })))
}

// --- Public command entry points ---

fn stage_inner(
    request_input: JsonInput<'_>,
    state_dir: &Path,
    clock: &dyn Clock,
    entropy: &dyn Entropy,
) -> Result<Outcome, Fail> {
    let req_json = read_strict_json_input(request_input, "request")?;
    let parsed = parse_request(&req_json)?;
    let now = clock.now_utc()?;
    let (abs_state, mut journal_file, mut jstate, policy, policy_hash) =
        open_locked_state_with_policy(state_dir, false)?;
    jstate.check_hwm(now)?;
    if let Some(refused) = enforce_execution_policy(&req_json, "stage", &parsed, &policy)? {
        return Ok(refused);
    }
    let stage_id = generate_hex_id(entropy, "stage_id")?;
    let expires_at = now.saturating_add(STAGE_TTL_SECS);
    let stage_obj = Json::Object(vec![
        ("schema_version".into(), Json::Int(SCHEMA_VERSION.into())),
        ("stage_id".into(), Json::str_obj(&stage_id)),
        (
            "operation_hash".into(),
            Json::str_obj(&parsed.operation_hash),
        ),
        ("stage_hash".into(), Json::str_obj(&parsed.stage_hash)),
        ("policy_hash".into(), Json::str_obj(&policy_hash)),
        ("issued_at".into(), Json::Int(now.into())),
        ("expires_at".into(), Json::Int(expires_at.into())),
    ]);
    let stage_bytes = format!("{}\n", canonical_json(&stage_obj)?);
    let stage_path = abs_state.join("stages").join(format!("{stage_id}.json"));
    create_stage_file(&stage_path, stage_bytes.as_bytes())?;
    let rec_fields = vec![
        ("kind".into(), Json::str_obj("STAGED")),
        ("timestamp".into(), Json::Int(now.into())),
        ("stage_id".into(), Json::str_obj(&stage_id)),
        (
            "operation_hash".into(),
            Json::str_obj(&parsed.operation_hash),
        ),
        ("stage_hash".into(), Json::str_obj(&parsed.stage_hash)),
        ("policy_hash".into(), Json::str_obj(&policy_hash)),
        (
            "postcondition_hash".into(),
            Json::str_obj(&parsed.postcondition_hash),
        ),
        ("issued_at".into(), Json::Int(now.into())),
        ("expires_at".into(), Json::Int(expires_at.into())),
    ];
    append_journal_record(&mut journal_file, &mut jstate, rec_fields)?;
    let payload = Json::Object(vec![
        ("schema_version".into(), Json::Int(SCHEMA_VERSION.into())),
        ("stage_id".into(), Json::str_obj(&stage_id)),
        (
            "operation_hash".into(),
            Json::str_obj(&parsed.operation_hash),
        ),
        ("stage_hash".into(), Json::str_obj(&parsed.stage_hash)),
        ("policy_hash".into(), Json::str_obj(&policy_hash)),
        ("issued_at".into(), Json::Int(now.into())),
        ("expires_at".into(), Json::Int(expires_at.into())),
        ("status".into(), Json::str_obj("STAGED_AWAITING_APPROVAL")),
    ]);
    Ok(Outcome::of(
        EXIT_PENDING,
        payload,
        format!("stage: staged {stage_id} (awaiting human grant; expires_at={expires_at})"),
    ))
}

pub fn stage_with(
    request_from: &Path,
    state_dir: &Path,
    clock: &dyn Clock,
    entropy: &dyn Entropy,
) -> Outcome {
    run_outcome("stage", || {
        stage_inner(JsonInput::File(request_from), state_dir, clock, entropy)
    })
}

pub fn stage_bytes_with(
    request_bytes: &[u8],
    state_dir: &Path,
    clock: &dyn Clock,
    entropy: &dyn Entropy,
) -> Outcome {
    run_outcome("stage", || {
        stage_inner(JsonInput::Bytes(request_bytes), state_dir, clock, entropy)
    })
}

pub fn grant_with(
    stage_id: &str,
    request_from: &Path,
    state_dir: &Path,
    clock: &dyn Clock,
    entropy: &dyn Entropy,
    prompt: &mut dyn ApprovalPrompt,
) -> Outcome {
    run_outcome("grant", || {
        let (now0, summary, phrase) = {
            let StageOpData {
                parsed,
                policy,
                now: now0,
                journal_file: jf,
                mut jstate,
                staged,
            } = match prepare_stage_op(
                "grant",
                stage_id,
                JsonInput::File(request_from),
                state_dir,
                clock,
                true,
            )? {
                StageOpPrep::Ready(data) => *data,
                StageOpPrep::Refused(refused) => return Ok(refused),
            };
            if let Some(blocked) =
                check_stage_usable("grant", stage_id, &parsed, &mut jstate, &staged, now0, None)?
            {
                drop(jf);
                if now0 >= staged.expires_at
                    && let StageOpPrep::Ready(wdata) = prepare_stage_op(
                        "grant",
                        stage_id,
                        JsonInput::File(request_from),
                        state_dir,
                        clock,
                        false,
                    )?
                {
                    let (mut wjf, mut wjs) = (wdata.journal_file, wdata.jstate);
                    persist_clock_if_newer(&mut wjf, &mut wjs, now0)?;
                }
                return Ok(blocked);
            }
            (
                now0,
                format!(
                    "{}\n  host_bound_entity: {}\n  policy_hash: {}\n  stage_id: {stage_id}\n  expires_at: {}",
                    parsed.summary,
                    escape_terminal(&policy.bound_entity),
                    staged.policy_hash,
                    staged.expires_at
                ),
                format!("APPROVE {}", &stage_id[..8]),
            )
        };
        if !prompt.confirm(&summary, &phrase)? {
            return Ok(blocked_outcome("grant", "declined by interactive reviewer"));
        }
        let StageOpData {
            parsed,
            policy: _,
            now,
            mut journal_file,
            mut jstate,
            staged,
        } = match prepare_stage_op(
            "grant",
            stage_id,
            JsonInput::File(request_from),
            state_dir,
            clock,
            false,
        )? {
            StageOpPrep::Ready(data) => *data,
            StageOpPrep::Refused(refused) => return Ok(refused),
        };
        if now < now0 {
            return Err(Fail::Model(format!(
                "clock moved backwards during approval: observed {now} < pre-prompt {now0}"
            )));
        }
        if let Some(blocked) = check_stage_usable(
            "grant",
            stage_id,
            &parsed,
            &mut jstate,
            &staged,
            now,
            Some(&mut journal_file),
        )? {
            return Ok(blocked);
        }
        let grant_id = generate_hex_id(entropy, "grant_id")?;
        let expires_at = now.saturating_add(GRANT_TTL_SECS).min(staged.expires_at);
        let fields = vec![
            ("kind".into(), Json::str_obj("GRANTED")),
            ("timestamp".into(), Json::Int(now.into())),
            ("grant_id".into(), Json::str_obj(&grant_id)),
            ("stage_id".into(), Json::str_obj(stage_id)),
            (
                "operation_hash".into(),
                Json::str_obj(&staged.operation_hash),
            ),
            ("stage_hash".into(), Json::str_obj(&staged.stage_hash)),
            ("policy_hash".into(), Json::str_obj(&staged.policy_hash)),
            ("issued_at".into(), Json::Int(now.into())),
            ("expires_at".into(), Json::Int(expires_at.into())),
        ];
        append_journal_record(&mut journal_file, &mut jstate, fields)?;
        let payload = Json::Object(vec![
            ("schema_version".into(), Json::Int(SCHEMA_VERSION.into())),
            ("grant_id".into(), Json::str_obj(&grant_id)),
            ("stage_id".into(), Json::str_obj(stage_id)),
            ("stage_hash".into(), Json::str_obj(&staged.stage_hash)),
            (
                "operation_hash".into(),
                Json::str_obj(&staged.operation_hash),
            ),
            ("policy_hash".into(), Json::str_obj(&staged.policy_hash)),
            ("issued_at".into(), Json::Int(now.into())),
            ("expires_at".into(), Json::Int(expires_at.into())),
            ("status".into(), Json::str_obj("GRANTED")),
        ]);
        Ok(Outcome::of(
            EXIT_OK,
            payload,
            format!("grant: minted {grant_id} for stage {stage_id} (expires_at={expires_at})"),
        ))
    })
}

fn fence_inner(
    stage_id: &str,
    request_input: JsonInput<'_>,
    state_dir: &Path,
    clock: &dyn Clock,
    entropy: &dyn Entropy,
) -> Result<Outcome, Fail> {
    let StageOpData {
        parsed,
        policy: _,
        now,
        mut journal_file,
        mut jstate,
        staged,
    } = match prepare_stage_op("fence", stage_id, request_input, state_dir, clock, false)? {
        StageOpPrep::Ready(data) => *data,
        StageOpPrep::Refused(refused) => return Ok(refused),
    };
    if let Some(blocked) = check_stage_usable(
        "fence",
        stage_id,
        &parsed,
        &mut jstate,
        &staged,
        now,
        Some(&mut journal_file),
    )? {
        return Ok(blocked);
    }
    let Some(grant) = jstate
        .grants
        .get(stage_id)
        .and_then(|list| list.last())
        .cloned()
    else {
        return Ok(Outcome::of(
            EXIT_PENDING,
            Json::Null,
            format!("fence: missing grant for stage {stage_id}"),
        ));
    };
    ensure_not_consumed(&jstate.consumed_grants, &grant.grant_id, "grant_id")?;
    if now >= grant.expires_at {
        persist_clock_if_newer(&mut journal_file, &mut jstate, now)?;
        return Ok(blocked_outcome("fence", "grant expired"));
    }
    let attempt_id = generate_hex_id(entropy, "attempt_id")?;
    let (seq, payload) = record_outbox_entry(
        &mut journal_file,
        &mut jstate,
        OutboxEntry {
            sequence: 0,
            attempt_id: attempt_id.clone(),
            stage_id: stage_id.to_string(),
            grant_id: grant.grant_id,
            operation_hash: staged.operation_hash,
            stage_hash: staged.stage_hash,
            policy_hash: staged.policy_hash,
            timestamp: now,
            status: OutboxStatus::Pending,
            evidence_hash: None,
            error_code: None,
        },
    )?;
    Ok(Outcome::of(
        EXIT_OK,
        payload,
        format!("fence: authorised attempt {attempt_id} (seq={seq}, status=PENDING)"),
    ))
}

pub fn fence_with(
    stage_id: &str,
    request_from: &Path,
    state_dir: &Path,
    clock: &dyn Clock,
    entropy: &dyn Entropy,
) -> Outcome {
    run_outcome("fence", || {
        fence_inner(
            stage_id,
            JsonInput::File(request_from),
            state_dir,
            clock,
            entropy,
        )
    })
}

fn settle_inner(
    attempt_id: &str,
    evidence_input: JsonInput<'_>,
    state_dir: &Path,
    clock: &dyn Clock,
) -> Result<Outcome, Fail> {
    valid_hex_id(attempt_id, "ATTEMPT_ID")?;
    let ev_json = read_strict_json_input(evidence_input, "evidence")?;
    if let Some(field_path) = find_raw_pii(&ev_json, "evidence") {
        return Ok(blocked_outcome(
            "settle",
            &format!("raw PII refused before persistence under {field_path}"),
        ));
    }
    let now = clock.now_utc()?;
    let (_abs_state, mut journal_file, mut jstate) = open_locked_journal(state_dir, false)?;
    jstate.check_hwm(now)?;
    let last = jstate
        .attempts
        .get(attempt_id)
        .and_then(|hist| hist.last())
        .cloned()
        .ok_or_else(|| Fail::Model(format!("unknown attempt_id {attempt_id}")))?;
    let staged = require_staged(&jstate.stages, &last.stage_id)?.clone();
    if matches!(last.status, OutboxStatus::Succeeded | OutboxStatus::Failed) {
        return Ok(Outcome::of(
            EXIT_BLOCKED,
            Json::Null,
            format!(
                "settle: attempt {attempt_id} already settled as {}",
                last.status.as_str()
            ),
        ));
    }
    let (settlement, evidence_hash, error_code) =
        match parse_evidence(&ev_json, attempt_id, &staged.postcondition_hash)? {
            EvidenceOutcome::Apply {
                status,
                evidence_hash,
                error_code,
            } => (status, evidence_hash, error_code),
            EvidenceOutcome::Blocked(reason) => {
                return Ok(Outcome::of(
                    EXIT_BLOCKED,
                    Json::Null,
                    format!("settle: {reason}"),
                ));
            }
        };
    let status: OutboxStatus = settlement.into();
    if last.status == OutboxStatus::OutcomeUnknown && status == OutboxStatus::OutcomeUnknown {
        return Ok(Outcome::of(
            EXIT_BLOCKED,
            Json::Null,
            "settle: OUTCOME_UNKNOWN can only settle to SUCCEEDED or FAILED",
        ));
    }
    let (seq, payload) = record_outbox_entry(
        &mut journal_file,
        &mut jstate,
        OutboxEntry {
            sequence: 0,
            attempt_id: attempt_id.to_string(),
            stage_id: last.stage_id,
            grant_id: last.grant_id,
            operation_hash: last.operation_hash,
            stage_hash: last.stage_hash,
            policy_hash: last.policy_hash,
            timestamp: now,
            status,
            evidence_hash: Some(evidence_hash),
            error_code,
        },
    )?;
    let code = match settlement {
        SettlementStatus::Succeeded => EXIT_OK,
        SettlementStatus::Failed => EXIT_BLOCKED,
        SettlementStatus::OutcomeUnknown => EXIT_PENDING,
    };
    Ok(Outcome::of(
        code,
        payload,
        format!(
            "settle: attempt {attempt_id} recorded {} (seq={seq})",
            status.as_str()
        ),
    ))
}

pub fn settle_with(
    attempt_id: &str,
    evidence_from: &Path,
    state_dir: &Path,
    clock: &dyn Clock,
) -> Outcome {
    run_outcome("settle", || {
        settle_inner(attempt_id, JsonInput::File(evidence_from), state_dir, clock)
    })
}

pub fn recover_with(state_dir: &Path) -> Outcome {
    run_outcome("recover", || {
        let (_abs_state, _journal_file, jstate) = open_locked_journal(state_dir, true)?;
        let mut succeeded = Vec::new();
        let mut failed = Vec::new();
        let mut unknown = Vec::new();
        for last in jstate.attempts.values().filter_map(|h| h.last()) {
            let item = outbox_payload(last);
            match last.status {
                OutboxStatus::Succeeded => succeeded.push(item),
                OutboxStatus::Failed => failed.push(item),
                OutboxStatus::Pending | OutboxStatus::OutcomeUnknown => unknown.push(item),
            }
        }
        let staged_unconsumed = jstate
            .stages
            .keys()
            .filter(|sid| !jstate.consumed_stages.contains(*sid))
            .count();
        let counts = Json::Object(vec![
            ("succeeded".into(), Json::Int(succeeded.len().into())),
            ("failed".into(), Json::Int(failed.len().into())),
            ("outcome_unknown".into(), Json::Int(unknown.len().into())),
            (
                "staged_unconsumed".into(),
                Json::Int(staged_unconsumed.into()),
            ),
        ]);
        let summary = format!(
            "recover: succeeded={} failed={} outcome_unknown={} staged_unconsumed={}",
            succeeded.len(),
            failed.len(),
            unknown.len(),
            staged_unconsumed
        );
        let code = if !unknown.is_empty() {
            EXIT_PENDING
        } else if !failed.is_empty() {
            EXIT_BLOCKED
        } else {
            EXIT_OK
        };
        let payload = Json::Object(vec![
            ("schema_version".into(), Json::Int(SCHEMA_VERSION.into())),
            ("counts".into(), counts),
            ("succeeded".into(), Json::Array(succeeded)),
            ("failed".into(), Json::Array(failed)),
            ("outcome_unknown".into(), Json::Array(unknown)),
        ]);
        Ok(Outcome::of(code, payload, summary))
    })
}

// --- CLI adapters (always wire real SystemClock, OsEntropy, TerminalApproval) ---

fn emit_cli(out: Outcome, json: bool) -> u8 {
    if out.code == EXIT_INVALID {
        errln!("{}", out.message);
        return EXIT_INVALID;
    }
    if json {
        let obj = match &out.payload {
            Json::Null => {
                let status = if out.code == EXIT_PENDING {
                    "PENDING"
                } else {
                    "BLOCKED"
                };
                Json::Object(vec![
                    ("schema_version".into(), Json::Int(SCHEMA_VERSION.into())),
                    ("status".into(), Json::str_obj(status)),
                    ("message".into(), Json::str_obj(&out.message)),
                ])
            }
            payload => payload.clone(),
        };
        outln!("{}", pyjson::dumps(&obj, false));
    } else {
        outln!("{}", out.message);
    }
    out.code
}

fn cli_json_input(arg: &str) -> JsonInput<'_> {
    if arg == "-" {
        JsonInput::Stdin
    } else {
        JsonInput::File(Path::new(arg))
    }
}

pub fn stage_main(args: StageArgs) -> u8 {
    let out = run_outcome("stage", || {
        stage_inner(
            cli_json_input(&args.request_from),
            Path::new(&args.state_dir),
            &SystemClock,
            &OsEntropy,
        )
    });
    emit_cli(out, args.json)
}

pub fn grant_main(args: GrantArgs) -> u8 {
    let out = run_outcome("grant", || {
        if args.request_from == "-" {
            return Err(Fail::Model(
                "grant cannot read --request-from '-' because stdin carries interactive approval"
                    .into(),
            ));
        }
        let mut prompt = TerminalApproval;
        Ok(grant_with(
            &args.stage_id,
            Path::new(&args.request_from),
            Path::new(&args.state_dir),
            &SystemClock,
            &OsEntropy,
            &mut prompt,
        ))
    });
    emit_cli(out, args.json)
}

pub fn fence_main(args: FenceArgs) -> u8 {
    let out = run_outcome("fence", || {
        fence_inner(
            &args.stage_id,
            cli_json_input(&args.request_from),
            Path::new(&args.state_dir),
            &SystemClock,
            &OsEntropy,
        )
    });
    emit_cli(out, args.json)
}

pub fn settle_main(args: SettleArgs) -> u8 {
    let out = run_outcome("settle", || {
        settle_inner(
            &args.attempt_id,
            cli_json_input(&args.evidence_from),
            Path::new(&args.state_dir),
            &SystemClock,
        )
    });
    emit_cli(out, args.json)
}

pub fn recover_main(args: RecoverArgs) -> u8 {
    let out = recover_with(Path::new(&args.state_dir));
    emit_cli(out, args.json)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::arm_fault;
    use std::cell::Cell;
    use std::io::Cursor;
    use std::time::Duration;

    struct TestClock(Cell<i64>);
    impl Clock for TestClock {
        fn now_utc(&self) -> Result<i64, Fail> {
            Ok(self.0.get())
        }
    }

    struct ErrClock;
    impl Clock for ErrClock {
        fn now_utc(&self) -> Result<i64, Fail> {
            Err(Fail::Os("clock failure".into()))
        }
    }

    struct ConstEntropy(&'static str);
    impl Entropy for ConstEntropy {
        fn random_id_hex(&self) -> Result<String, Fail> {
            Ok(self.0.into())
        }
    }

    struct ErrEntropy;
    impl Entropy for ErrEntropy {
        fn random_id_hex(&self) -> Result<String, Fail> {
            Err(Fail::Os("entropy offline".into()))
        }
    }

    struct FixedPrompt(Result<bool, Fail>);
    impl ApprovalPrompt for FixedPrompt {
        fn confirm(&mut self, _summary: &str, _expected_phrase: &str) -> Result<bool, Fail> {
            self.0.clone()
        }
    }

    struct BrokenWriter;
    impl io::Write for BrokenWriter {
        fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
            Err(io::Error::new(io::ErrorKind::BrokenPipe, "broken"))
        }
        fn flush(&mut self) -> io::Result<()> {
            Err(io::Error::new(io::ErrorKind::BrokenPipe, "broken"))
        }
    }

    struct ErrRead;
    impl io::Read for ErrRead {
        fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("read err"))
        }
    }

    fn sample_policy() -> HostExecutionPolicy {
        HostExecutionPolicy {
            bound_entity: "sample-client".into(),
            lock_closed: false,
            lock_date: None,
            require_draft_status: false,
        }
    }

    fn init_state_with_sample_policy(dir: &Path) {
        init_private_state_dir(dir).unwrap();
        write_host_policy_file(dir, &sample_policy()).unwrap();
    }

    fn write_sample_req(dir: &Path, name: &str) -> PathBuf {
        let p = dir.join(name);
        std::fs::write(
            &p,
            r#"{
  "schema_version": 1,
  "operation": {
    "system": "tax-bridge",
    "tool": "submit_bas",
    "tenant": "t-sample",
    "environment": "test",
    "target_key": {"entity": "sample-client", "account": "acc-42"}
  },
  "desired": {
    "action": "submit",
    "mutation": {"entity": "sample-client", "amount": "100.00", "status": "DRAFT"},
    "expected_postcondition": {"rev": 2}
  },
  "facts": {"total": "100.00"},
  "preconditions": {"target_version": 1, "constraints": {}}
}"#,
        )
        .unwrap();
        p
    }

    fn sign_record(mut fields: Vec<(String, Json)>, prev_hash: &str, seq: u64) -> String {
        fields.push(("schema_version".into(), Json::Int(1.into())));
        fields.push(("sequence".into(), Json::Int(seq.into())));
        fields.push(("prev_hash".into(), Json::str_obj(prev_hash)));
        let canon = canonical_json(&Json::Object(fields.clone())).unwrap();
        let rec_hash = domain_sha256(DOMAIN_JOURNAL_RECORD, canon.as_bytes());
        fields.push(("record_hash".into(), Json::str_obj(&rec_hash)));
        canonical_json(&Json::Object(fields)).unwrap()
    }

    #[test]
    fn unit_time_entropy_terminal_and_validation_helpers_cover_all_branches() {
        assert!(epoch_seconds(SystemTime::now()).is_ok());
        assert!(epoch_seconds(UNIX_EPOCH - Duration::from_secs(1)).is_err());
        assert!(
            entropy_err(getrandom::Error::UNEXPECTED)
                .to_string()
                .contains("OS randomness failed")
        );
        assert!(is_valid_hex_id(&OsEntropy.random_id_hex().unwrap()));
        assert!(escape_terminal("a\x01\u{85}z").contains("\\u{1}\\u{85}"));
        assert_eq!(escape_terminal("a\u{202e}b"), "a\\u{202e}b");
        assert_eq!(
            escape_terminal("é\u{200b}\u{2028}\u{2029}z"),
            "é\\u{200b}\\u{2028}\\u{2029}z"
        );

        let mut out_buf = Vec::new();
        assert!(
            confirm_tty_or_with(
                false,
                Cursor::new(b"APPROVE 12345678\n".as_slice()),
                &mut out_buf,
                "sum",
                "APPROVE 12345678"
            )
            .is_err()
        );
        assert!(
            confirm_tty_or_with(
                true,
                Cursor::new(b"APPROVE 12345678\n".as_slice()),
                &mut out_buf,
                "sum",
                "APPROVE 12345678",
            )
            .unwrap()
        );
        assert!(
            !confirm_tty_or_with(
                true,
                Cursor::new(b"wrong\n".as_slice()),
                &mut out_buf,
                "sum",
                "APPROVE 12345678",
            )
            .unwrap()
        );
        assert!(
            !confirm_tty_or_with(
                true,
                Cursor::new(vec![b'A'; 300]),
                &mut out_buf,
                "sum",
                "APPROVE 12345678",
            )
            .unwrap()
        );
        assert!(
            !confirm_tty_or_with(
                true,
                Cursor::new([0xff_u8, b'\n'].as_slice()),
                &mut out_buf,
                "sum",
                "APPROVE 12345678",
            )
            .unwrap()
        );
        assert!(io::Write::flush(&mut BrokenWriter).is_err());
        assert!(io_err::<()>(Err(io::Error::other("x")), "op", Path::new("p")).is_err());
        assert!(
            confirm_tty_or_with(true, Cursor::new(b"".as_slice()), BrokenWriter, "s", "p").is_err()
        );
        assert!(
            confirm_tty_or_with(true, io::BufReader::new(ErrRead), &mut out_buf, "s", "p").is_err()
        );
        assert!(TerminalApproval.confirm("s", "APPROVE 12345678").is_err() || cfg!(windows));

        // Direct schema validation branches.
        let mut deep = Json::Int(1.into());
        for _ in 0..=MAX_JSON_DEPTH {
            deep = Json::Array(vec![deep]);
        }
        assert!(canonical_json(&deep).is_err());
        assert!(canonical_json(&Json::Float(1.5)).is_err());
        let big = format!("1{}", "0".repeat(MAX_INT_DIGITS));
        assert!(canonical_json(&Json::Int(big.parse().unwrap())).is_err());
        assert_eq!(
            canonical_json(&Json::Str("a\"\\\x08\x0c\n\r\t\x01".into())).unwrap(),
            "\"a\\\"\\\\\\b\\f\\n\\r\\t\\u0001\""
        );
        assert!(canonical_json(&Json::Null).is_ok());

        assert!(as_obj(&Json::Null, "x").is_err());
        assert!(check_closed_keys(&[], &["req"], &[], "x").is_err());
        assert!(non_empty_ident(&Json::Int(1.into()), 10, "x").is_err());
        assert!(non_empty_ident(&Json::str_obj(" "), 10, "x").is_err());
        assert!(require_schema_v1(&Json::Int(2.into()), "x").is_err());
        assert!(require_hex_field(&Json::Int(1.into()), "x").is_err());
        assert!(require_hex_field(&Json::str_obj("short"), "x").is_err());
        assert!(require_i64(&Json::str_obj("x"), "x").is_err());
        assert!(require_u64(&Json::str_obj("x"), "x").is_err());
        assert!(validate_non_null_value(&Json::Null, "x").is_err());
        assert!(validate_non_null_value(&Json::str_obj(" "), "x").is_err());

        let dir = tempfile::tempdir().unwrap();
        assert!(ensure_abs_path(Path::new("rel"), Path::new("rel")).is_err());
        assert!(preflight_regular_file(dir.path(), "req").is_err());
        assert!(check_single_link(2, "req").is_err());
        assert_ne!(
            canonical_json(&Json::Str("caf\u{00e9}".into())).unwrap(),
            canonical_json(&Json::Str("cafe\u{0301}".into())).unwrap()
        );
        assert_eq!(
            canonical_json(&Json::Object(vec![
                ("\u{10000}".into(), Json::Int(1.into())),
                ("\u{E000}".into(), Json::Int(2.into())),
            ]))
            .unwrap(),
            "{\"\u{E000}\":2,\"\u{10000}\":1}"
        );
        assert!(read_strict_json_input(JsonInput::File(dir.path()), "req").is_err());
        assert!(resolve_abs_no_parent_dot(Path::new("")).is_err());
        assert!(resolve_abs_no_parent_dot(Path::new("../bad")).is_err());
        assert!(resolve_abs_no_parent_dot(Path::new("./rel")).is_ok());
        arm_fault("control_cwd");
        assert!(resolve_abs_no_parent_dot(Path::new("rel")).is_err());

        let req_p = write_sample_req(dir.path(), "req.json");
        let base_req = std::fs::read_to_string(&req_p).unwrap();
        let str_tk = pyjson::loads(&base_req.replace(
            r#"{"entity": "sample-client", "account": "acc-42"}"#,
            r#""acc-42""#,
        ))
        .unwrap();
        assert!(parse_request(&str_tk).is_ok());
        let bad_tk = pyjson::loads(
            &base_req.replace(r#"{"entity": "sample-client", "account": "acc-42"}"#, "5"),
        )
        .unwrap();
        assert!(parse_request(&bad_tk).is_err());
        let bad_tv = pyjson::loads(
            &base_req.replace(r#""target_version": 1"#, r#""target_version": false"#),
        )
        .unwrap();
        assert!(parse_request(&bad_tv).is_err());
    }

    #[test]
    fn fault_injection_evidence_errors_and_control_branches_fail_closed() {
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("st");
        init_state_with_sample_policy(&state);
        let req = write_sample_req(dir.path(), "req.json");
        let clk = TestClock(Cell::new(500));
        let ent = ConstEntropy("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");

        for fault_name in ["control_entropy", "control_read", "control_stage_sync"] {
            arm_fault(fault_name);
            assert_eq!(
                stage_with(&req, &state, &clk, &OsEntropy).code,
                EXIT_INVALID
            );
        }

        let state2 = dir.path().join("st2");
        init_state_with_sample_policy(&state2);
        for fault_name in ["control_lock", "control_journal_sync"] {
            arm_fault(fault_name);
            assert_eq!(stage_with(&req, &state2, &clk, &ent).code, EXIT_INVALID);
        }

        // Missing host-policy.json in state_dir fails closed (EXIT_INVALID).
        let state_no_pol = dir.path().join("st_no_pol");
        init_private_state_dir(&state_no_pol).unwrap();
        assert_eq!(
            stage_with(&req, &state_no_pol, &clk, &ent).code,
            EXIT_INVALID
        );

        // Non-regular file & oversized file rejected.
        assert_eq!(
            stage_with(dir.path(), &state2, &clk, &ent).code,
            EXIT_INVALID
        );
        let huge = dir.path().join("huge.json");
        std::fs::write(&huge, vec![b' '; (MAX_INPUT_BYTES + 16) as usize]).unwrap();
        assert_eq!(stage_with(&huge, &state2, &clk, &ent).code, EXIT_INVALID);

        // Error clock / entropy / ID checks.
        assert_eq!(
            stage_with(&req, &state2, &ErrClock, &OsEntropy).code,
            EXIT_INVALID
        );
        assert_eq!(
            stage_with(&req, &state2, &clk, &ErrEntropy).code,
            EXIT_INVALID
        );
        assert_eq!(
            stage_with(&req, &state2, &clk, &ConstEntropy("bad")).code,
            EXIT_INVALID
        );
        assert_eq!(
            grant_with(
                "bad",
                &req,
                &state2,
                &clk,
                &OsEntropy,
                &mut FixedPrompt(Ok(true))
            )
            .code,
            EXIT_INVALID
        );
        assert_eq!(
            fence_with("bad", &req, &state2, &clk, &OsEntropy).code,
            EXIT_INVALID
        );
        assert_eq!(settle_with("bad", &req, &state2, &clk).code, EXIT_INVALID);

        // Evidence validation edge cases.
        let aid = "1".repeat(64);
        let h_post = "2".repeat(64);
        let check_ev = |json_str: &str| {
            let v = pyjson::loads(json_str).unwrap();
            parse_evidence(&v, &aid, &h_post)
        };
        assert!(
            check_ev(&format!(
                r#"{{"schema_version":1,"attempt_id":"{aid}","status":"PENDING"}}"#
            ))
            .is_err()
        );
        assert!(check_ev(&format!(r#"{{"schema_version":1,"attempt_id":"{aid}","status":"SUCCEEDED","read_back_verified":"yes"}}"#)).is_err());
        let wrong = "9".repeat(64);
        assert!(matches!(
            check_ev(&format!(
                r#"{{"schema_version":1,"attempt_id":"{wrong}","status":"SUCCEEDED","read_back_verified":true,"observed_postcondition":1}}"#
            )),
            Ok(EvidenceOutcome::Blocked(_))
        ));
        assert!(matches!(
            check_ev(&format!(
                r#"{{"schema_version":1,"attempt_id":"{aid}","status":"SUCCEEDED","read_back_verified":false,"observed_postcondition":1}}"#
            )),
            Ok(EvidenceOutcome::Blocked(_))
        ));
        assert!(matches!(
            check_ev(&format!(
                r#"{{"schema_version":1,"attempt_id":"{aid}","status":"SUCCEEDED","read_back_verified":true}}"#
            )),
            Ok(EvidenceOutcome::Blocked(_))
        ));
        assert!(matches!(
            check_ev(&format!(
                r#"{{"schema_version":1,"attempt_id":"{aid}","status":"FAILED","non_application_confirmed":false,"error_code":"E"}}"#
            )),
            Ok(EvidenceOutcome::Blocked(_))
        ));
        assert!(matches!(
            check_ev(&format!(
                r#"{{"schema_version":1,"attempt_id":"{aid}","status":"OUTCOME_UNKNOWN","read_back_verified":true}}"#
            )),
            Ok(EvidenceOutcome::Blocked(_))
        ));
    }

    #[test]
    fn lifecycle_blockers_and_journal_corruption_cases_fail_closed() {
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("st");
        init_state_with_sample_policy(&state);
        let req = write_sample_req(dir.path(), "req.json");
        let clk = TestClock(Cell::new(1000));
        let ent = ConstEntropy("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
        let out = stage_with(&req, &state, &clk, &ent);
        assert_eq!(out.code, EXIT_PENDING);

        let sid = out
            .payload
            .get("stage_id")
            .unwrap()
            .as_str()
            .unwrap()
            .to_string();
        let req2 = dir.path().join("req2.json");
        std::fs::write(
            &req2,
            std::fs::read_to_string(&req)
                .unwrap()
                .replace("\"rev\": 2", "\"rev\": 3"),
        )
        .unwrap();
        let mut ok_p = FixedPrompt(Ok(true));
        assert_eq!(
            grant_with(&sid, &req2, &state, &clk, &OsEntropy, &mut ok_p).code,
            EXIT_BLOCKED
        );
        let mut err_p = FixedPrompt(Err(Fail::Harness("no tty".into())));
        assert_eq!(
            grant_with(&sid, &req, &state, &clk, &OsEntropy, &mut err_p).code,
            EXIT_INVALID
        );
        let missing = "c".repeat(64);
        assert_eq!(
            grant_with(&missing, &req, &state, &clk, &OsEntropy, &mut ok_p).code,
            EXIT_INVALID
        );
        assert_eq!(
            fence_with(&missing, &req, &state, &clk, &OsEntropy).code,
            EXIT_INVALID
        );

        // Stage expired before grant -> EXIT_BLOCKED + persists clock.
        clk.0.set(1000 + STAGE_TTL_SECS);
        assert_eq!(
            grant_with(&sid, &req, &state, &clk, &OsEntropy, &mut ok_p).code,
            EXIT_BLOCKED
        );

        // New stage at 5000, grant, fence, then test replay on grant_with(consumed) and settle transitions.
        clk.0.set(5000);
        let ent2 = ConstEntropy("dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd");
        let s2 = stage_with(&req, &state, &clk, &ent2);
        let sid2 = s2
            .payload
            .get("stage_id")
            .unwrap()
            .as_str()
            .unwrap()
            .to_string();
        assert_eq!(
            grant_with(&sid2, &req, &state, &clk, &OsEntropy, &mut ok_p).code,
            EXIT_OK
        );
        let fenced = fence_with(&sid2, &req, &state, &clk, &OsEntropy);
        assert_eq!(fenced.code, EXIT_OK);
        let aid = fenced
            .payload
            .get("attempt_id")
            .unwrap()
            .as_str()
            .unwrap()
            .to_string();
        assert_eq!(
            grant_with(&sid2, &req, &state, &clk, &OsEntropy, &mut ok_p).code,
            EXIT_BLOCKED
        );

        // Unknown -> Unknown blocked; Failed settles -> recover exits EXIT_BLOCKED (1).
        let ev_unk = dir.path().join("unk.json");
        std::fs::write(
            &ev_unk,
            format!(r#"{{"schema_version":1,"attempt_id":"{aid}","status":"OUTCOME_UNKNOWN"}}"#),
        )
        .unwrap();
        assert_eq!(settle_with(&aid, &ev_unk, &state, &clk).code, EXIT_PENDING);
        assert_eq!(settle_with(&aid, &ev_unk, &state, &clk).code, EXIT_BLOCKED);

        let ev_fail = dir.path().join("fail.json");
        std::fs::write(&ev_fail, format!(r#"{{"schema_version":1,"attempt_id":"{aid}","status":"FAILED","non_application_confirmed":true,"error_code":"ERR"}}"#)).unwrap();
        assert_eq!(settle_with(&aid, &ev_fail, &state, &clk).code, EXIT_BLOCKED);
        assert_eq!(recover_with(&state).code, EXIT_BLOCKED);

        // Stage file tampered -> grant fails with EXIT_INVALID.
        let s3 = stage_with(
            &req,
            &state,
            &clk,
            &ConstEntropy("eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee"),
        );
        let sid3 = s3
            .payload
            .get("stage_id")
            .unwrap()
            .as_str()
            .unwrap()
            .to_string();
        let stage_path = state.join("stages").join(format!("{sid3}.json"));
        let orig = std::fs::read_to_string(&stage_path).unwrap();
        std::fs::write(&stage_path, orig.replace("5000", "5001")).unwrap();
        assert_eq!(
            grant_with(&sid3, &req, &state, &clk, &OsEntropy, &mut ok_p).code,
            EXIT_INVALID
        );
        std::fs::write(&stage_path, orig).unwrap();

        // Direct journal corruption branches.
        let z = "0".repeat(64);
        assert!(parse_journal_text("{\"a\":1}\r\n").is_err());
        assert!(OutboxStatus::from_str("BAD").is_err());
        let bad_seq = sign_record(
            vec![
                ("kind".into(), Json::str_obj("CLOCK")),
                ("timestamp".into(), Json::Int(1.into())),
            ],
            &z,
            2,
        );
        assert!(parse_journal_text(&format!("{bad_seq}\n")).is_err());
        let bad_prev = sign_record(
            vec![
                ("kind".into(), Json::str_obj("CLOCK")),
                ("timestamp".into(), Json::Int(1.into())),
            ],
            &"1".repeat(64),
            1,
        );
        assert!(parse_journal_text(&format!("{bad_prev}\n")).is_err());
        let bad_kind = sign_record(
            vec![
                ("kind".into(), Json::str_obj("WEIRD")),
                ("timestamp".into(), Json::Int(1.into())),
            ],
            &z,
            1,
        );
        assert!(parse_journal_text(&format!("{bad_kind}\n")).is_err());
        let bad_grant = sign_record(
            vec![
                ("kind".into(), Json::str_obj("GRANTED")),
                ("timestamp".into(), Json::Int(1.into())),
                ("grant_id".into(), Json::str_obj(&"a".repeat(64))),
                ("stage_id".into(), Json::str_obj(&"b".repeat(64))),
                ("operation_hash".into(), Json::str_obj(&"c".repeat(64))),
                ("stage_hash".into(), Json::str_obj(&"d".repeat(64))),
                ("policy_hash".into(), Json::str_obj(&"e".repeat(64))),
                ("issued_at".into(), Json::Int(20.into())),
                ("expires_at".into(), Json::Int(10.into())),
            ],
            &z,
            1,
        );
        assert!(parse_journal_text(&format!("{bad_grant}\n")).is_err());
        let bad_outbox = sign_record(
            vec![
                ("kind".into(), Json::str_obj("OUTBOX")),
                ("attempt_id".into(), Json::str_obj(&"a".repeat(64))),
                ("stage_id".into(), Json::str_obj(&"b".repeat(64))),
                ("grant_id".into(), Json::str_obj(&"c".repeat(64))),
                ("operation_hash".into(), Json::str_obj(&"d".repeat(64))),
                ("stage_hash".into(), Json::str_obj(&"e".repeat(64))),
                ("policy_hash".into(), Json::str_obj(&"f".repeat(64))),
                ("timestamp".into(), Json::Int(1.into())),
                ("status".into(), Json::str_obj("SUCCEEDED")),
                ("evidence_hash".into(), Json::Null),
                ("error_code".into(), Json::Null),
            ],
            &z,
            1,
        );
        assert!(parse_journal_text(&format!("{bad_outbox}\n")).is_err());
        let dup_stage_1 = sign_record(
            vec![
                ("kind".into(), Json::str_obj("STAGED")),
                ("timestamp".into(), Json::Int(1.into())),
                ("stage_id".into(), Json::str_obj(&"a".repeat(64))),
                ("operation_hash".into(), Json::str_obj(&"b".repeat(64))),
                ("stage_hash".into(), Json::str_obj(&"c".repeat(64))),
                ("policy_hash".into(), Json::str_obj(&"e".repeat(64))),
                ("postcondition_hash".into(), Json::str_obj(&"d".repeat(64))),
                ("issued_at".into(), Json::Int(1.into())),
                ("expires_at".into(), Json::Int(10.into())),
            ],
            &z,
            1,
        );
        let h1 = pyjson::loads(&dup_stage_1)
            .unwrap()
            .get("record_hash")
            .unwrap()
            .as_str()
            .unwrap()
            .to_string();
        let dup_stage_2 = sign_record(
            vec![
                ("kind".into(), Json::str_obj("STAGED")),
                ("timestamp".into(), Json::Int(2.into())),
                ("stage_id".into(), Json::str_obj(&"a".repeat(64))),
                ("operation_hash".into(), Json::str_obj(&"b".repeat(64))),
                ("stage_hash".into(), Json::str_obj(&"c".repeat(64))),
                ("policy_hash".into(), Json::str_obj(&"e".repeat(64))),
                ("postcondition_hash".into(), Json::str_obj(&"d".repeat(64))),
                ("issued_at".into(), Json::Int(2.into())),
                ("expires_at".into(), Json::Int(10.into())),
            ],
            &h1,
            2,
        );
        assert!(parse_journal_text(&format!("{dup_stage_1}\n{dup_stage_2}\n")).is_err());

        // Corrupt checksum on real journal -> recover returns EXIT_INVALID.
        let jpath = state.join("journal.jsonl");
        let jtxt = std::fs::read_to_string(&jpath).unwrap();
        assert!(!jtxt.contains("submit_bas"));
        std::fs::write(
            &jpath,
            jtxt.replacen("\"issued_at\":5000", "\"issued_at\":5001", 1),
        )
        .unwrap();
        assert_eq!(recover_with(&state).code, EXIT_INVALID);

        // Synthetic cross-stage grant reuse, grant digest mismatch, missing STAGED on settle & noop clock persist.
        let state_syn = dir.path().join("st_syn");
        init_state_with_sample_policy(&state_syn);
        let sid_a = "1".repeat(64);
        let sid_b = "2".repeat(64);
        let gid_shared = "3".repeat(64);
        let gid_bad = "6".repeat(64);
        let aid_a = "4".repeat(64);
        let aid_orphan = "5".repeat(64);
        let h_op = "a".repeat(64);
        let h_req = "b".repeat(64);
        let h_pol = compute_policy_hash(&sample_policy()).unwrap();
        let h_pol_bad = "f".repeat(64);
        let h_post = "c".repeat(64);
        let req_real = pyjson::loads(&std::fs::read_to_string(&req).unwrap()).unwrap();
        let pr = parse_request(&req_real).unwrap();

        let write_stage = |sid: &str, ts: i64| {
            let st_p = state_syn.join("stages").join(format!("{sid}.json"));
            let obj = Json::Object(vec![
                ("schema_version".into(), Json::Int(1.into())),
                ("stage_id".into(), Json::str_obj(sid)),
                ("operation_hash".into(), Json::str_obj(&pr.operation_hash)),
                ("stage_hash".into(), Json::str_obj(&pr.stage_hash)),
                ("policy_hash".into(), Json::str_obj(&h_pol)),
                ("issued_at".into(), Json::Int(ts.into())),
                ("expires_at".into(), Json::Int((ts + STAGE_TTL_SECS).into())),
            ]);
            create_stage_file(
                &st_p,
                format!("{}\n", canonical_json(&obj).unwrap()).as_bytes(),
            )
            .unwrap();
        };
        write_stage(&sid_a, 100);
        write_stage(&sid_b, 101);

        let l1 = sign_record(
            vec![
                ("kind".into(), Json::str_obj("STAGED")),
                ("timestamp".into(), Json::Int(100.into())),
                ("stage_id".into(), Json::str_obj(&sid_a)),
                ("operation_hash".into(), Json::str_obj(&pr.operation_hash)),
                ("stage_hash".into(), Json::str_obj(&pr.stage_hash)),
                ("policy_hash".into(), Json::str_obj(&h_pol)),
                (
                    "postcondition_hash".into(),
                    Json::str_obj(&pr.postcondition_hash),
                ),
                ("issued_at".into(), Json::Int(100.into())),
                ("expires_at".into(), Json::Int(1900.into())),
            ],
            &z,
            1,
        );
        let h_l1 = pyjson::loads(&l1)
            .unwrap()
            .get("record_hash")
            .unwrap()
            .as_str()
            .unwrap()
            .to_string();
        let l2 = sign_record(
            vec![
                ("kind".into(), Json::str_obj("STAGED")),
                ("timestamp".into(), Json::Int(101.into())),
                ("stage_id".into(), Json::str_obj(&sid_b)),
                ("operation_hash".into(), Json::str_obj(&pr.operation_hash)),
                ("stage_hash".into(), Json::str_obj(&pr.stage_hash)),
                ("policy_hash".into(), Json::str_obj(&h_pol)),
                (
                    "postcondition_hash".into(),
                    Json::str_obj(&pr.postcondition_hash),
                ),
                ("issued_at".into(), Json::Int(101.into())),
                ("expires_at".into(), Json::Int(1901.into())),
            ],
            &h_l1,
            2,
        );
        let h_l2 = pyjson::loads(&l2)
            .unwrap()
            .get("record_hash")
            .unwrap()
            .as_str()
            .unwrap()
            .to_string();
        let hash_of = |rec: &str| {
            pyjson::loads(rec)
                .unwrap()
                .get("record_hash")
                .unwrap()
                .as_str()
                .unwrap()
                .to_string()
        };
        let mk_grant = |seq: u64,
                        prev: &str,
                        ts: i64,
                        gid: &str,
                        sid: &str,
                        op: &str,
                        st: &str,
                        pol_h: &str,
                        iat: i64,
                        exp: i64| {
            sign_record(
                vec![
                    ("kind".into(), Json::str_obj("GRANTED")),
                    ("timestamp".into(), Json::Int(ts.into())),
                    ("grant_id".into(), Json::str_obj(gid)),
                    ("stage_id".into(), Json::str_obj(sid)),
                    ("operation_hash".into(), Json::str_obj(op)),
                    ("stage_hash".into(), Json::str_obj(st)),
                    ("policy_hash".into(), Json::str_obj(pol_h)),
                    ("issued_at".into(), Json::Int(iat.into())),
                    ("expires_at".into(), Json::Int(exp.into())),
                ],
                prev,
                seq,
            )
        };
        let mk_outbox = |seq: u64,
                         prev: &str,
                         ts: i64,
                         aid: &str,
                         sid: &str,
                         gid: &str,
                         op: &str,
                         st: &str,
                         pol_h: &str,
                         status: &str,
                         ev: Option<&str>,
                         err: Option<&str>| {
            sign_record(
                vec![
                    ("kind".into(), Json::str_obj("OUTBOX")),
                    ("attempt_id".into(), Json::str_obj(aid)),
                    ("stage_id".into(), Json::str_obj(sid)),
                    ("grant_id".into(), Json::str_obj(gid)),
                    ("operation_hash".into(), Json::str_obj(op)),
                    ("stage_hash".into(), Json::str_obj(st)),
                    ("policy_hash".into(), Json::str_obj(pol_h)),
                    ("timestamp".into(), Json::Int(ts.into())),
                    ("status".into(), Json::str_obj(status)),
                    ("evidence_hash".into(), ev.map_or(Json::Null, Json::str_obj)),
                    ("error_code".into(), err.map_or(Json::Null, Json::str_obj)),
                ],
                prev,
                seq,
            )
        };
        let l3 = mk_grant(
            3, &h_l2, 102, &gid_bad, &sid_a, &h_op, &h_req, &h_pol, 102, 702,
        );
        let syn_j = state_syn.join("journal.jsonl");
        std::fs::write(&syn_j, format!("{l1}\n{l2}\n{l3}\n")).unwrap();

        let syn_clk = TestClock(Cell::new(105));
        // sid_a has digest-mismatched GRANTED -> rejected on replay (EXIT_INVALID).
        assert_eq!(
            fence_with(&sid_a, &req, &state_syn, &syn_clk, &OsEntropy).code,
            EXIT_INVALID
        );

        let g_a1 = mk_grant(
            3,
            &h_l2,
            102,
            &gid_shared,
            &sid_a,
            &pr.operation_hash,
            &pr.stage_hash,
            &h_pol,
            102,
            702,
        );
        let h_ga1 = hash_of(&g_a1);
        std::fs::write(&syn_j, format!("{l1}\n{l2}\n{g_a1}\n")).unwrap();
        let (_abs, mut jf, mut js) = open_locked_journal(&state_syn, false).unwrap();
        assert!(persist_clock_if_newer(&mut jf, &mut js, 102).is_ok());
        drop(jf);

        // Journal replay invariants:
        // STAGED with issued_at > expires_at, issued_at != record_ts, or expires_at > issued_at + STAGE_TTL_SECS is rejected.
        let mk_stage = |ts: i64, iat: i64, exp: i64| {
            sign_record(
                vec![
                    ("kind".into(), Json::str_obj("STAGED")),
                    ("timestamp".into(), Json::Int(ts.into())),
                    ("stage_id".into(), Json::str_obj(&sid_a)),
                    ("operation_hash".into(), Json::str_obj(&pr.operation_hash)),
                    ("stage_hash".into(), Json::str_obj(&pr.stage_hash)),
                    ("policy_hash".into(), Json::str_obj(&h_pol)),
                    (
                        "postcondition_hash".into(),
                        Json::str_obj(&pr.postcondition_hash),
                    ),
                    ("issued_at".into(), Json::Int(iat.into())),
                    ("expires_at".into(), Json::Int(exp.into())),
                ],
                &z,
                1,
            )
        };
        for bad_st in [
            mk_stage(20, 20, 10),
            mk_stage(10, 11, 100),
            mk_stage(10, 9, 100),
            mk_stage(100, 100, 100 + STAGE_TTL_SECS + 1),
        ] {
            assert!(parse_journal_text(&format!("{bad_st}\n")).is_err());
        }

        // GRANTED referencing nonexistent stage, invalid window/TTL, timestamp mismatch, or mismatched digests is rejected.
        let orphan_grant = mk_grant(
            3,
            &h_l2,
            102,
            &gid_shared,
            &"9".repeat(64),
            &pr.operation_hash,
            &pr.stage_hash,
            &h_pol,
            102,
            702,
        );
        let bad_grant_times = mk_grant(
            3,
            &h_l2,
            800,
            &gid_shared,
            &sid_a,
            &pr.operation_hash,
            &pr.stage_hash,
            &h_pol,
            800,
            702,
        );
        let grant_iat_gt_ts = mk_grant(
            3,
            &h_l2,
            102,
            &gid_shared,
            &sid_a,
            &pr.operation_hash,
            &pr.stage_hash,
            &h_pol,
            103,
            703,
        );
        let grant_iat_lt_ts = mk_grant(
            3,
            &h_l2,
            102,
            &gid_shared,
            &sid_a,
            &pr.operation_hash,
            &pr.stage_hash,
            &h_pol,
            101,
            701,
        );
        let grant_over_ttl = mk_grant(
            3,
            &h_l2,
            102,
            &gid_shared,
            &sid_a,
            &pr.operation_hash,
            &pr.stage_hash,
            &h_pol,
            102,
            102 + GRANT_TTL_SECS + 1,
        );
        let grant_escape_ttl = mk_grant(
            3,
            &h_l2,
            1500,
            &gid_shared,
            &sid_a,
            &pr.operation_hash,
            &pr.stage_hash,
            &h_pol,
            1500,
            1901,
        );
        let grant_at_stage_exp = mk_grant(
            3,
            &h_l2,
            1900,
            &gid_shared,
            &sid_a,
            &pr.operation_hash,
            &pr.stage_hash,
            &h_pol,
            1900,
            1900,
        );
        let grant_bad_op = mk_grant(
            3,
            &h_l2,
            102,
            &gid_shared,
            &sid_a,
            &h_op,
            &pr.stage_hash,
            &h_pol,
            102,
            702,
        );
        let grant_bad_st = mk_grant(
            3,
            &h_l2,
            102,
            &gid_shared,
            &sid_a,
            &pr.operation_hash,
            &h_req,
            &h_pol,
            102,
            702,
        );
        let grant_bad_pol = mk_grant(
            3,
            &h_l2,
            102,
            &gid_shared,
            &sid_a,
            &pr.operation_hash,
            &pr.stage_hash,
            &h_pol_bad,
            102,
            702,
        );
        for bad in [
            &orphan_grant,
            &bad_grant_times,
            &grant_iat_gt_ts,
            &grant_iat_lt_ts,
            &grant_over_ttl,
            &grant_escape_ttl,
            &grant_at_stage_exp,
            &grant_bad_op,
            &grant_bad_st,
            &grant_bad_pol,
        ] {
            assert!(parse_journal_text(&format!("{l1}\n{l2}\n{bad}\n")).is_err());
        }

        // Duplicate grant_id across GRANTED records is rejected on replay.
        let g_dup = mk_grant(
            4,
            &h_ga1,
            103,
            &gid_shared,
            &sid_b,
            &pr.operation_hash,
            &pr.stage_hash,
            &h_pol,
            103,
            703,
        );
        assert!(parse_journal_text(&format!("{l1}\n{l2}\n{g_a1}\n{g_dup}\n")).is_err());

        // OUTBOX referencing unknown grant_id, wrong stage, mismatched digests, expired grant, extra metadata, or invalid transition is rejected.
        let o_unknown_grant = mk_outbox(
            4,
            &h_ga1,
            103,
            &aid_a,
            &sid_a,
            &gid_bad,
            &pr.operation_hash,
            &pr.stage_hash,
            &h_pol,
            "PENDING",
            None,
            None,
        );
        let o_wrong_stage = mk_outbox(
            4,
            &h_ga1,
            103,
            &aid_a,
            &sid_b,
            &gid_shared,
            &pr.operation_hash,
            &pr.stage_hash,
            &h_pol,
            "PENDING",
            None,
            None,
        );
        let o_pending_bad_op = mk_outbox(
            4,
            &h_ga1,
            103,
            &aid_a,
            &sid_a,
            &gid_shared,
            &h_op,
            &pr.stage_hash,
            &h_pol,
            "PENDING",
            None,
            None,
        );
        let o_pending_bad_st = mk_outbox(
            4,
            &h_ga1,
            103,
            &aid_a,
            &sid_a,
            &gid_shared,
            &pr.operation_hash,
            &h_req,
            &h_pol,
            "PENDING",
            None,
            None,
        );
        let o_pending_bad_pol = mk_outbox(
            4,
            &h_ga1,
            103,
            &aid_a,
            &sid_a,
            &gid_shared,
            &pr.operation_hash,
            &pr.stage_hash,
            &h_pol_bad,
            "PENDING",
            None,
            None,
        );
        let o_pending_expired = mk_outbox(
            4,
            &h_ga1,
            702,
            &aid_a,
            &sid_a,
            &gid_shared,
            &pr.operation_hash,
            &pr.stage_hash,
            &h_pol,
            "PENDING",
            None,
            None,
        );
        let o_pending_extra = mk_outbox(
            4,
            &h_ga1,
            103,
            &aid_a,
            &sid_a,
            &gid_shared,
            &pr.operation_hash,
            &pr.stage_hash,
            &h_pol,
            "PENDING",
            Some(&h_post),
            None,
        );
        let o_no_pending = mk_outbox(
            4,
            &h_ga1,
            103,
            &aid_orphan,
            &sid_a,
            &gid_shared,
            &pr.operation_hash,
            &pr.stage_hash,
            &h_pol,
            "SUCCEEDED",
            Some(&h_post),
            None,
        );
        for bad in [
            &o_unknown_grant,
            &o_wrong_stage,
            &o_pending_bad_op,
            &o_pending_bad_st,
            &o_pending_bad_pol,
            &o_pending_expired,
            &o_pending_extra,
            &o_no_pending,
        ] {
            assert!(parse_journal_text(&format!("{l1}\n{l2}\n{g_a1}\n{bad}\n")).is_err());
        }

        // Valid grants (g_a1, g_a2 on sid_a; g_b1 on sid_b) followed by consumption of sid_a + sid_b.
        let gid_b = "7".repeat(64);
        let aid_b = "8".repeat(64);
        let g_a2 = mk_grant(
            4,
            &h_ga1,
            103,
            &gid_bad,
            &sid_a,
            &pr.operation_hash,
            &pr.stage_hash,
            &h_pol,
            103,
            703,
        );
        let h_ga2 = hash_of(&g_a2);
        let g_b1 = mk_grant(
            5,
            &h_ga2,
            103,
            &gid_b,
            &sid_b,
            &pr.operation_hash,
            &pr.stage_hash,
            &h_pol,
            103,
            703,
        );
        let h_gb1 = hash_of(&g_b1);
        let o_a1 = mk_outbox(
            6,
            &h_gb1,
            104,
            &aid_a,
            &sid_a,
            &gid_shared,
            &pr.operation_hash,
            &pr.stage_hash,
            &h_pol,
            "PENDING",
            None,
            None,
        );
        let h_oa1 = hash_of(&o_a1);
        let o_b1 = mk_outbox(
            7,
            &h_oa1,
            104,
            &aid_b,
            &sid_b,
            &gid_b,
            &pr.operation_hash,
            &pr.stage_hash,
            &h_pol,
            "PENDING",
            None,
            None,
        );
        let h_ob1 = hash_of(&o_b1);

        // GRANTED after stage consumption, PENDING reusing consumed stage, and PENDING reusing consumed grant all fail replay.
        let g_after_consume = mk_grant(
            8,
            &h_ob1,
            105,
            &"a".repeat(64),
            &sid_a,
            &pr.operation_hash,
            &pr.stage_hash,
            &h_pol,
            105,
            705,
        );
        let o_dup_stage = mk_outbox(
            8,
            &h_ob1,
            105,
            &aid_orphan,
            &sid_a,
            &gid_bad,
            &pr.operation_hash,
            &pr.stage_hash,
            &h_pol,
            "PENDING",
            None,
            None,
        );
        let o_dup_grant = mk_outbox(
            8,
            &h_ob1,
            105,
            &aid_orphan,
            &sid_b,
            &gid_shared,
            &pr.operation_hash,
            &pr.stage_hash,
            &h_pol,
            "PENDING",
            None,
            None,
        );
        // Settlements: mismatched digests vs staged/granted, wrong stage vs grant, switched to other consumed (sid_b, gid_b), or missing evidence/error_code invariants.
        let o_settle_bad_op = mk_outbox(
            8,
            &h_ob1,
            105,
            &aid_a,
            &sid_a,
            &gid_shared,
            &h_op,
            &pr.stage_hash,
            &h_pol,
            "SUCCEEDED",
            Some(&h_post),
            None,
        );
        let o_settle_bad_st = mk_outbox(
            8,
            &h_ob1,
            105,
            &aid_a,
            &sid_a,
            &gid_shared,
            &pr.operation_hash,
            &h_req,
            &h_pol,
            "SUCCEEDED",
            Some(&h_post),
            None,
        );
        let o_settle_bad_pol = mk_outbox(
            8,
            &h_ob1,
            105,
            &aid_a,
            &sid_a,
            &gid_shared,
            &pr.operation_hash,
            &pr.stage_hash,
            &h_pol_bad,
            "SUCCEEDED",
            Some(&h_post),
            None,
        );
        let o_settle_bad_grant_stage = mk_outbox(
            8,
            &h_ob1,
            105,
            &aid_a,
            &sid_b,
            &gid_shared,
            &pr.operation_hash,
            &pr.stage_hash,
            &h_pol,
            "SUCCEEDED",
            Some(&h_post),
            None,
        );
        let o_settle_switch_stage = mk_outbox(
            8,
            &h_ob1,
            105,
            &aid_a,
            &sid_b,
            &gid_b,
            &pr.operation_hash,
            &pr.stage_hash,
            &h_pol,
            "SUCCEEDED",
            Some(&h_post),
            None,
        );
        let o_settle_no_ev = mk_outbox(
            8,
            &h_ob1,
            105,
            &aid_a,
            &sid_a,
            &gid_shared,
            &pr.operation_hash,
            &pr.stage_hash,
            &h_pol,
            "SUCCEEDED",
            None,
            None,
        );
        let o_settle_succ_err = mk_outbox(
            8,
            &h_ob1,
            105,
            &aid_a,
            &sid_a,
            &gid_shared,
            &pr.operation_hash,
            &pr.stage_hash,
            &h_pol,
            "SUCCEEDED",
            Some(&h_post),
            Some("E"),
        );
        let o_settle_fail_no_err = mk_outbox(
            8,
            &h_ob1,
            105,
            &aid_a,
            &sid_a,
            &gid_shared,
            &pr.operation_hash,
            &pr.stage_hash,
            &h_pol,
            "FAILED",
            Some(&h_post),
            None,
        );
        for bad in [
            &g_after_consume,
            &o_dup_stage,
            &o_dup_grant,
            &o_settle_bad_op,
            &o_settle_bad_st,
            &o_settle_bad_pol,
            &o_settle_bad_grant_stage,
            &o_settle_switch_stage,
            &o_settle_no_ev,
            &o_settle_succ_err,
            &o_settle_fail_no_err,
        ] {
            assert!(
                parse_journal_text(&format!(
                    "{l1}\n{l2}\n{g_a1}\n{g_a2}\n{g_b1}\n{o_a1}\n{o_b1}\n{bad}\n"
                ))
                .is_err()
            );
        }

        // Defense-in-depth: verify_outbox_ownership also rejects a divergent GrantedEntry digest directly.
        let mut div_state = parse_journal_text(&format!("{l1}\n{l2}\n{g_a1}\n")).unwrap();
        div_state
            .grants_by_id
            .get_mut(&gid_shared)
            .unwrap()
            .operation_hash = h_op;
        let div_entry = OutboxEntry {
            sequence: 4,
            attempt_id: aid_a.clone(),
            stage_id: sid_a.clone(),
            grant_id: gid_shared.clone(),
            operation_hash: pr.operation_hash.clone(),
            stage_hash: pr.stage_hash.clone(),
            policy_hash: h_pol.clone(),
            timestamp: 103,
            status: OutboxStatus::Pending,
            evidence_hash: None,
            error_code: None,
        };
        assert!(verify_outbox_ownership(&div_state, &div_entry).is_err());

        // Missing "kind" in signed journal line fails closed.
        let no_kind = sign_record(vec![("timestamp".into(), Json::Int(1.into()))], &z, 1);
        assert!(parse_journal_text(&format!("{no_kind}\n")).is_err());

        // Missing stages/<id>.json fails closed on both grant and fence; direct clock rollbacks fail closed.
        let st_extra = dir.path().join("st_extra");
        init_state_with_sample_policy(&st_extra);
        let ex_clk = TestClock(Cell::new(10_000));
        let ex_s = stage_with(
            &req,
            &st_extra,
            &ex_clk,
            &ConstEntropy("f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0"),
        );
        let ex_sid = ex_s
            .payload
            .get("stage_id")
            .unwrap()
            .as_str()
            .unwrap()
            .to_string();
        let ex_sp = st_extra.join("stages").join(format!("{ex_sid}.json"));
        let ex_sp_bak = dir.path().join("stage_bak.json");
        std::fs::rename(&ex_sp, &ex_sp_bak).unwrap();
        assert_eq!(
            grant_with(&ex_sid, &req, &st_extra, &ex_clk, &OsEntropy, &mut ok_p).code,
            EXIT_INVALID
        );
        assert_eq!(
            fence_with(&ex_sid, &req, &st_extra, &ex_clk, &OsEntropy).code,
            EXIT_INVALID
        );
        std::fs::rename(&ex_sp_bak, &ex_sp).unwrap();

        // Clock moving backwards during ApprovalPrompt::confirm (whilst still >= persisted HWM) fails closed.
        struct ClockAdvancingPrompt<'a> {
            clock: &'a TestClock,
            state: &'a Path,
            new_time: i64,
        }
        impl ApprovalPrompt for ClockAdvancingPrompt<'_> {
            fn confirm(&mut self, _summary: &str, _phrase: &str) -> Result<bool, Fail> {
                assert_eq!(recover_with(self.state).code, EXIT_OK);
                self.clock.0.set(self.new_time);
                Ok(true)
            }
        }
        let rb_clk = TestClock(Cell::new(10_000));
        let st_rb = dir.path().join("st_rb");
        init_state_with_sample_policy(&st_rb);
        let rb_s = stage_with(
            &req,
            &st_rb,
            &rb_clk,
            &ConstEntropy("e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1"),
        );
        let rb_sid = rb_s
            .payload
            .get("stage_id")
            .unwrap()
            .as_str()
            .unwrap()
            .to_string();
        rb_clk.0.set(10_500);
        let mut rollback_p = ClockAdvancingPrompt {
            clock: &rb_clk,
            state: &st_rb,
            new_time: 10_499,
        };
        assert_eq!(
            grant_with(&rb_sid, &req, &st_rb, &rb_clk, &OsEntropy, &mut rollback_p).code,
            EXIT_INVALID
        );
        rb_clk.0.set(10_500);
        assert_eq!(
            fence_with(&rb_sid, &req, &st_rb, &rb_clk, &OsEntropy).code,
            EXIT_PENDING
        );

        // Grant releases lock across prompt and re-checks post-prompt clock expiry.
        let mut adv_p = ClockAdvancingPrompt {
            clock: &ex_clk,
            state: &st_extra,
            new_time: 10_000 + STAGE_TTL_SECS,
        };
        assert_eq!(
            grant_with(&ex_sid, &req, &st_extra, &ex_clk, &OsEntropy, &mut adv_p).code,
            EXIT_BLOCKED
        );

        // Direct clock rollback on stage, grant and settle -> EXIT_INVALID.
        ex_clk.0.set(10_000 + STAGE_TTL_SECS - 1);
        assert_eq!(
            stage_with(&req, &st_extra, &ex_clk, &OsEntropy).code,
            EXIT_INVALID
        );
        assert_eq!(
            grant_with(&ex_sid, &req, &st_extra, &ex_clk, &OsEntropy, &mut ok_p).code,
            EXIT_INVALID
        );
        assert_eq!(
            settle_with(&aid_a, &ev_unk, &st_extra, &ex_clk).code,
            EXIT_INVALID
        );

        // Hardlinked REQUEST.json and hardlinked journal.jsonl fail closed on Unix and Windows.
        let hard_req = dir.path().join("hard_req.json");
        std::fs::hard_link(&req, &hard_req).unwrap();
        assert_eq!(
            stage_with(&hard_req, &st_extra, &ex_clk, &OsEntropy).code,
            EXIT_INVALID
        );
        let hard_j = dir.path().join("hard_journal.jsonl");
        std::fs::hard_link(st_extra.join("journal.jsonl"), &hard_j).unwrap();
        assert_eq!(recover_with(&st_extra).code, EXIT_INVALID);

        // Journal larger than MAX_JOURNAL_BYTES fails closed.
        let st_big = dir.path().join("st_big");
        init_private_state_dir(&st_big).unwrap();
        std::fs::write(
            st_big.join("journal.jsonl"),
            vec![b' '; MAX_JOURNAL_BYTES as usize + 1],
        )
        .unwrap();
        assert_eq!(recover_with(&st_big).code, EXIT_INVALID);
    }

    #[cfg(unix)]
    #[test]
    fn unix_permissions_and_symlinks_are_enforced() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("st");
        init_state_with_sample_policy(&state);
        let req = write_sample_req(dir.path(), "req.json");
        let clk = TestClock(Cell::new(1000));

        std::fs::set_permissions(&state, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(recover_with(&state).code, EXIT_INVALID);
        std::fs::set_permissions(&state, std::fs::Permissions::from_mode(0o700)).unwrap();

        let journal = state.join("journal.jsonl");
        std::fs::set_permissions(&journal, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(recover_with(&state).code, EXIT_INVALID);
        std::fs::set_permissions(&journal, std::fs::Permissions::from_mode(0o600)).unwrap();

        // Permissive permissions or symlink on host-policy.json fail closed (EXIT_INVALID).
        let hp = state.join(HOST_POLICY_FILENAME);
        std::fs::set_permissions(&hp, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(
            stage_with(&req, &state, &clk, &OsEntropy).code,
            EXIT_INVALID
        );
        std::fs::set_permissions(&hp, std::fs::Permissions::from_mode(0o600)).unwrap();

        let outside_pol = dir.path().join("outside_pol.json");
        std::fs::rename(&hp, &outside_pol).unwrap();
        std::os::unix::fs::symlink(&outside_pol, &hp).unwrap();
        assert_eq!(
            stage_with(&req, &state, &clk, &OsEntropy).code,
            EXIT_INVALID
        );
        std::fs::remove_file(&hp).unwrap();
        write_host_policy_file(&state, &sample_policy()).unwrap();

        let parent = dir.path().join("world_parent");
        std::fs::create_dir(&parent).unwrap();
        std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o777)).unwrap();
        assert!(init_private_state_dir(&parent.join("st")).is_err());

        let sym_req = dir.path().join("sym_req.json");
        std::os::unix::fs::symlink(&req, &sym_req).unwrap();
        assert_eq!(
            stage_with(&sym_req, &state, &clk, &OsEntropy).code,
            EXIT_INVALID
        );

        let state_link = dir.path().join("st_link");
        std::os::unix::fs::symlink(&state, &state_link).unwrap();
        assert_eq!(recover_with(&state_link).code, EXIT_INVALID);

        assert!(check_ancestor_uid(999_999, 1000, Path::new("/x")).is_err());
        assert!(check_same_identity((1, 2), (1, 3)).is_err());
        assert!(
            check_open_regular_single_link(&File::open(dir.path()).unwrap(), dir.path(), "req")
                .is_err()
        );

        // Symlinked <stage_id>.json stage file is rejected.
        let staged = stage_with(&req, &state, &clk, &OsEntropy);
        let sid = staged
            .payload
            .get("stage_id")
            .unwrap()
            .as_str()
            .unwrap()
            .to_string();
        let sp = state.join("stages").join(format!("{sid}.json"));
        let outside = dir.path().join("outside_stage.json");
        std::fs::rename(&sp, &outside).unwrap();
        std::os::unix::fs::symlink(&outside, &sp).unwrap();
        let mut ok_p = FixedPrompt(Ok(true));
        assert_eq!(
            grant_with(&sid, &req, &state, &clk, &OsEntropy, &mut ok_p).code,
            EXIT_INVALID
        );
    }

    #[test]
    fn policy_guards_cover_array_pii_and_post_prompt_swap() {
        let sample_tfn = ["123", "456", "782"].join(" ");
        let joined_tfn = ["123", "456", "782"].join("");
        let arr_pii = pyjson::loads(&format!(r#"{{"facts": ["ok", "{sample_tfn}"]}}"#)).unwrap();
        assert_eq!(
            find_raw_pii(&arr_pii, "request").as_deref(),
            Some("request.facts[1]")
        );
        assert!(is_masked_pii_value("XXX-456", false));
        assert!(!is_masked_pii_value("XXX-456", true));
        assert!(is_masked_pii_value("*** ***", true));
        assert!(!is_masked_pii_value("Alex Citizen", true));
        assert!(!is_masked_pii_value("Xavier Smith", false));
        assert!(!is_masked_pii_value("approx 5000", false));
        assert!(!is_masked_pii_value("x1234", false));
        assert!(!is_masked_pii_value(&["062", "000"].join("-"), false));

        // Propagated sensitive-key context across nested objects/arrays, floats, redacted keys, and unlabelled IDs.
        let nested_tfn = Json::Object(vec![(
            "tfn".into(),
            Json::Object(vec![(
                "parts".into(),
                Json::Array(vec![Json::str_obj("123")]),
            )]),
        )]);
        assert_eq!(
            find_raw_pii(&nested_tfn, "request").as_deref(),
            Some("request.tfn.parts[0]")
        );
        let float_salary = Json::Object(vec![("salary".into(), Json::Float(120_000.5))]);
        assert_eq!(
            find_raw_pii(&float_salary, "request").as_deref(),
            Some("request.salary")
        );
        let unlabelled_float_tfn = Json::Object(vec![("ref".into(), Json::Float(123_456_782.0))]);
        assert_eq!(
            find_raw_pii(&unlabelled_float_tfn, "request").as_deref(),
            Some("request.ref")
        );
        let key_pii = Json::Object(vec![(
            format!("{} {sample_tfn}", "tfn"),
            Json::str_obj("ok"),
        )]);
        let found_key = find_raw_pii(&key_pii, "request").unwrap();
        assert_eq!(found_key, "request.<redacted_key>");
        assert!(!found_key.contains(&sample_tfn));
        let int_tfn = Json::Object(vec![("ref".into(), Json::Int(joined_tfn.parse().unwrap()))]);
        assert_eq!(
            find_raw_pii(&int_tfn, "request").as_deref(),
            Some("request.ref")
        );
        let hyphen_key = Json::Object(vec![("tax-file-number".into(), Json::str_obj("123"))]);
        assert_eq!(
            find_raw_pii(&hyphen_key, "request").as_deref(),
            Some("request.tax-file-number")
        );
        let safe_float = Json::Object(vec![("amount".into(), Json::Float(1200.5))]);
        assert_eq!(find_raw_pii(&safe_float, "request"), None);

        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("st");
        init_private_state_dir(&state).unwrap();
        let pol = HostExecutionPolicy {
            bound_entity: "client-a".into(),
            lock_closed: false,
            lock_date: Some("2026-09-30".into()),
            require_draft_status: true,
        };
        write_host_policy_file(&state, &pol).unwrap();
        let (loaded_pol, _) = load_host_policy_from_abs(&state).unwrap();
        assert_eq!(loaded_pol, pol);
        let pol_no_date = pyjson::loads(
            r#"{"schema_version": 1, "bound_entity": "client-a", "lock_closed": false, "require_draft_status": true}"#,
        )
        .unwrap();
        assert_eq!(parse_host_policy(&pol_no_date).unwrap().lock_date, None);
        let bad_pol = pyjson::loads(
            r#"{"schema_version": 1, "bound_entity": "client-a", "lock_closed": "no", "require_draft_status": true}"#,
        )
        .unwrap();
        assert!(parse_host_policy(&bad_pol).is_err());

        let req_p = dir.path().join("swap_req.json");
        let valid_body = r#"{
  "schema_version": 1,
  "operation": {"system": "ledger-bridge", "tool": "post_bill", "tenant": "t1", "environment": "test", "target_key": {"entity": "client-a"}},
  "desired": {"action": "post", "mutation": {"entity": "client-a", "transaction_date": "2026-10-01", "status": "DRAFT"}, "expected_postcondition": {"status": "DRAFT"}},
  "facts": {},
  "preconditions": {"target_version": 1, "constraints": {}}
}"#;
        std::fs::write(&req_p, valid_body).unwrap();
        let clk = TestClock(Cell::new(1000));
        let ent = ConstEntropy("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb");
        let staged = stage_bytes_with(valid_body.as_bytes(), &state, &clk, &ent);
        assert_eq!(staged.code, EXIT_PENDING, "{}", staged.message);
        let sid = staged
            .payload
            .get("stage_id")
            .unwrap()
            .as_str()
            .unwrap()
            .to_string();

        // Weakening host-policy.json mid-approval fails grant post-prompt check with EXIT_BLOCKED.
        struct WeakenPolicyOnConfirm(PathBuf);
        impl ApprovalPrompt for WeakenPolicyOnConfirm {
            fn confirm(&mut self, _: &str, _: &str) -> Result<bool, Fail> {
                write_host_policy_file(
                    &self.0,
                    &HostExecutionPolicy {
                        bound_entity: "client-a".into(),
                        lock_closed: false,
                        lock_date: None,
                        require_draft_status: false,
                    },
                )
                .unwrap();
                Ok(true)
            }
        }
        let mut weaken = WeakenPolicyOnConfirm(state.clone());
        let res_pol = grant_with(&sid, &req_p, &state, &clk, &ent, &mut weaken);
        assert_eq!(res_pol.code, EXIT_BLOCKED);
        assert!(res_pol.message.contains("host policy changed"));
        write_host_policy_file(&state, &pol).unwrap();

        struct SwapOnConfirm(PathBuf);
        impl ApprovalPrompt for SwapOnConfirm {
            fn confirm(&mut self, _: &str, _: &str) -> Result<bool, Fail> {
                let swapped = std::fs::read_to_string(&self.0)
                    .unwrap()
                    .replace(r#""status": "DRAFT""#, r#""status": "AUTHORISED""#);
                std::fs::write(&self.0, swapped).unwrap();
                Ok(true)
            }
        }
        let mut swap = SwapOnConfirm(req_p.clone());
        let res = grant_with(&sid, &req_p, &state, &clk, &ent, &mut swap);
        assert_eq!(res.code, EXIT_BLOCKED);

        // write_host_policy_file auto-initialises a fresh state_dir cleanly and serialises via journal.jsonl lock.
        let fresh_state = dir.path().join("fresh_policy_state");
        write_host_policy_file(&fresh_state, &pol).unwrap();
        assert_eq!(load_host_policy_from_abs(&fresh_state).unwrap().0, pol);

        let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (tx, rx) = std::sync::mpsc::channel();
        let (_abs, lock_file, _) = open_locked_journal(&fresh_state, false).unwrap();
        let fs_clone = fresh_state.clone();
        let done_clone = std::sync::Arc::clone(&done);
        let weaker = HostExecutionPolicy {
            bound_entity: "client-a".into(),
            lock_closed: false,
            lock_date: None,
            require_draft_status: false,
        };
        let handle = std::thread::spawn(move || {
            tx.send(()).unwrap();
            write_host_policy_file(&fs_clone, &weaker).unwrap();
            done_clone.store(true, std::sync::atomic::Ordering::SeqCst);
        });
        rx.recv().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert!(!done.load(std::sync::atomic::Ordering::SeqCst));
        drop(lock_file);
        handle.join().unwrap();
        assert!(done.load(std::sync::atomic::Ordering::SeqCst));
        assert!(
            !load_host_policy_from_abs(&fresh_state)
                .unwrap()
                .0
                .require_draft_status
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_acl_and_reparse_checks_are_enforced() {
        use std::os::windows::ffi::OsStrExt;
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Security::Authorization::{SE_FILE_OBJECT, SetNamedSecurityInfoW};
        use windows_sys::Win32::Security::{
            ACE_HEADER, ACL, ACL_REVISION, AddAccessAllowedAceEx, CreateWellKnownSid,
            DACL_SECURITY_INFORMATION, GetAce, InitializeAcl, PROTECTED_DACL_SECURITY_INFORMATION,
            WinWorldSid,
        };
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_ADD_SUBDIRECTORY, FILE_ALL_ACCESS, FILE_ATTRIBUTE_REPARSE_POINT,
            FILE_FLAG_BACKUP_SEMANTICS, FILE_WRITE_DATA,
        };
        use windows_sys::Win32::System::SystemServices::ACCESS_ALLOWED_ACE_TYPE;

        assert!(win_acl::win32_err_check(0, "ok").is_ok());
        assert!(win_acl::win32_err_check(5, "denied").is_err());
        assert!(win_acl::bool_check(1, "ok").is_ok());
        assert!(win_acl::bool_check(0, "fail").is_err());
        assert!(check_reparse_attrs(true, 0));
        assert!(check_reparse_attrs(false, FILE_ATTRIBUTE_REPARSE_POINT));
        assert!(!check_reparse_attrs(false, 0));

        let p = Path::new("C:\\sample");
        let sids = win_acl::trusted_sids_ref().unwrap();
        assert!(
            win_acl::validate_sd(std::ptr::null_mut(), std::ptr::null(), &sids, false, p).is_err()
        );
        assert!(win_acl::validate_sd(sids.user_psid(), std::ptr::null(), &sids, false, p).is_err());

        assert!(win_acl::check_ace(true, 0, 0, 0, false, p).is_ok());
        assert!(win_acl::check_ace(false, 1, 0, 0, false, p).is_err());
        assert!(
            win_acl::check_ace(
                false,
                ACCESS_ALLOWED_ACE_TYPE as u8,
                0,
                FILE_ALL_ACCESS,
                false,
                p
            )
            .is_err()
        );
        assert!(
            win_acl::check_ace(
                false,
                ACCESS_ALLOWED_ACE_TYPE as u8,
                8,
                FILE_WRITE_DATA,
                true,
                p
            )
            .is_ok()
        );
        assert!(
            win_acl::check_ace(
                false,
                ACCESS_ALLOWED_ACE_TYPE as u8,
                0,
                FILE_ADD_SUBDIRECTORY,
                true,
                p
            )
            .is_ok()
        );
        assert!(
            win_acl::check_ace(
                false,
                ACCESS_ALLOWED_ACE_TYPE as u8,
                0,
                FILE_WRITE_DATA,
                true,
                p
            )
            .is_err()
        );

        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("st");
        init_private_state_dir(&state).unwrap();

        let mut world = vec![0u64; 10];
        let mut sz = 80u32;
        assert_ne!(
            unsafe {
                CreateWellKnownSid(
                    WinWorldSid,
                    std::ptr::null_mut(),
                    world.as_mut_ptr().cast(),
                    &mut sz,
                )
            },
            0
        );
        let mut acl_buf = vec![0u64; 16];
        let pacl = acl_buf.as_mut_ptr() as *mut ACL;
        assert_ne!(unsafe { InitializeAcl(pacl, 128, ACL_REVISION) }, 0);
        assert_ne!(
            unsafe {
                AddAccessAllowedAceEx(
                    pacl,
                    ACL_REVISION,
                    0,
                    FILE_ALL_ACCESS,
                    world.as_mut_ptr().cast(),
                )
            },
            0
        );
        let wide: Vec<u16> = state
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let rc = unsafe {
            SetNamedSecurityInfoW(
                wide.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                pacl,
                std::ptr::null(),
            )
        };
        assert_eq!(rc, 0);
        assert_eq!(recover_with(&state).code, EXIT_INVALID);
        let uncreated = state.join("st_uncreated");
        assert!(init_private_state_dir(&uncreated).is_err());
        assert!(!uncreated.exists());

        let state_ok = dir.path().join("st_ok");
        init_state_with_sample_policy(&state_ok);
        let junc = dir.path().join("junc");
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&junc)
            .arg(&state_ok)
            .output()
            .unwrap();
        assert!(status.status.success());
        assert_eq!(recover_with(&junc).code, EXIT_INVALID);
        assert!(win_acl::open_dir_handle_no_follow(&junc).is_err());
        assert!(open_no_follow(&junc, true, "x").is_err());
        assert_eq!(
            stage_with(&junc, &state_ok, &TestClock(Cell::new(100)), &OsEntropy).code,
            EXIT_INVALID
        );
        // Missing or permissive-DACL host-policy.json on Windows fails closed (EXIT_INVALID).
        let hp_ok = state_ok.join(HOST_POLICY_FILENAME);
        let req_win = write_sample_req(dir.path(), "req_win.json");
        let wide_hp: Vec<u16> = hp_ok
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let rc_hp = unsafe {
            SetNamedSecurityInfoW(
                wide_hp.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                pacl,
                std::ptr::null(),
            )
        };
        assert_eq!(rc_hp, 0);
        assert_eq!(
            stage_with(&req_win, &state_ok, &TestClock(Cell::new(100)), &OsEntropy).code,
            EXIT_INVALID
        );
        write_host_policy_file(&state_ok, &sample_policy()).unwrap();
        assert_eq!(recover_with(&state_ok).code, EXIT_OK);

        let dir_handle = OpenOptions::new()
            .read(true)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(&state_ok)
            .unwrap();
        assert!(check_open_file_private(&dir_handle, &state_ok).is_err());

        let mut bad_ace_acl = vec![0u64; 16];
        let bad_pacl = bad_ace_acl.as_mut_ptr() as *mut ACL;
        assert_ne!(unsafe { InitializeAcl(bad_pacl, 128, ACL_REVISION) }, 0);
        assert_ne!(
            unsafe {
                AddAccessAllowedAceEx(bad_pacl, ACL_REVISION, 0, FILE_ALL_ACCESS, sids.user_psid())
            },
            0
        );
        let mut raw_ace: *mut core::ffi::c_void = std::ptr::null_mut();
        assert_ne!(unsafe { GetAce(bad_pacl, 0, &mut raw_ace) }, 0);
        // SAFETY: `raw_ace` points to the single ACE inside `bad_ace_acl`.
        unsafe {
            (*(raw_ace as *mut ACE_HEADER)).AceType = 1;
        }
        assert!(win_acl::validate_sd(sids.user_psid(), bad_pacl, &sids, false, p).is_err());

        let st_bad_stages = dir.path().join("st_bad_stages");
        init_private_state_dir(&st_bad_stages).unwrap();
        let stages_path = st_bad_stages.join("stages");
        std::fs::remove_dir(&stages_path).unwrap();
        std::fs::write(&stages_path, b"not a dir").unwrap();
        assert_eq!(recover_with(&st_bad_stages).code, EXIT_INVALID);

        assert_eq!(
            ancestor_prefixes(Path::new(r"C:\a\b")),
            vec![
                PathBuf::from(r"C:\"),
                PathBuf::from(r"C:\a"),
                PathBuf::from(r"C:\a\b")
            ]
        );
        let ti_psid = win_acl::TRUSTED_INSTALLER_SID.as_ptr() as windows_sys::Win32::Security::PSID;
        assert!(sids.is_trusted_sid(ti_psid, true));
        assert!(!sids.is_trusted_sid(ti_psid, false));
        assert!(resolve_abs_no_parent_dot(Path::new("C:state")).is_err());
        assert!(
            durable_replace_file(
                &dir.path().join("missing.tmp"),
                &dir.path().join("missing.dest")
            )
            .is_err()
        );
        assert!(check_same_identity(WinDirToken(1, 2), WinDirToken(1, 3)).is_err());
        drop(win_acl::LocalSd(std::ptr::null_mut()));
        drop(win_acl::OwnedHandle(std::ptr::null_mut()));
        drop(win_acl::OwnedHandle(
            windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE,
        ));
    }
}
