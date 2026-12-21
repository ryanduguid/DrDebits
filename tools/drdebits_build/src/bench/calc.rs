// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: Apache-2.0

//! Answer-free, SHA-256 attested calculator and schedule verification for the
//! `guide-plus-calculator` evaluation arm (`bench schedules` and `bench calc`).
//!
//! Nothing here reads `keys.json`, `questions.json` or `engine-check.json`.
//! Every calculation verifies every schedule in `benchmarks/schedules.json`
//! against its recorded raw-file SHA-256 before evaluating the request.

use std::collections::HashSet;
use std::io::Read;

use super::{
    EXIT_OK, Family, Period, add_business_days, amount, date, decimal_field, items, load_calendar,
    medicare_levy, myr, optional, per_period, ratio, rounded, schedule_x, table, text,
    weekly_levy_adjustment, weekly_withholding, whole,
};
use crate::builder;
use crate::gate::{self, Q};
use crate::py::PyPath;
use crate::pyjson::{self, Json};

/// Manifest pinning every answer-free rate and calendar schedule by SHA-256.
pub const SCHEDULES_MANIFEST: &str = "benchmarks/schedules.json";

/// One attested schedule listed in `benchmarks/schedules.json`.
#[derive(Debug, PartialEq, Eq)]
pub struct ScheduleEntry {
    pub id: String,
    pub topic: String,
    pub path: String,
    pub sha256: String,
    pub as_at: String,
    pub operative_period: String,
    pub citation: String,
    pub source_url: String,
}

/// Verified schedule manifest and its raw-file SHA-256 digest.
#[derive(Debug, PartialEq, Eq)]
pub struct SchedulesManifest {
    pub schedules_sha256: String,
    pub entries: Vec<ScheduleEntry>,
}

/// One verified calculation result from `bench calc`.
#[derive(Debug, PartialEq, Eq)]
pub struct CalcOutput {
    pub op: String,
    pub result: String,
    pub schedule_id: String,
    pub schedule_sha256: String,
    pub schedules_sha256: String,
    pub as_at: String,
    pub citation: String,
}

/// Whether `value` is a 64-character lowercase hexadecimal SHA-256 digest.
pub fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

/// Load `benchmarks/schedules.json` and verify every listed schedule file's
/// raw bytes against its recorded SHA-256 digest. Fails closed on missing,
/// malformed, duplicate, path-escaping or mismatched entries.
pub fn load_schedules(root: &PyPath) -> Result<SchedulesManifest, String> {
    let manifest_path = root.join(SCHEDULES_MANIFEST);
    let raw =
        builder::read_bytes(&manifest_path).map_err(|e| format!("{SCHEDULES_MANIFEST}: {e}"))?;
    let schedules_sha256 = builder::sha256_hex(&raw);
    let body = String::from_utf8(raw).map_err(|e| format!("{SCHEDULES_MANIFEST}: {e}"))?;
    let payload = pyjson::loads(&body).map_err(|e| format!("{SCHEDULES_MANIFEST}: {e}"))?;
    let rows = items(&payload, "schedules", SCHEDULES_MANIFEST)?;
    let mut seen = HashSet::with_capacity(rows.len());
    let mut entries = Vec::with_capacity(rows.len());
    for row in rows {
        let id = text(row, "id", SCHEDULES_MANIFEST)?.to_string();
        if !seen.insert(id.clone()) {
            return Err(format!("{SCHEDULES_MANIFEST}: duplicate schedule id {id}"));
        }
        let at = format!("{SCHEDULES_MANIFEST} {id}");
        let path = text(row, "path", &at)?.to_string();
        if !path.starts_with("benchmarks/") || path.contains("..") {
            return Err(format!("{at}: path {path} must stay inside benchmarks/"));
        }
        let sha256 = text(row, "sha256", &at)?.to_string();
        if !is_sha256_hex(&sha256) {
            return Err(format!("{at}: sha256 must be 64 lower-case hex characters"));
        }
        let file_bytes =
            builder::read_bytes(&root.join(&path)).map_err(|e| format!("{at}: {path}: {e}"))?;
        let actual = builder::sha256_hex(&file_bytes);
        if actual != sha256 {
            return Err(format!(
                "{at}: sha256 mismatch for {path} (expected {sha256}, got {actual})"
            ));
        }
        entries.push(ScheduleEntry {
            id,
            topic: text(row, "topic", &at)?.to_string(),
            path,
            sha256,
            as_at: text(row, "as_at", &at)?.to_string(),
            operative_period: text(row, "operative_period", &at)?.to_string(),
            citation: text(row, "citation", &at)?.to_string(),
            source_url: text(row, "source_url", &at)?.to_string(),
        });
    }
    Ok(SchedulesManifest {
        schedules_sha256,
        entries,
    })
}

