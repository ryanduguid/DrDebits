// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: Apache-2.0

//! Answer-free, SHA-256 attested calculator and schedule verification for the
//! `guide-plus-calculator` evaluation arm (`bench schedules` and `bench calc`).
//!
//! Nothing here reads `keys.json`, `questions.json` or `engine-check.json`.
//! Every calculation verifies every schedule in `benchmarks/schedules.json`
//! against its recorded raw-file SHA-256 once, parses the verified bytes in
//! memory and evaluates directly against that parsed schedule.

use std::collections::HashSet;

use super::{
    EXIT_OK, Family, Period, amount, date, decimal_field, eval_business_days, eval_levy_adjustment,
    eval_shortfall, eval_withholding, items, medicare_levy, myr, optional, parse_calendar, price,
    ratio, table, text, whole,
};
use crate::builder;
use crate::gate::{self, Q};
use crate::py::PyPath;
use crate::pyjson::{self, Json};

/// Manifest pinning every answer-free rate and calendar schedule by SHA-256.
pub const SCHEDULES_MANIFEST: &str = "benchmarks/schedules.json";

/// Upper bounds for calculator exponentiation and decimal formatting.
const MAX_DIV7A_YEARS: u32 = 100;
const MAX_DECIMAL_PLACES: u32 = 12;

/// Answer-bearing benchmark basenames that no schedule entry may ever target.
const FORBIDDEN_BASENAMES: [&str; 3] = ["keys.json", "questions.json", "engine-check.json"];

/// One attested schedule listed in `benchmarks/schedules.json`.
#[derive(Clone, Debug, PartialEq)]
pub struct ScheduleEntry {
    pub id: String,
    pub topic: String,
    pub path: String,
    pub sha256: String,
    pub as_at: String,
    pub operative_period: String,
    pub citation: String,
    pub source_url: String,
    payload: Json,
}

/// Verified schedule manifest and its raw-file SHA-256 digest.
#[derive(Clone, Debug, PartialEq)]
pub struct SchedulesManifest {
    pub schedules_sha256: String,
    pub entries: Vec<ScheduleEntry>,
}

/// One verified calculation result from `bench calc`.
#[derive(Clone, Debug, PartialEq, Eq)]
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
#[must_use]
pub fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

fn check_schedule_path(path: &str, at: &str) -> Result<(), String> {
    let base = path.rsplit('/').next().unwrap_or(path);
    if !path.starts_with("benchmarks/")
        || path.contains("..")
        || path.contains('\\')
        || FORBIDDEN_BASENAMES.contains(&base)
    {
        return Err(format!("{at}: path {path} is not an allowed schedule path"));
    }
    Ok(())
}

fn load_schedule_entry(
    root: &PyPath,
    row: &Json,
    seen: &mut HashSet<String>,
) -> Result<ScheduleEntry, String> {
    let id = text(row, "id", SCHEDULES_MANIFEST)?.to_string();
    if !seen.insert(id.clone()) {
        return Err(format!("{SCHEDULES_MANIFEST}: duplicate schedule id {id}"));
    }
    let at = format!("{SCHEDULES_MANIFEST} {id}");
    let path = text(row, "path", &at)?.to_string();
    check_schedule_path(&path, &at)?;
    let sha256 = text(row, "sha256", &at)?.to_string();
    if !is_sha256_hex(&sha256) {
        return Err(format!("{at}: sha256 must be 64 lowercase hex characters"));
    }
    let file_bytes =
        builder::read_bytes(&root.join(&path)).map_err(|e| format!("{at}: {path}: {e}"))?;
    let actual = builder::sha256_hex(&file_bytes);
    if actual != sha256 {
        return Err(format!(
            "{at}: sha256 mismatch for {path} (expected {sha256}, got {actual})"
        ));
    }
    let text_body = String::from_utf8(file_bytes).map_err(|e| format!("{at}: {path}: {e}"))?;
    let payload = pyjson::loads(&text_body).map_err(|e| format!("{at}: {path}: {e}"))?;
    Ok(ScheduleEntry {
        id,
        topic: text(row, "topic", &at)?.to_string(),
        path,
        sha256,
        as_at: text(row, "as_at", &at)?.to_string(),
        operative_period: text(row, "operative_period", &at)?.to_string(),
        citation: text(row, "citation", &at)?.to_string(),
        source_url: text(row, "source_url", &at)?.to_string(),
        payload,
    })
}

