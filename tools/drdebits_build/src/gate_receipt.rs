// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: Apache-2.0

//! Verification of unsigned SHA-256 integrity receipts written by
//! `gate --receipt <PATH>`.

use num_bigint::BigInt;

use crate::builder;
use crate::gate;
use crate::py::PyPath;
use crate::pyjson::{self, Json};

fn is_sha256_hex(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn verify_envelope(parsed: &Json, mismatches: &mut Vec<String>) {
    if parsed.get("schema_version") != Some(&Json::Int(BigInt::from(1))) {
        mismatches.push("schema_version must be 1".into());
    }
    if parsed.get("signed") != Some(&Json::Bool(false)) {
        mismatches.push("signed must be false".into());
    }
    if parsed.get("integrity_kind").and_then(Json::as_str) != Some("unsigned_sha256_digest") {
        mismatches.push("integrity_kind must be unsigned_sha256_digest".into());
    }
}

fn verify_self_hash(fields: &[(String, Json)], parsed: &Json, mismatches: &mut Vec<String>) {
    let Some(recorded) = parsed.get("receipt_sha256").and_then(Json::as_str) else {
        mismatches.push("receipt_sha256 is missing or not a string".into());
        return;
    };
    if !is_sha256_hex(recorded) {
        mismatches.push("receipt_sha256 must be 64 lowercase hex characters".into());
        return;
    }
    let without_self: Vec<(String, Json)> = fields
        .iter()
        .filter(|(k, _)| k != "receipt_sha256")
        .cloned()
        .collect();
    let computed = gate::receipt_self_hash(&without_self);
    if recorded != computed {
        mismatches.push(format!(
            "receipt_sha256 mismatch (recorded {recorded}, computed {computed})"
        ));
    }
}

fn verify_expected_fields(
    fields: &[(String, Json)],
    parsed: &Json,
    expected: &[(String, Json)],
    mismatches: &mut Vec<String>,
) {
    let expected_obj = Json::Object(expected.to_vec());
    for (key, want) in expected {
        if parsed.get(key) != Some(want)
            && !matches!(key.as_str(), "schema_version" | "signed" | "integrity_kind")
        {
            mismatches.push(format!("{key} does not match the recomputed gate run"));
        }
    }
    for (key, _) in fields {
        if key != "receipt_sha256" && expected_obj.get(key).is_none() {
            mismatches.push(format!("unexpected receipt field: {key}"));
        }
    }
}

/// Verify `receipt_text` against the freshly computed canonical `expected`
/// receipt fields. Returns `Err` if the receipt file is malformed JSON, not a
/// JSON object or contains duplicate keys, or `Ok(mismatches)` (empty on match).
pub fn verify_receipt_text(
    receipt_text: &str,
    expected: &[(String, Json)],
) -> Result<Vec<String>, String> {
    let parsed = pyjson::loads(receipt_text).map_err(|e| format!("invalid receipt JSON: {e}"))?;
    let Json::Object(fields) = &parsed else {
        return Err("receipt must be a JSON object".into());
    };
    let mut mismatches = Vec::new();
    verify_envelope(&parsed, &mut mismatches);
    verify_self_hash(fields, &parsed, &mut mismatches);
    verify_expected_fields(fields, &parsed, expected, &mut mismatches);
    Ok(mismatches)
}

/// Read a saved receipt at `path`, verify its self-hash and fields against
/// `expected`, and print the verification outcome in plain text or JSON.
pub(crate) fn run_verify_receipt(path: &str, expected: &[(String, Json)], json_out: bool) -> u8 {
    let text = match builder::read_text(&PyPath::new(path)) {
        Ok(text) => text,
        Err(e) => {
            errln!("gate: verify-receipt file: {e}");
            return gate::EXIT_COULD_NOT_RUN;
        }
    };
    let mismatches = match verify_receipt_text(&text, expected) {
        Ok(list) => list,
        Err(e) => {
            errln!("gate: verify-receipt file {path}: {e}");
            return gate::EXIT_COULD_NOT_RUN;
        }
    };
    let verified = mismatches.is_empty();
    let code = if verified {
        gate::EXIT_PASS
    } else {
        gate::EXIT_BLOCK
    };
    if json_out {
        let payload = Json::Object(vec![
            ("verified".into(), Json::Bool(verified)),
            ("signed".into(), Json::Bool(false)),
            (
                "integrity_kind".into(),
                Json::str_obj("unsigned_sha256_digest"),
            ),
            (
                "mismatches".into(),
                Json::Array(mismatches.iter().map(|m| Json::str_obj(m)).collect()),
            ),
        ]);
        outln!("{}", pyjson::dumps(&payload, false));
        return code;
    }
    if verified {
        outln!("gate: receipt verified (unsigned SHA-256 digest matches)");
    } else {
        outln!("gate: receipt verification failed");
        for item in &mismatches {
            outln!("  mismatch: {item}");
        }
    }
    code
}