fn find_schedule<'a>(
    manifest: &'a SchedulesManifest,
    id: &str,
) -> Result<&'a ScheduleEntry, String> {
    manifest
        .entries
        .iter()
        .find(|e| e.id == id)
        .ok_or_else(|| format!("{SCHEDULES_MANIFEST}: missing schedule {id}"))
}

fn read_schedule_json(root: &PyPath, entry: &ScheduleEntry) -> Result<Json, String> {
    let body =
        builder::read_text(&root.join(&entry.path)).map_err(|e| format!("{}: {e}", entry.path))?;
    pyjson::loads(&body).map_err(|e| format!("{}: {e}", entry.path))
}

fn reject_unknown(fields: &[(String, Json)], allowed: &[&str], at: &str) -> Result<(), String> {
    if let Some((field, _)) = fields.iter().find(|(k, _)| !allowed.contains(&k.as_str())) {
        return Err(format!("{at}: unknown field {field}"));
    }
    Ok(())
}

fn div7a_rate_percent(schedule: &Json, year: u32, at: &str) -> Result<String, String> {
    let key = year.to_string();
    schedule
        .get("benchmark_rates_percent")
        .and_then(|t| t.get(&key))
        .and_then(Json::as_str)
        .map(str::to_string)
        .ok_or_else(|| format!("{at}: income year {year} is not in the attested rate schedule"))
}

fn resolve_div7a_rate(req: &Json, schedule: &Json, at: &str) -> Result<Q, String> {
    match (req.get("rate"), req.get("income_year")) {
        (Some(_), Some(_)) => Err(format!("{at}: give rate or income_year, not both")),
        (None, None) => Err(format!("{at}: give rate or income_year")),
        (Some(_), None) => decimal_field(req, "rate", at),
        (None, Some(_)) => {
            let year = whole(req, "income_year", at)?;
            let pct = div7a_rate_percent(schedule, year, at)?;
            let q = amount(&pct).ok_or_else(|| format!("{at}: invalid schedule rate {pct}"))?;
            Ok(q.mul(&ratio(1, 100)))
        }
    }
}

fn calc_business_days(root: &PyPath, entry: &ScheduleEntry, req: &Json) -> Result<String, String> {
    let at = "calc business-days";
    let calendar = load_calendar(root, &entry.path)?;
    let terms = items(req, "terms", at)?;
    let mut latest = None;
    for term in terms {
        let Json::Object(fields) = term else {
            return Err(format!("{at}: each term must be an object"));
        };
        reject_unknown(fields, &["from", "days"], at)?;
        let from = date(text(term, "from", at)?, at)?;
        let days = whole(term, "days", at)?;
        if from < calendar.from {
            return Err(format!(
                "{at}: {} is before the calendar's first complete day",
                from.isoformat()
            ));
        }
        let due = add_business_days(from, i64::from(days), &calendar.closed)
            .ok_or_else(|| format!("{at}: date out of range"))?;
        if due > calendar.until {
            return Err(format!(
                "{at}: {} is past the calendar's last complete day",
                due.isoformat()
            ));
        }
        latest = latest.max(Some(due));
    }
    Ok(latest.expect("non-empty terms").isoformat())
}