/// Load `benchmarks/schedules.json`, verify every listed schedule file's raw
/// bytes against its recorded SHA-256 digest and parse each schedule in memory
/// from those verified bytes.
pub fn load_schedules(root: &PyPath) -> Result<SchedulesManifest, String> {
    let manifest_path = root.join(SCHEDULES_MANIFEST);
    let raw =
        builder::read_bytes(&manifest_path).map_err(|e| format!("{SCHEDULES_MANIFEST}: {e}"))?;
    let schedules_sha256 = builder::sha256_hex(&raw);
    let body = String::from_utf8(raw).map_err(|e| format!("{SCHEDULES_MANIFEST}: {e}"))?;
    let payload = pyjson::loads(&body).map_err(|e| format!("{SCHEDULES_MANIFEST}: {e}"))?;
    let version = whole(&payload, "schema_version", SCHEDULES_MANIFEST)?;
    if version != 1 {
        return Err(format!(
            "{SCHEDULES_MANIFEST}: unsupported schema_version {version}"
        ));
    }
    let rows = items(&payload, "schedules", SCHEDULES_MANIFEST)?;
    let mut seen = HashSet::with_capacity(rows.len());
    let mut entries = Vec::with_capacity(rows.len());
    for row in rows {
        entries.push(load_schedule_entry(root, row, &mut seen)?);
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

fn reject_unknown(fields: &[(String, Json)], allowed: &[&str], at: &str) -> Result<(), String> {
    if let Some((field, _)) = fields.iter().find(|(k, _)| !allowed.contains(&k.as_str())) {
        return Err(format!("{at}: unknown field {field}"));
    }
    Ok(())
}

fn checked_years(req: &Json, at: &str) -> Result<u32, String> {
    let years = whole(req, "years", at)?;
    if !(1..=MAX_DIV7A_YEARS).contains(&years) {
        return Err(format!(
            "{at}: years must be between 1 and {MAX_DIV7A_YEARS}"
        ));
    }
    Ok(years)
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
        (Some(_), None) => price(req, "rate", at),
        (None, Some(_)) => {
            let year = whole(req, "income_year", at)?;
            let pct = div7a_rate_percent(schedule, year, at)?;
            let q = amount(&pct).ok_or_else(|| format!("{at}: invalid schedule rate {pct}"))?;
            Ok(q.mul(&ratio(1, 100)))
        }
    }
}

fn calc_business_days(entry: &ScheduleEntry, req: &Json) -> Result<String, String> {
    let at = "calc business-days";
    let calendar = parse_calendar(&entry.payload, &entry.path)?;
    let rows = items(req, "terms", at)?;
    let mut terms = Vec::with_capacity(rows.len());
    for term in rows {
        let Json::Object(fields) = term else {
            return Err(format!("{at}: each term must be an object"));
        };
        reject_unknown(fields, &["from", "days"], at)?;
        terms.push((
            date(text(term, "from", at)?, at)?,
            i64::from(whole(term, "days", at)?),
        ));
    }
    Ok(eval_business_days(&calendar, &terms, at)?.expect("non-empty terms"))
}

fn calc_div7a_rate(entry: &ScheduleEntry, req: &Json) -> Result<String, String> {
    let at = "calc div7a-rate";
    let year = whole(req, "income_year", at)?;
    div7a_rate_percent(&entry.payload, year, at)
}

fn calc_div7a_myr(entry: &ScheduleEntry, req: &Json) -> Result<String, String> {
    let at = "calc div7a-myr";
    let principal = price(req, "principal", at)?;
    let years = checked_years(req, at)?;
    let places = optional(req, "places", |_| whole(req, "places", at))?.unwrap_or(2);
    if places > MAX_DECIMAL_PLACES {
        return Err(format!("{at}: places must be at most {MAX_DECIMAL_PLACES}"));
    }
    let rate = resolve_div7a_rate(req, &entry.payload, at)?;
    let value = myr(&principal, &rate, years)
        .ok_or_else(|| format!("{at}: rate and term cannot be worked"))?;
    Ok(gate::decimal(&value, places))
}

fn calc_div7a_shortfall(entry: &ScheduleEntry, req: &Json) -> Result<String, String> {
    let at = "calc div7a-shortfall";
    let principal = price(req, "principal", at)?;
    let years = checked_years(req, at)?;
    let paid = price(req, "paid", at)?;
    let rate = resolve_div7a_rate(req, &entry.payload, at)?;
    eval_shortfall(&principal, &rate, years, &paid, at)
}

fn calc_withholding(entry: &ScheduleEntry, req: &Json) -> Result<String, String> {
    let at = "calc payg-withholding";
    let scale = text(req, "scale", at)?;
    let period = Period::read(req, at)?;
    let earnings = price(req, "earnings", at)?;
    let offsets = optional(req, "offsets", |_| price(req, "offsets", at))?;
    let children = optional(req, "children", |_| whole(req, "children", at))?;
    eval_withholding(
        &entry.payload,
        scale,
        period,
        &earnings,
        offsets.as_ref(),
        children,
        at,
    )
}

fn calc_levy_adjustment(entry: &ScheduleEntry, req: &Json) -> Result<String, String> {
    let at = "calc payg-levy-adjustment";
    let scale = text(req, "scale", at)?;
    let period = Period::read(req, at)?;
    let earnings = price(req, "earnings", at)?;
    let children = whole(req, "children", at)?;
    eval_levy_adjustment(&entry.payload, scale, period, &earnings, children, at)
}

fn calc_medicare_levy(entry: &ScheduleEntry, req: &Json) -> Result<String, String> {
    let at = "calc medicare-levy";
    let taxable_income = price(req, "taxable_income", at)?;
    let tier_name = text(req, "tier", at)?;
    let tier = table(&entry.payload, "tiers", tier_name, at)?;
    let threshold = decimal_field(tier, "threshold_amount", at)?;
    let phase_in = decimal_field(tier, "phase_in_limit", at)?;
    let family = optional(req, "spouse", |spouse| {
        let Json::Object(fields) = spouse else {
            return Err(format!("{at}: spouse must be an object"));
        };
        reject_unknown(fields, &["taxable_income", "tier"], at)?;
        if tier.get("family_income_threshold").is_none() {
            return Err(format!(
                "{at}: tier {tier_name} has no family threshold in the attested schedule"
            ));
        }
        let family_threshold = decimal_field(tier, "family_income_threshold", at)?;
        let spouse_tier_name = text(spouse, "tier", at)?;
        let spouse_tier = table(&entry.payload, "tiers", spouse_tier_name, at)?;
        Ok(Family {
            threshold: family_threshold,
            spouse_income: price(spouse, "taxable_income", at)?,
            spouse_threshold: decimal_field(spouse_tier, "threshold_amount", at)?,
        })
    })?;
    let levy = medicare_levy(&taxable_income, &threshold, &phase_in, family.as_ref())
        .map_err(|why| format!("{at}: {why}"))?;
    Ok(gate::decimal(&levy, 2))
}

type CalcHandler = fn(&ScheduleEntry, &Json) -> Result<String, String>;

struct OpSpec {
    name: &'static str,
    schedule_id: &'static str,
    allowed: &'static [&'static str],
    handler: CalcHandler,
}