fn calc_withholding(root: &PyPath, entry: &ScheduleEntry, req: &Json) -> Result<String, String> {
    let at = "calc payg-withholding";
    let schedule = read_schedule_json(root, entry)?;
    let scale = text(req, "scale", at)?;
    let period = Period::read(req, at)?;
    let earnings = decimal_field(req, "earnings", at)?;
    let offsets = optional(req, "offsets", |_| decimal_field(req, "offsets", at))?;
    let children = optional(req, "children", |_| whole(req, "children", at))?;
    let x = schedule_x(period, &earnings);
    let gross = weekly_withholding(&schedule, scale, &x, at)?;
    let mut net = per_period(period, &gross).ok_or_else(|| format!("{at}: cannot round amount"))?;
    if let Some(offsets) = offsets {
        if !["2", "5", "6"].contains(&scale) {
            return Err(format!(
                "{at}: Schedule 1 allows tax offsets only on scales 2, 5 and 6"
            ));
        }
        let rate = table(&schedule, "offset_rates", period.name(), at)?;
        let rate = rate
            .as_str()
            .and_then(amount)
            .ok_or_else(|| format!("{at}: invalid offset rate"))?;
        let reduction =
            rounded(&offsets.mul(&rate), 0).ok_or_else(|| format!("{at}: cannot round offset"))?;
        net = net.add(&reduction, -1);
    }
    if let Some(children) = children {
        let wla = weekly_levy_adjustment(&schedule, scale, &x, children, at)?;
        let adj =
            per_period(period, &wla).ok_or_else(|| format!("{at}: cannot round adjustment"))?;
        net = net.add(&adj, -1);
    }
    if net.less_than(&ratio(0, 1)) {
        return Err(format!("{at}: net withholding cannot be negative"));
    }
    Ok(gate::decimal(&net, 2))
}

fn calc_medicare_levy(root: &PyPath, entry: &ScheduleEntry, req: &Json) -> Result<String, String> {
    let at = "calc medicare-levy";
    let schedule = read_schedule_json(root, entry)?;
    let taxable_income = decimal_field(req, "taxable_income", at)?;
    let tier_name = text(req, "tier", at)?;
    let tiers = schedule
        .get("tiers")
        .ok_or_else(|| format!("{at}: schedule missing tiers"))?;
    let tier = tiers
        .get(tier_name)
        .ok_or_else(|| format!("{at}: unknown tier {tier_name}"))?;
    let threshold = decimal_field(tier, "threshold_amount", at)?;
    let phase_in = decimal_field(tier, "phase_in_limit", at)?;
    let family = optional(req, "spouse", |spouse| {
        let Json::Object(fields) = spouse else {
            return Err(format!("{at}: spouse must be an object"));
        };
        reject_unknown(fields, &["taxable_income", "tier"], at)?;
        let family_threshold = decimal_field(tier, "family_income_threshold", at)?;
        let spouse_tier_name = text(spouse, "tier", at)?;
        let spouse_tier = tiers
            .get(spouse_tier_name)
            .ok_or_else(|| format!("{at}: unknown spouse tier {spouse_tier_name}"))?;
        Ok(Family {
            threshold: family_threshold,
            spouse_income: decimal_field(spouse, "taxable_income", at)?,
            spouse_threshold: decimal_field(spouse_tier, "threshold_amount", at)?,
        })
    })?;
    let levy = medicare_levy(&taxable_income, &threshold, &phase_in, family.as_ref())
        .map_err(|why| format!("{at}: {why}"))?;
    Ok(gate::decimal(&levy, 2))
}

fn calc_div7a_rate(root: &PyPath, entry: &ScheduleEntry, req: &Json) -> Result<String, String> {
    let at = "calc div7a-rate";
    let schedule = read_schedule_json(root, entry)?;
    let year = whole(req, "income_year", at)?;
    div7a_rate_percent(&schedule, year, at)
}

fn calc_div7a_myr(root: &PyPath, entry: &ScheduleEntry, req: &Json) -> Result<String, String> {
    let at = "calc div7a-myr";
    let schedule = read_schedule_json(root, entry)?;
    let principal = decimal_field(req, "principal", at)?;
    let years = whole(req, "years", at)?;
    if years == 0 {
        return Err(format!("{at}: years must be at least 1"));
    }
    let places = optional(req, "places", |_| whole(req, "places", at))?.unwrap_or(2);
    let rate = resolve_div7a_rate(req, &schedule, at)?;
    let value = myr(&principal, &rate, years)
        .ok_or_else(|| format!("{at}: rate and term cannot be worked"))?;
    Ok(gate::decimal(&value, places))
}

fn calc_div7a_shortfall(
    root: &PyPath,
    entry: &ScheduleEntry,
    req: &Json,
) -> Result<String, String> {
    let at = "calc div7a-shortfall";
    let schedule = read_schedule_json(root, entry)?;
    let principal = decimal_field(req, "principal", at)?;
    let years = whole(req, "years", at)?;
    if years == 0 {
        return Err(format!("{at}: years must be at least 1"));
    }
    let paid = decimal_field(req, "paid", at)?;
    let rate = resolve_div7a_rate(req, &schedule, at)?;
    let required = gate::decimal(
        &myr(&principal, &rate, years)
            .ok_or_else(|| format!("{at}: rate and term cannot be worked"))?,
        2,
    );
    let required = amount(&required).expect("formatted decimal");
    Ok(gate::decimal(&required.add(&paid, -1), 2))
}

fn calc_levy_adjustment(
    root: &PyPath,
    entry: &ScheduleEntry,
    req: &Json,
) -> Result<String, String> {
    let at = "calc payg-levy-adjustment";
    let schedule = read_schedule_json(root, entry)?;
    let scale = text(req, "scale", at)?;
    let period = Period::read(req, at)?;
    let earnings = decimal_field(req, "earnings", at)?;
    let children = whole(req, "children", at)?;
    let x = schedule_x(period, &earnings);
    let wla = weekly_levy_adjustment(&schedule, scale, &x, children, at)?;
    let value = per_period(period, &wla).ok_or_else(|| format!("{at}: cannot round"))?;
    Ok(gate::decimal(&value, 2))
}

type CalcHandler = fn(&PyPath, &ScheduleEntry, &Json) -> Result<String, String>;

const OPS: &[(&str, &str, &[&str], CalcHandler)] = &[
    (
        "business-days",
        "payday-business-days",
        &["op", "terms"],
        calc_business_days,
    ),
    (
        "div7a-rate",
        "div7a-benchmark-rates",
        &["op", "income_year"],
        calc_div7a_rate,
    ),
    (
        "div7a-myr",
        "div7a-benchmark-rates",
        &["op", "principal", "years", "places", "rate", "income_year"],
        calc_div7a_myr,
    ),
    (
        "div7a-shortfall",
        "div7a-benchmark-rates",
        &["op", "principal", "years", "paid", "rate", "income_year"],
        calc_div7a_shortfall,
    ),
    (
        "payg-withholding",
        "payg-schedule-1-2026",
        &["op", "scale", "period", "earnings", "offsets", "children"],
        calc_withholding,
    ),
    (
        "payg-levy-adjustment",
        "payg-schedule-1-2026",
        &["op", "scale", "period", "earnings", "children"],
        calc_levy_adjustment,
    ),
    (
        "medicare-levy",
        "medicare-levy-2025-26",
        &["op", "taxable_income", "tier", "spouse"],
        calc_medicare_levy,
    ),
];