const OPS: &[OpSpec] = &[
    OpSpec {
        name: "business-days",
        schedule_id: "payday-business-days",
        allowed: &["op", "terms"],
        handler: calc_business_days,
    },
    OpSpec {
        name: "div7a-rate",
        schedule_id: "div7a-benchmark-rates",
        allowed: &["op", "income_year"],
        handler: calc_div7a_rate,
    },
    OpSpec {
        name: "div7a-myr",
        schedule_id: "div7a-benchmark-rates",
        allowed: &["op", "principal", "years", "places", "rate", "income_year"],
        handler: calc_div7a_myr,
    },
    OpSpec {
        name: "div7a-shortfall",
        schedule_id: "div7a-benchmark-rates",
        allowed: &["op", "principal", "years", "paid", "rate", "income_year"],
        handler: calc_div7a_shortfall,
    },
    OpSpec {
        name: "payg-withholding",
        schedule_id: "payg-schedule-1-2026",
        allowed: &["op", "scale", "period", "earnings", "offsets", "children"],
        handler: calc_withholding,
    },
    OpSpec {
        name: "payg-levy-adjustment",
        schedule_id: "payg-schedule-1-2026",
        allowed: &["op", "scale", "period", "earnings", "children"],
        handler: calc_levy_adjustment,
    },
    OpSpec {
        name: "medicare-levy",
        schedule_id: "medicare-levy-2025-26",
        allowed: &["op", "taxable_income", "tier", "spouse"],
        handler: calc_medicare_levy,
    },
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
    let spec = OPS
        .iter()
        .find(|s| s.name == op)
        .ok_or_else(|| format!("calc request: unknown op {op}"))?;
    reject_unknown(fields, spec.allowed, &format!("calc {op}"))?;
    let entry = find_schedule(&manifest, spec.schedule_id)?;
    let result = (spec.handler)(entry, &req)?;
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
    use std::io::Read as _;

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