/// Evaluate one closed-schema calculator request against SHA-256 attested
/// schedules under `root`. Never reads `keys.json` or `questions.json`.
pub fn eval_calc(root: &PyPath, request_body: &str) -> Result<CalcOutput, String> {
    let manifest = load_schedules(root)?;
    let req = pyjson::loads(request_body).map_err(|e| format!("calc request: {e}"))?;
    let Json::Object(fields) = &req else {
        return Err("calc request: top level must be an object".into());
    };
    let op = text(&req, "op", "calc request")?.to_string();
    let &(_, schedule_id, allowed, handler) = OPS
        .iter()
        .find(|&&(name, _, _, _)| name == op)
        .ok_or_else(|| format!("calc request: unknown op {op}"))?;
    reject_unknown(fields, allowed, &format!("calc {op}"))?;
    let entry = find_schedule(&manifest, schedule_id)?;
    let result = handler(root, entry, &req)?;
    Ok(CalcOutput {
        op,
        result,
        schedule_id: entry.id.clone(),
        schedule_sha256: entry.sha256.clone(),
        schedules_sha256: manifest.schedules_sha256.clone(),
        as_at: entry.as_at.clone(),
        citation: entry.citation.clone(),
    })
}

fn schedule_row_json(e: &ScheduleEntry) -> Json {
    Json::Object(vec![
        ("id".into(), Json::str_obj(&e.id)),
        ("topic".into(), Json::str_obj(&e.topic)),
        ("path".into(), Json::str_obj(&e.path)),
        ("sha256".into(), Json::str_obj(&e.sha256)),
        ("as_at".into(), Json::str_obj(&e.as_at)),
        (
            "operative_period".into(),
            Json::str_obj(&e.operative_period),
        ),
        ("citation".into(), Json::str_obj(&e.citation)),
        ("source_url".into(), Json::str_obj(&e.source_url)),
    ])
}

pub(super) fn run_schedules(root: &PyPath, json: bool) -> Result<u8, String> {
    let manifest = load_schedules(root)?;
    if json {
        let rows = manifest.entries.iter().map(schedule_row_json).collect();
        let payload = Json::Object(vec![
            ("manifest".into(), Json::str_obj(SCHEDULES_MANIFEST)),
            (
                "schedules_sha256".into(),
                Json::str_obj(&manifest.schedules_sha256),
            ),
            ("schedules".into(), Json::Array(rows)),
        ]);
        outln!("{}", pyjson::dumps(&payload, false));
        return Ok(EXIT_OK);
    }
    outln!(
        "bench schedules: {} attested schedule(s) verified (schedules_sha256 {})",
        manifest.entries.len(),
        manifest.schedules_sha256
    );
    for e in &manifest.entries {
        outln!(
            "{} ({}): {} sha256={} as_at={}",
            e.id,
            e.topic,
            e.path,
            e.sha256,
            e.as_at
        );
    }
    Ok(EXIT_OK)
}

pub(super) fn run_calc(root: &PyPath, request: &str, json: bool) -> Result<u8, String> {
    let body = if request == "-" {
        let mut buf = String::new();
        std::io::stdin()
            .read_to_string(&mut buf)
            .map_err(|e| format!("calc request: {e}"))?;
        buf
    } else {
        builder::read_text(&PyPath::new(request)).map_err(|e| format!("calc request: {e}"))?
    };
    let out = eval_calc(root, &body)?;
    if json {
        let payload = Json::Object(vec![
            ("status".into(), Json::str_obj("OK")),
            ("op".into(), Json::str_obj(&out.op)),
            ("result".into(), Json::str_obj(&out.result)),
            ("schedule_id".into(), Json::str_obj(&out.schedule_id)),
            (
                "schedule_sha256".into(),
                Json::str_obj(&out.schedule_sha256),
            ),
            (
                "schedules_sha256".into(),
                Json::str_obj(&out.schedules_sha256),
            ),
            ("as_at".into(), Json::str_obj(&out.as_at)),
            ("citation".into(), Json::str_obj(&out.citation)),
        ]);
        outln!("{}", pyjson::dumps(&payload, false));
        return Ok(EXIT_OK);
    }
    outln!("op: {}", out.op);
    outln!("result: {}", out.result);
    outln!(
        "schedule: {} (sha256 {})",
        out.schedule_id,
        out.schedule_sha256
    );
    outln!("schedules_sha256: {}", out.schedules_sha256);
    outln!("as_at: {}", out.as_at);
    outln!("citation: {}", out.citation);
    Ok(EXIT_OK)
}
