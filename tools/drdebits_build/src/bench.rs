// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: Apache-2.0

//! The published benchmarks: questions, documented keys and a scorer, one
//! folder per topic under `benchmarks/`. Nothing here calls a model.
//!
//! `bench keys` recomputes each key that follows from a rule, from the inputs
//! the key records and the published tables its topic copies: a calendar of
//! non-business days, or the coefficients of the ATO's Schedule 1 withholding
//! formulas. It does not read the sources of the other keys. For the Payday
//! Super and Division 7A topic it also takes each engine value from the
//! recorded output and compares it with the key. `bench score` marks a file of
//! answers on 2 separate axes, because a right figure can rest on the wrong
//! section: the value, and the authority cited for it. Authorities compare at
//! section level, so `s 109E(6)` meets a key naming `s 109E`, and each section
//! a key lists is enough alone. A right section beside a readable wrong one is
//! mixed, so citing every section earns nothing. A right section beside a form
//! the gate cannot read is partly unreadable, because that form could be wrong.
//! A Division, bare Act name or other unreadable form alone counts as
//! unreadable, not as wrong.
//!
//! A key is what its documented source and the published derivation give. It
//! is not advice, and a score is not a measure of anything outside these
//! questions. See each topic's `README.md`.

use std::collections::{HashMap, HashSet};

use num_bigint::BigInt;

use crate::builder;
use crate::evals::json_int;
use crate::gate::{self, Authority, Q};
use crate::py::{Date, PyPath};
use crate::pyjson::{self, Json};
use crate::templates::BENCHMARK_CANARY;

mod calc;
mod runs;
mod selftest;
mod usage;
pub use calc::{
    CalcOutput, SCHEDULES_MANIFEST, ScheduleEntry, SchedulesManifest, eval_calc, is_sha256_hex,
    load_schedules,
};
pub use runs::{
    Arm, Condition, MAX_CONSECUTIVE_ERRORS, NO_FAMILY, RunRecord, RunsReport, Saturation, Slice,
    Unstable, criteria, difficulties, families, read_run, share, strict, summarise,
};
pub use selftest::{SelftestReport, StrategyCounts, StrategyResult, TopicSelftest, selftest};

/// A published topic: its folder under `benchmarks/`, what its `keys.json`
/// must say about several listed authorities (because the scorer applies
/// exactly this), and whether each key is also compared with a recorded
/// engine output in `engine-check.json`.
struct Topic {
    name: &'static str,
    authority_rule: &'static str,
    engine: bool,
}

const TOPICS: [Topic; 3] = [
    Topic {
        name: "payday-div7a",
        authority_rule: "Each section listed under a key is enough alone. For Payday Super keys either s 6 or s 18C counts as right, because each states the period relied on.",
        engine: true,
    },
    Topic {
        name: "payg-medicare",
        authority_rule: "Each section listed under a key is enough alone.",
        engine: false,
    },
    Topic {
        name: "state-revenue-employment",
        authority_rule: "Each section listed under a key is enough alone.",
        engine: false,
    },
];

/// The topic `bench` uses when none is named.
pub const DEFAULT_TOPIC: &str = "payday-div7a";

impl Topic {
    fn find(name: &str) -> Result<&'static Topic, String> {
        TOPICS
            .iter()
            .find(|t| t.name == name)
            .ok_or_else(|| format!("unknown topic {name}"))
    }

    fn file(&self, name: &str) -> String {
        format!("benchmarks/{}/{name}", self.name)
    }
}

pub const EXIT_OK: u8 = 0;
pub const EXIT_MISMATCH: u8 = 1;
pub const EXIT_COULD_NOT_RUN: u8 = 2;

/// How a key's value is compared with an answer.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    /// A date or fixed token, compared as text, ignoring case.
    Text,
    /// An amount, compared by value; `$`, commas and a trailing `%` are ignored.
    Number,
}

/// How a key's value can be reproduced offline.
#[derive(Debug)]
enum Rule {
    /// Read from the named source; there is nothing to compute.
    Source,
    /// The latest of `(from, days)` business-day counts, each excluding `from`.
    BusinessDays(Vec<(Date, i64)>),
    /// The s 109E(6) formula, rounded half up to `places`.
    Myr {
        principal: Q,
        rate: Q,
        years: u32,
        places: u32,
    },
    /// The s 109E(6) formula rounded to cents, less the amount `paid`.
    Shortfall {
        principal: Q,
        rate: Q,
        years: u32,
        paid: Q,
    },
    /// Schedule 1's amount to withhold for a period, less any tax offsets
    /// claimed and any Medicare levy adjustment for `children` (0 for a
    /// spouse and no children).
    Withholding {
        scale: String,
        period: Period,
        earnings: Q,
        offsets: Option<Q>,
        children: Option<u32>,
    },
    /// Schedule 1's Medicare levy adjustment for a period.
    LevyAdjustment {
        scale: String,
        period: Period,
        earnings: Q,
        children: u32,
    },
    /// The Medicare levy under ss 6, 7 and 8 of the Medicare Levy Act 1986.
    MedicareLevy {
        taxable_income: Q,
        threshold_amount: Q,
        phase_in_limit: Q,
        family: Option<Family>,
    },
    /// Progressive state land tax band with optional surcharge:
    /// `base + rate * (value - threshold) + surcharge_rate * (value - surcharge_threshold)`.
    BracketTax {
        base: Q,
        rate: Q,
        value: Q,
        threshold: Q,
        surcharge_rate: Option<Q>,
        surcharge_threshold: Option<Q>,
    },
    /// Fair Work Act 2009 National Employment Standards weeks table
    /// (s 117(3) termination notice or s 119(2) redundancy pay).
    NesWeeks(NesRule),
    /// Part IVC taxation objection deadline under s 14ZW of the Taxation
    /// Administration Act 1953 and s 36 of the Acts Interpretation Act 1901.
    ObjectionDeadline {
        notice: Date,
        span: DeadlineSpan,
        weekend_roll: bool,
    },
}

/// Fair Work Act 2009 NES rule inputs for `Rule::NesWeeks`.
#[derive(Clone, Debug)]
enum NesRule {
    Notice { years: Q, age: u32 },
    Redundancy { years: u32 },
}

/// Non-zero span for `Rule::ObjectionDeadline`.
#[derive(Clone, Copy, Debug)]
enum DeadlineSpan {
    Years(u32),
    Days(u32),
}

/// Optional question difficulty band (`everyday` or `hard`) for slicing scores.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Difficulty {
    Everyday,
    Hard,
}

impl Difficulty {
    pub const ALL: [Difficulty; 2] = [Difficulty::Everyday, Difficulty::Hard];

    pub fn parse(value: &str) -> Result<Difficulty, String> {
        match value {
            "everyday" => Ok(Difficulty::Everyday),
            "hard" => Ok(Difficulty::Hard),
            other => Err(format!(
                "unknown difficulty {other}; expected everyday or hard"
            )),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Difficulty::Everyday => "everyday",
            Difficulty::Hard => "hard",
        }
    }
}

/// How often Schedule 1 earnings are paid.
#[derive(Clone, Copy, Debug)]
enum Period {
    Weekly,
    Fortnightly,
    Monthly,
}

impl Period {
    fn read(item: &Json, at: &str) -> Result<Period, String> {
        match text(item, "period", at)? {
            "weekly" => Ok(Period::Weekly),
            "fortnightly" => Ok(Period::Fortnightly),
            "monthly" => Ok(Period::Monthly),
            other => Err(format!("{at}: unknown period {other}")),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Period::Weekly => "weekly",
            Period::Fortnightly => "fortnightly",
            Period::Monthly => "monthly",
        }
    }
}

/// A married person's s 8 facts: the family income threshold and the
/// spouse's taxable income and own threshold amount.
#[derive(Debug)]
struct Family {
    threshold: Q,
    spouse_income: Q,
    spouse_threshold: Q,
}

/// The law effective-date era of a benchmark key, used to slice scores across
/// temporal boundaries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Era {
    Pre2025,
    Fy2025_26,
    Post1Jul2026,
}

impl Era {
    pub const ALL: [Era; 3] = [Era::Pre2025, Era::Fy2025_26, Era::Post1Jul2026];

    pub fn parse(value: &str) -> Result<Era, String> {
        match value {
            "pre-2025" => Ok(Era::Pre2025),
            "2025-26" => Ok(Era::Fy2025_26),
            "post-1-Jul-2026" => Ok(Era::Post1Jul2026),
            other => Err(format!(
                "unknown era {other}; expected pre-2025, 2025-26 or post-1-Jul-2026"
            )),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Era::Pre2025 => "pre-2025",
            Era::Fy2025_26 => "2025-26",
            Era::Post1Jul2026 => "post-1-Jul-2026",
        }
    }
}

#[derive(Debug)]
pub struct Key {
    pub id: String,
    pub value: String,
    pub era: Era,
    /// The question's `topic` in `questions.json`, when it has one.
    pub family: Option<String>,
    /// Optional difficulty band (`everyday` or `hard`) from `questions.json`.
    pub difficulty: Option<Difficulty>,
    kind: Kind,
    authorities: Vec<Authority>,
    rule: Rule,
}

fn text<'a>(item: &'a Json, field: &str, at: &str) -> Result<&'a str, String> {
    item.get(field)
        .and_then(Json::as_str)
        .ok_or_else(|| format!("{at}: {field} must be text"))
}

fn items<'a>(payload: &'a Json, field: &str, at: &str) -> Result<&'a [Json], String> {
    match payload.get(field) {
        Some(Json::Array(items)) if !items.is_empty() => Ok(items),
        _ => Err(format!("{at}: {field} must be a list with entries")),
    }
}

fn date(value: &str, at: &str) -> Result<Date, String> {
    Date::fromisoformat(value).ok_or_else(|| format!("{at}: {value} is not a date"))
}

fn amount(value: &str) -> Option<Q> {
    let written = value.trim();
    let (dollar_outside, body) = match written.strip_prefix('$') {
        Some(rest) if rest.starts_with('(') => (true, rest),
        _ => (false, written),
    };
    if let Some(inner) = body.strip_prefix('(').and_then(|s| s.strip_suffix(')')) {
        let inner = inner.trim();
        if inner.starts_with(['-', '−', '(']) || (dollar_outside && inner.starts_with('$')) {
            return None;
        }
        return gate::number(inner.strip_suffix('%').unwrap_or(inner)).map(|(q, ..)| q.neg());
    }
    gate::number(written.strip_suffix('%').unwrap_or(written)).map(|(q, ..)| q)
}

fn decimal_field(item: &Json, field: &str, at: &str) -> Result<Q, String> {
    let written = text(item, field, at)?;
    amount(written).ok_or_else(|| format!("{at}: {field} {written} is not a number"))
}

/// A price or cost: a plain decimal such as `3.00`, never `3%`, `$3` or
/// `3,000`, and not negative.
fn price(item: &Json, field: &str, at: &str) -> Result<Q, String> {
    let written = text(item, field, at)?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let unsigned = written.trim().strip_prefix('-').unwrap_or(written.trim());
    let plain = match unsigned.split_once('.') {
        Some((whole, fraction)) => digits(whole) && digits(fraction),
        None => digits(unsigned),
    };
    if !plain {
        return Err(format!("{at}: {field} {written} is not a number"));
    }
    let q = decimal_field(item, field, at)?;
    if written.trim().starts_with('-') || q.less_than(&ratio(0, 1)) {
        return Err(format!("{at}: {field} must not be negative"));
    }
    Ok(q)
}

fn whole(item: &Json, field: &str, at: &str) -> Result<u32, String> {
    item.get(field)
        .and_then(json_int)
        .and_then(|n| u32::try_from(n).ok())
        .ok_or_else(|| format!("{at}: {field} must be a whole number"))
}

fn read_rule(check: &Json, at: &str) -> Result<Rule, String> {
    let rule = text(check, "rule", at)?;
    match rule {
        "source" => Ok(Rule::Source),
        "business-days" => items(check, "terms", at)?
            .iter()
            .map(|term| {
                let days = whole(term, "days", at)?;
                Ok((date(text(term, "from", at)?, at)?, i64::from(days)))
            })
            .collect::<Result<_, String>>()
            .map(Rule::BusinessDays),
        "myr" => Ok(Rule::Myr {
            principal: decimal_field(check, "principal", at)?,
            rate: decimal_field(check, "rate", at)?,
            years: whole(check, "years", at)?,
            places: whole(check, "places", at)?,
        }),
        "shortfall" => Ok(Rule::Shortfall {
            principal: decimal_field(check, "principal", at)?,
            rate: decimal_field(check, "rate", at)?,
            years: whole(check, "years", at)?,
            paid: decimal_field(check, "paid", at)?,
        }),
        "withholding" => Ok(Rule::Withholding {
            scale: text(check, "scale", at)?.to_string(),
            period: Period::read(check, at)?,
            earnings: decimal_field(check, "earnings", at)?,
            offsets: optional(check, "offsets", |_| decimal_field(check, "offsets", at))?,
            children: optional(check, "adjustment", |a| whole(a, "children", at))?,
        }),
        "levy-adjustment" => Ok(Rule::LevyAdjustment {
            scale: text(check, "scale", at)?.to_string(),
            period: Period::read(check, at)?,
            earnings: decimal_field(check, "earnings", at)?,
            children: whole(check, "children", at)?,
        }),
        "medicare-levy" => Ok(Rule::MedicareLevy {
            taxable_income: decimal_field(check, "taxable_income", at)?,
            threshold_amount: decimal_field(check, "threshold_amount", at)?,
            phase_in_limit: decimal_field(check, "phase_in_limit", at)?,
            family: optional(check, "spouse", |spouse| {
                Ok(Family {
                    threshold: decimal_field(check, "family_income_threshold", at)?,
                    spouse_income: decimal_field(spouse, "taxable_income", at)?,
                    spouse_threshold: decimal_field(spouse, "threshold_amount", at)?,
                })
            })?,
        }),
        "bracket-tax" => read_bracket_tax(check, at),
        "nes-weeks" => read_nes_weeks(check, at),
        "objection-deadline" => read_objection_deadline(check, at),
        other => Err(format!("{at}: unknown rule {other}")),
    }
}

fn read_bracket_tax(check: &Json, at: &str) -> Result<Rule, String> {
    let surcharge_rate = optional(check, "surcharge_rate", |_| {
        price(check, "surcharge_rate", at)
    })?;
    let surcharge_threshold = optional(check, "surcharge_threshold", |_| {
        price(check, "surcharge_threshold", at)
    })?;
    if surcharge_threshold.is_some() && surcharge_rate.is_none() {
        return Err(format!("{at}: surcharge_threshold requires surcharge_rate"));
    }
    Ok(Rule::BracketTax {
        base: price(check, "base", at)?,
        rate: price(check, "rate", at)?,
        value: price(check, "value", at)?,
        threshold: price(check, "threshold", at)?,
        surcharge_rate,
        surcharge_threshold,
    })
}

fn read_nes_weeks(check: &Json, at: &str) -> Result<Rule, String> {
    match text(check, "kind", at)? {
        "notice" => Ok(Rule::NesWeeks(NesRule::Notice {
            years: price(check, "years", at)?,
            age: whole(check, "age", at)?,
        })),
        "redundancy" => {
            if check.get("age").is_some() {
                return Err(format!("{at}: redundancy does not take age"));
            }
            Ok(Rule::NesWeeks(NesRule::Redundancy {
                years: whole(check, "years", at)?,
            }))
        }
        other => Err(format!("{at}: unknown nes-weeks kind {other}")),
    }
}

fn read_objection_deadline(check: &Json, at: &str) -> Result<Rule, String> {
    let notice = date(text(check, "notice", at)?, at)?;
    let years = optional(check, "years", |_| whole(check, "years", at))?;
    let days = optional(check, "days", |_| whole(check, "days", at))?;
    let span = match (years, days) {
        (Some(0), None) | (None, Some(0)) => {
            return Err(format!(
                "{at}: objection-deadline span must be greater than 0"
            ));
        }
        (Some(y), None) => DeadlineSpan::Years(y),
        (None, Some(d)) => DeadlineSpan::Days(d),
        _ => {
            return Err(format!(
                "{at}: objection-deadline needs exactly one of years or days"
            ));
        }
    };
    let weekend_roll = match check.get("weekend_roll") {
        None => true,
        Some(Json::Bool(b)) => *b,
        Some(_) => return Err(format!("{at}: weekend_roll must be a boolean")),
    };
    Ok(Rule::ObjectionDeadline {
        notice,
        span,
        weekend_roll,
    })
}

/// `read` applied to `field` when the check has it.
fn optional<T>(
    check: &Json,
    field: &str,
    read: impl FnOnce(&Json) -> Result<T, String>,
) -> Result<Option<T>, String> {
    check.get(field).map(read).transpose()
}

fn read_key(item: &Json) -> Result<Key, String> {
    let id = text(item, "id", "keys file")?.to_string();
    let at = format!("keys file {id}");
    let kind = match text(item, "kind", &at)? {
        "text" => Kind::Text,
        "number" => Kind::Number,
        other => return Err(format!("{at}: unknown kind {other}")),
    };
    let value = text(item, "value", &at)?.to_string();
    if kind == Kind::Number && amount(&value).is_none() {
        return Err(format!("{at}: value {value} is not a number"));
    }
    let authorities = items(item, "authorities", &at)?
        .iter()
        .map(|a| {
            let written = a.as_str().unwrap_or_default();
            Authority::read(written).ok_or_else(|| format!("{at}: cannot read {written}"))
        })
        .collect::<Result<_, String>>()?;
    for field in ["source", "derivation"] {
        if item.get(field).is_none() {
            return Err(format!("{at}: {field} is missing"));
        }
    }
    let era = Era::parse(text(item, "era", &at)?).map_err(|e| format!("{at}: {e}"))?;
    let check = item.get("check").ok_or(format!("{at}: check is missing"))?;
    Ok(Key {
        era,
        family: None,
        difficulty: None,
        kind,
        authorities,
        rule: read_rule(check, &at)?,
        id,
        value,
    })
}

fn read_json(root: &PyPath, rel: &str) -> Result<Json, String> {
    let body = builder::read_text(&root.join(rel)).map_err(|e| format!("{rel}: {e}"))?;
    pyjson::loads(&body).map_err(|e| format!("{rel}: {e}"))
}

fn with_canary(payload: Json, rel: &str) -> Result<Json, String> {
    match payload.get("benchmark_canary").and_then(Json::as_str) {
        Some(BENCHMARK_CANARY) => Ok(payload),
        _ => Err(format!("{rel}: benchmark_canary is missing or changed")),
    }
}

/// Read a topic's keys, refusing a set that does not answer the questions one
/// for one.
pub fn load_keys(root: &PyPath, topic: &str) -> Result<Vec<Key>, String> {
    let topic = Topic::find(topic)?;
    let (questions_file, keys_file) = (topic.file("questions.json"), topic.file("keys.json"));
    let questions = with_canary(read_json(root, &questions_file)?, &questions_file)?;
    let keys = with_canary(read_json(root, &keys_file)?, &keys_file)?;
    if keys.get("authority_rule").and_then(Json::as_str) != Some(topic.authority_rule) {
        return Err(format!("{keys_file}: authority_rule is missing or changed"));
    }
    let questions = items(&questions, "questions", &questions_file)?;
    let asked = questions
        .iter()
        .map(|q| text(q, "id", &questions_file))
        .collect::<Result<Vec<_>, _>>()?;
    let mut keys = items(&keys, "keys", &keys_file)?
        .iter()
        .map(read_key)
        .collect::<Result<Vec<_>, _>>()?;
    for (key, question) in keys.iter_mut().zip(questions) {
        key.family = match question.get("topic") {
            None => None,
            Some(_) => Some(text(question, "topic", &questions_file)?.to_string()),
        };
        key.difficulty = match question.get("difficulty") {
            None => None,
            Some(_) => {
                let raw = text(question, "difficulty", &questions_file)?;
                Some(
                    Difficulty::parse(raw)
                        .map_err(|e| format!("{questions_file} {}: {e}", key.id))?,
                )
            }
        };
    }
    let with_diff = keys.iter().filter(|k| k.difficulty.is_some()).count();
    if with_diff > 0 && with_diff < keys.len() {
        return Err(format!(
            "{questions_file}: either every question sets difficulty or none does"
        ));
    }
    let keyed: Vec<&str> = keys.iter().map(|k| k.id.as_str()).collect();
    if asked != keyed {
        return Err("the keys do not match the questions, id for id and in order".into());
    }
    if keyed.iter().collect::<HashSet<_>>().len() != keyed.len() {
        return Err("a question id appears twice".into());
    }
    Ok(keys)
}

/// The table of non-business weekdays and the dates it is complete between.
struct Calendar {
    closed: HashSet<Date>,
    from: Date,
    until: Date,
}

fn parse_calendar(payload: &Json, file: &str) -> Result<Calendar, String> {
    let closed = items(payload, "non_business_days", file)?
        .iter()
        .map(|d| date(text(d, "date", file)?, file))
        .collect::<Result<_, _>>()?;
    let bound = |field| date(text(payload, field, file)?, file);
    Ok(Calendar {
        closed,
        from: bound("complete_from")?,
        until: bound("complete_until")?,
    })
}

fn load_calendar(root: &PyPath, file: &str) -> Result<Calendar, String> {
    parse_calendar(&read_json(root, file)?, file)
}

/// `from` plus `days` business days, `from` itself never counted. A weekend is
/// closed by its ordinal, as `date.weekday()` numbers it.
fn add_business_days(from: Date, days: i64, closed: &HashSet<Date>) -> Option<Date> {
    let (mut ordinal, mut left) = (from.ordinal(), days);
    while left > 0 {
        ordinal += 1;
        let day = Date::from_ordinal(ordinal)?;
        if (ordinal + 6) % 7 < 5 && !closed.contains(&day) {
            left -= 1;
        }
    }
    Date::from_ordinal(ordinal)
}

/// `P × r ÷ (1 − (1 ÷ (1 + r))^t)`, exactly.
fn myr(principal: &Q, rate: &Q, years: u32) -> Option<Q> {
    let one = Q::new(BigInt::from(1), BigInt::from(1));
    let growth = one.add(rate, 1);
    let factor = (0..years).fold(one.clone(), |power, _| power.mul(&growth));
    principal.mul(rate).div(&one.add(&one.div(&factor)?, -1))
}

fn ratio(n: u32, d: u32) -> Q {
    Q::new(BigInt::from(n), BigInt::from(d))
}

/// `q` rounded to `places`, a half rounded up, as Schedule 1 and the levy
/// round amounts that are never negative.
fn rounded(q: &Q, places: u32) -> Option<Q> {
    amount(&gate::decimal(q, places))
}

/// Schedule 1's `x`: the period's earnings as weekly earnings in whole dollars
/// plus 99 cents. Monthly earnings ending in 33 cents gain a cent first.
fn schedule_x(period: Period, earnings: &Q) -> Q {
    let weekly = match period {
        Period::Weekly => earnings.clone(),
        Period::Fortnightly => earnings.mul(&ratio(1, 2)),
        Period::Monthly => {
            let cents = earnings.add(&earnings.floor(), -1).mul(&ratio(100, 1));
            let thirds = if cents.equals(&ratio(33, 1)) {
                earnings.add(&ratio(1, 100), 1)
            } else {
                earnings.clone()
            };
            thirds.mul(&ratio(3, 13))
        }
    };
    weekly.floor().add(&ratio(99, 100), 1)
}

/// A rounded weekly amount as the period's amount: doubled for a fortnight,
/// and for a month multiplied by 13, divided by 3 and rounded to the dollar.
fn per_period(period: Period, weekly: &Q) -> Option<Q> {
    match period {
        Period::Weekly => Some(weekly.clone()),
        Period::Fortnightly => Some(weekly.mul(&ratio(2, 1))),
        Period::Monthly => rounded(&weekly.mul(&ratio(13, 3)), 0),
    }
}

fn table<'a>(schedule: &'a Json, field: &str, entry: &str, at: &str) -> Result<&'a Json, String> {
    schedule
        .get(field)
        .and_then(|t| t.get(entry))
        .ok_or_else(|| format!("{at}: Schedule 1 has no {field} for {entry}"))
}

/// `y = ax − b` from the first row of the scale that `x` is below, rounded to
/// the dollar. A row with no coefficients withholds nothing.
fn weekly_withholding(schedule: &Json, scale: &str, x: &Q, at: &str) -> Result<Q, String> {
    let Json::Array(rows) = table(schedule, "scales", scale, at)? else {
        return Err(format!("{at}: scale {scale} must be a list"));
    };
    for row in rows {
        let below = match row.get("below") {
            Some(Json::Null) => None,
            _ => Some(decimal_field(row, "below", at)?),
        };
        if below.is_some_and(|b| !x.less_than(&b)) {
            continue;
        }
        if matches!(row.get("a"), Some(Json::Null)) {
            return Ok(ratio(0, 1));
        }
        let (a, b) = (decimal_field(row, "a", at)?, decimal_field(row, "b", at)?);
        return rounded(&a.mul(x).add(&b, -1), 0)
            .filter(|y| !y.less_than(&ratio(0, 1)))
            .ok_or(format!("{at}: y is negative"));
    }
    Err(format!(
        "{at}: no row of scale {scale} covers {}",
        gate::decimal(x, 2)
    ))
}

/// Schedule 1's weekly Medicare levy adjustment (WLA) for `x`, from the
/// scale's weekly family threshold (WFT) and shading out point (SOP).
fn weekly_levy_adjustment(
    schedule: &Json,
    scale: &str,
    x: &Q,
    children: u32,
    at: &str,
) -> Result<Q, String> {
    let parameters = table(schedule, "medicare_levy_parameters", scale, at)?;
    let get = |field| decimal_field(parameters, field, at);
    if x.less_than(&get("weekly_earnings_threshold")?) {
        return Ok(ratio(0, 1));
    }
    let family =
        get("family_threshold")?.add(&get("additional_child")?.mul(&ratio(children, 1)), 1);
    let fail = || format!("{at}: the levy adjustment cannot be worked");
    let wft = family
        .div(&get("weekly_family_threshold_divisor")?)
        .and_then(|w| rounded(&w, 2))
        .ok_or_else(fail)?;
    let (multiplier, divisor, levy) = (
        get("shading_out_point_multiplier")?,
        get("shading_out_point_divisor")?,
        get("medicare_levy")?,
    );
    let sop = wft.mul(&multiplier).div(&divisor).ok_or_else(fail)?.floor();
    let wla = if !x.less_than(&sop) {
        ratio(0, 1)
    } else if x.less_than(&get("weekly_earnings_shade_in_threshold")?) {
        x.add(&get("weekly_levy_adjustment_factor")?, -1)
            .mul(&multiplier)
    } else if x.less_than(&wft) {
        x.mul(&levy)
    } else {
        wft.mul(&levy).add(&x.add(&wft, -1).mul(&divisor), -1)
    };
    rounded(&wla, 0).ok_or_else(fail)
}

/// The levy on `income`: none up to the threshold amount (s 7(1)), at most 10%
/// of the excess up to the phase-in limit (s 7(2)), otherwise 2% (s 6(1)),
/// then reduced under s 8(1) and (2) for a married person whose spouse would
/// not be liable. A liable spouse brings in ss 8(3) and 8(4), which share the
/// reduction and pass any excess between the spouses using the spouse's own
/// levy and family income threshold; the key does not record those, so that
/// case is refused rather than worked in part. It is refused only when it
/// matters: a nil s 8(2) reduction leaves the levy as it is, and a nil levy
/// stays nil, whether or not the spouse is liable.
fn medicare_levy(
    income: &Q,
    threshold: &Q,
    phase_in: &Q,
    family: Option<&Family>,
) -> Result<Q, &'static str> {
    let two_percent = ratio(2, 100);
    let full = income.mul(&two_percent);
    let shaded = income.add(threshold, -1).mul(&ratio(1, 10));
    let levy = if !threshold.less_than(income) {
        ratio(0, 1)
    } else if !phase_in.less_than(income) && shaded.less_than(&full) {
        shaded
    } else {
        full
    };
    let Some(family) = family else {
        return Ok(levy);
    };
    let family_income = income.add(&family.spouse_income, 1);
    if !family.threshold.less_than(&family_income) {
        return Ok(ratio(0, 1));
    }
    let excess = family_income.add(&family.threshold, -1);
    let reduction = family
        .threshold
        .mul(&two_percent)
        .add(&excess.mul(&ratio(8, 100)), -1);
    let nil = ratio(0, 1);
    if !nil.less_than(&reduction) || !nil.less_than(&levy) {
        return Ok(levy);
    }
    if family.spouse_threshold.less_than(&family.spouse_income) {
        return Err(
            "the spouse would be liable, so ss 8(3) and 8(4) apply, which this rule does not work",
        );
    }
    Ok(if reduction.less_than(&levy) {
        levy.add(&reduction, -1)
    } else {
        ratio(0, 1)
    })
}

/// The published tables a topic's rules read, loaded only when a rule needs one.
struct Tables {
    calendar: Option<Calendar>,
    schedule: Option<Json>,
}

fn eval_business_days(
    calendar: &Calendar,
    terms: &[(Date, i64)],
    at: &str,
) -> Result<Option<String>, String> {
    let fail = || format!("{at}: the rule cannot be worked");
    let mut latest = None;
    for &(from, days) in terms {
        if from < calendar.from {
            return Err(format!(
                "{at}: {from:?} is before the calendar's first complete day"
            ));
        }
        let due = add_business_days(from, days, &calendar.closed).ok_or_else(fail)?;
        if due > calendar.until {
            return Err(format!(
                "{at}: {due:?} is past the calendar's last complete day"
            ));
        }
        latest = latest.max(Some(due));
    }
    Ok(latest.map(|d| d.isoformat()))
}

fn eval_shortfall(
    principal: &Q,
    rate: &Q,
    years: u32,
    paid: &Q,
    at: &str,
) -> Result<String, String> {
    let fail = || format!("{at}: the rule cannot be worked");
    let required = gate::decimal(&myr(principal, rate, years).ok_or_else(fail)?, 2);
    let required = amount(&required).ok_or_else(fail)?;
    let diff = required.add(paid, -1);
    let shortfall = if diff.less_than(&ratio(0, 1)) {
        ratio(0, 1)
    } else {
        diff
    };
    Ok(gate::decimal(&shortfall, 2))
}

fn eval_withholding(
    schedule: &Json,
    scale: &str,
    period: Period,
    earnings: &Q,
    offsets: Option<&Q>,
    children: Option<u32>,
    at: &str,
) -> Result<String, String> {
    let fail = || format!("{at}: the rule cannot be worked");
    let x = schedule_x(period, earnings);
    let gross = weekly_withholding(schedule, scale, &x, at)?;
    let mut net = per_period(period, &gross).ok_or_else(fail)?;
    if let Some(offsets) = offsets {
        if !["2", "5", "6"].contains(&scale) {
            return Err(format!(
                "{at}: Schedule 1 allows tax offsets only on scales 2, 5 and 6"
            ));
        }
        let rate = table(schedule, "offset_rates", period.name(), at)?;
        let rate = rate.as_str().and_then(amount).ok_or_else(fail)?;
        net = net.add(&rounded(&offsets.mul(&rate), 0).ok_or_else(fail)?, -1);
    }
    if let Some(children) = children {
        let wla = weekly_levy_adjustment(schedule, scale, &x, children, at)?;
        net = net.add(&per_period(period, &wla).ok_or_else(fail)?, -1);
    }
    if net.less_than(&ratio(0, 1)) {
        return Err(fail());
    }
    Ok(gate::decimal(&net, 2))
}

fn eval_levy_adjustment(
    schedule: &Json,
    scale: &str,
    period: Period,
    earnings: &Q,
    children: u32,
    at: &str,
) -> Result<String, String> {
    let fail = || format!("{at}: the rule cannot be worked");
    let x = schedule_x(period, earnings);
    let wla = weekly_levy_adjustment(schedule, scale, &x, children, at)?;
    Ok(gate::decimal(
        &per_period(period, &wla).ok_or_else(fail)?,
        2,
    ))
}

/// The value a key's rule gives, or `None` for a key not recomputed here.
fn reproduce(key: &Key, tables: &Tables) -> Result<Option<String>, String> {
    let fail = || format!("{}: the rule cannot be worked", key.id);
    let schedule = || tables.schedule.as_ref().ok_or_else(fail);
    Ok(match &key.rule {
        Rule::Source => None,
        Rule::BusinessDays(terms) => {
            let calendar = tables.calendar.as_ref().ok_or_else(fail)?;
            eval_business_days(calendar, terms, &key.id)?
        }
        Rule::Myr {
            principal,
            rate,
            years,
            places,
        } => Some(gate::decimal(
            &myr(principal, rate, *years).ok_or_else(fail)?,
            *places,
        )),
        Rule::Shortfall {
            principal,
            rate,
            years,
            paid,
        } => Some(eval_shortfall(principal, rate, *years, paid, &key.id)?),
        Rule::Withholding {
            scale,
            period,
            earnings,
            offsets,
            children,
        } => Some(eval_withholding(
            schedule()?,
            scale,
            *period,
            earnings,
            offsets.as_ref(),
            *children,
            &key.id,
        )?),
        Rule::LevyAdjustment {
            scale,
            period,
            earnings,
            children,
        } => Some(eval_levy_adjustment(
            schedule()?,
            scale,
            *period,
            earnings,
            *children,
            &key.id,
        )?),
        Rule::MedicareLevy {
            taxable_income,
            threshold_amount,
            phase_in_limit,
            family,
        } => {
            let levy = medicare_levy(
                taxable_income,
                threshold_amount,
                phase_in_limit,
                family.as_ref(),
            )
            .map_err(|why| format!("{}: {why}", key.id))?;
            Some(gate::decimal(&levy, 2))
        }
        Rule::BracketTax {
            base,
            rate,
            value,
            threshold,
            surcharge_rate,
            surcharge_threshold,
        } => Some(reproduce_bracket_tax(
            &key.id,
            base,
            rate,
            value,
            threshold,
            surcharge_rate.as_ref(),
            surcharge_threshold.as_ref(),
        )?),
        Rule::NesWeeks(rule) => Some(reproduce_nes_weeks(rule)),
        Rule::ObjectionDeadline {
            notice,
            span,
            weekend_roll,
        } => Some(reproduce_objection_deadline(
            &key.id,
            *notice,
            *span,
            *weekend_roll,
        )?),
    })
}

fn reproduce_bracket_tax(
    id: &str,
    base: &Q,
    rate: &Q,
    value: &Q,
    threshold: &Q,
    surcharge_rate: Option<&Q>,
    surcharge_threshold: Option<&Q>,
) -> Result<String, String> {
    if value.less_than(threshold) {
        return Err(format!("{id}: value is below band threshold"));
    }
    let mut total = base.add(&value.add(threshold, -1).mul(rate), 1);
    if let Some(sr) = surcharge_rate {
        let zero = ratio(0, 1);
        let s_thresh = surcharge_threshold.unwrap_or(&zero);
        if value.less_than(s_thresh) {
            return Err(format!("{id}: value is below surcharge threshold"));
        }
        total = total.add(&value.add(s_thresh, -1).mul(sr), 1);
    }
    Ok(gate::decimal(&total, 2))
}

fn reproduce_nes_weeks(rule: &NesRule) -> String {
    let weeks = match rule {
        NesRule::Notice { years, age } => {
            let base = if !ratio(1, 1).less_than(years) {
                1u32
            } else if !ratio(3, 1).less_than(years) {
                2
            } else if !ratio(5, 1).less_than(years) {
                3
            } else {
                4
            };
            let extra = u32::from(*age > 45 && !years.less_than(&ratio(2, 1)));
            base + extra
        }
        NesRule::Redundancy { years } => match *years {
            0 => 0u32,
            1 => 4,
            2 => 6,
            3 => 7,
            4 => 8,
            5 => 10,
            6 => 11,
            7 => 13,
            8 => 14,
            9 => 16,
            _ => 12,
        },
    };
    weeks.to_string()
}

fn reproduce_objection_deadline(
    id: &str,
    notice: Date,
    span: DeadlineSpan,
    weekend_roll: bool,
) -> Result<String, String> {
    let fail = || format!("{id}: date out of range");
    let mut end = match span {
        DeadlineSpan::Years(y) => {
            let target_year = i64::from(notice.year) + i64::from(y);
            let target_day = if notice.month == 2 && notice.day == 29 {
                let leap =
                    target_year % 4 == 0 && (target_year % 100 != 0 || target_year % 400 == 0);
                if leap { 29 } else { 28 }
            } else {
                i64::from(notice.day)
            };
            Date::new(target_year, i64::from(notice.month), target_day)
                .map_err(|e| format!("{id}: {e}"))?
        }
        DeadlineSpan::Days(d) => {
            Date::from_ordinal(notice.ordinal() + i64::from(d)).ok_or_else(fail)?
        }
    };
    if weekend_roll {
        let wd = (end.ordinal() + 6) % 7;
        if wd == 5 {
            end = Date::from_ordinal(end.ordinal() + 2).ok_or_else(fail)?;
        } else if wd == 6 {
            end = Date::from_ordinal(end.ordinal() + 1).ok_or_else(fail)?;
        }
    }
    Ok(format!("{:04}-{:02}-{:02}", end.year, end.month, end.day))
}

fn matches(kind: Kind, key: &str, answer: &str) -> bool {
    match kind {
        Kind::Text => key.eq_ignore_ascii_case(answer.trim()),
        Kind::Number => match (amount(key), amount(answer)) {
            (Some(a), Some(b)) => a.equals(&b),
            _ => false,
        },
    }
}

/// What `bench keys` found.
#[derive(Debug, PartialEq)]
pub struct KeyReport {
    pub computed: usize,
    /// Keys with no rule. Their sources are not read here.
    pub not_recomputed: usize,
    pub engine_checked: usize,
    pub problems: Vec<String>,
}

/// The value at `path` in a recorded engine output, in the key's form. The
/// record's own `value` plays no part, so it cannot stand in for the output.
fn engine_value(check: &Json, at: &str) -> Result<String, String> {
    let output = check
        .get("output")
        .ok_or(format!("{at}: output is missing"))?;
    let read = check.get("read").ok_or(format!("{at}: read is missing"))?;
    let Some(Json::Array(path)) = read.get("path") else {
        return Err(format!("{at}: read path must be a list"));
    };
    let found = path
        .iter()
        .try_fold(output, |here, step| match (here, step) {
            (_, Json::Str(field)) => here.get(field),
            (Json::Array(items), step) => {
                items.get(json_int(step).and_then(|i| usize::try_from(i).ok())?)
            }
            _ => None,
        })
        .ok_or(format!("{at}: nothing at the read path"))?;
    let number = || {
        found
            .as_str()
            .and_then(amount)
            .ok_or(format!("{at}: the output at the read path is not a number"))
    };
    match text(read, "form", at)? {
        "text" => found
            .as_str()
            .map(str::to_string)
            .ok_or(format!("{at}: the output at the read path is not text")),
        "percent" => Ok(gate::decimal(
            &number()?.mul(&Q::new(BigInt::from(100), BigInt::from(1))),
            2,
        )),
        "whole-dollars" => Ok(gate::decimal(&number()?, 0)),
        "none-for-year-of-loan" => {
            let refused = matches!(found, Json::Array(codes)
                if codes.iter().any(|c| c.as_str() == Some("REFUSED_YEAR_IS_YEAR_OF_LOAN")));
            if refused && matches!(output.get("myr_required"), Some(Json::Null)) {
                Ok("NONE".into())
            } else {
                Err(format!(
                    "{at}: the output does not refuse the year of the loan"
                ))
            }
        }
        other => Err(format!("{at}: unknown read form {other}")),
    }
}

/// Recompute what can be recomputed and, for a topic with engine records,
/// compare every key with the value taken from the recorded engine output. A
/// duplicate record stops the check.
pub fn check_keys(root: &PyPath, topic: &str) -> Result<KeyReport, String> {
    let keys = load_keys(root, topic)?;
    let topic = Topic::find(topic)?;
    let needs = |rule: fn(&Rule) -> bool| keys.iter().any(|k| rule(&k.rule));
    let tables = Tables {
        calendar: needs(|r| matches!(r, Rule::BusinessDays(_)))
            .then(|| load_calendar(root, &topic.file("business-days.json")))
            .transpose()?,
        schedule: needs(|r| matches!(r, Rule::Withholding { .. } | Rule::LevyAdjustment { .. }))
            .then(|| read_json(root, &topic.file("schedule-1.json")))
            .transpose()?,
    };
    let engine_file = topic.file("engine-check.json");
    let engine = topic
        .engine
        .then(|| read_json(root, &engine_file))
        .transpose()?;
    let checks = match &engine {
        Some(engine) => items(engine, "checks", &engine_file)?,
        None => &[],
    };
    let mut by_id = HashMap::with_capacity(checks.len());
    for check in checks {
        let id = text(check, "id", &engine_file)?;
        if by_id.insert(id, check).is_some() {
            return Err(format!("{engine_file}: {id} is recorded twice"));
        }
    }
    let mut report = KeyReport {
        computed: 0,
        not_recomputed: 0,
        engine_checked: 0,
        problems: Vec::new(),
    };
    for key in &keys {
        match reproduce(key, &tables)? {
            None => report.not_recomputed += 1,
            Some(value) => {
                report.computed += 1;
                if !matches(key.kind, &key.value, &value) {
                    report.problems.push(format!(
                        "{}: the key says {} and the rule gives {value}",
                        key.id, key.value
                    ));
                }
            }
        }
        if !topic.engine {
            continue;
        }
        let Some(&check) = by_id.get(key.id.as_str()) else {
            report
                .problems
                .push(format!("{}: no engine output is recorded", key.id));
            continue;
        };
        let at = format!("{engine_file} {}", key.id);
        let value = engine_value(check, &at)?;
        let stated = text(check, "value", &at)?;
        if !matches(key.kind, stated, &value) {
            report.problems.push(format!(
                "{}: the record states {stated} but its output gives {value}",
                key.id
            ));
        }
        if matches(key.kind, &key.value, &value) {
            report.engine_checked += 1;
        } else {
            report.problems.push(format!(
                "{}: the key says {} and the engine gave {value}",
                key.id, key.value
            ));
        }
    }
    Ok(report)
}

/// The value axis of one answer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    Correct,
    Wrong,
    Unanswered,
}

/// The authority axis of one answer: every citation is readable and names a
/// listed section, or some readable ones do and some do not, or those that can
/// be read all do beside one that cannot, or none does, or nothing cited can be
/// read, or nothing was.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cited {
    Right,
    Mixed,
    PartlyUnreadable,
    Wrong,
    Unreadable,
    Missing,
}

#[derive(Debug, PartialEq)]
pub struct Scored {
    pub id: String,
    pub era: Era,
    pub value: Value,
    pub cited: Cited,
    pub citations: Vec<Authority>,
    pub unreadable_citations: usize,
}

fn read_citations(written: &[&str]) -> (Vec<Authority>, usize) {
    let read: Vec<Authority> = written.iter().filter_map(|c| Authority::read(c)).collect();
    let unreadable = written.len() - read.len();
    (read, unreadable)
}

fn cited(key: &Key, written_len: usize, read: &[Authority]) -> Cited {
    let right = read
        .iter()
        .filter(|a| {
            let sec = a.section();
            key.authorities.iter().any(|k| k.section() == sec)
        })
        .count();
    if written_len == 0 {
        Cited::Missing
    } else if read.is_empty() {
        Cited::Unreadable
    } else if right == 0 {
        Cited::Wrong
    } else if right < read.len() {
        Cited::Mixed
    } else if read.len() < written_len {
        Cited::PartlyUnreadable
    } else {
        Cited::Right
    }
}

/// Mark an answers file, refusing one that names an unknown id or field.
pub fn score(keys: &[Key], answers: &Json) -> Result<Vec<Scored>, String> {
    let fail = |m: String| format!("answers file: {m}");
    let missing_answers = || fail("the 'answers' key must hold an object".into());
    let Json::Object(top) = answers else {
        return Err(missing_answers());
    };
    let Some((_, Json::Object(given))) = top.iter().find(|(field, _)| field == "answers") else {
        return Err(missing_answers());
    };
    if let Some((field, _)) = top
        .iter()
        .find(|(field, _)| field != "answers" && field != "run")
    {
        return Err(fail(format!("unknown field {field}")));
    }
    read_run(answers)?;
    if let Some((id, _)) = given
        .iter()
        .find(|(id, _)| !keys.iter().any(|k| &k.id == id))
    {
        return Err(fail(format!("unknown question {id}")));
    }
    let mut scored = Vec::new();
    for key in keys {
        let Some(answer) = answers.get("answers").and_then(|a| a.get(&key.id)) else {
            scored.push(Scored {
                id: key.id.clone(),
                era: key.era,
                value: Value::Unanswered,
                cited: Cited::Missing,
                citations: Vec::new(),
                unreadable_citations: 0,
            });
            continue;
        };
        let Json::Object(fields) = answer else {
            return Err(fail(format!("{} must be an object", key.id)));
        };
        if let Some((field, _)) = fields.iter().find(|(f, _)| {
            f != "value" && f != "authorities" && !usage::ANSWER_USAGE.contains(&f.as_str())
        }) {
            return Err(fail(format!("{}: unknown field {field}", key.id)));
        }
        usage::answer_usage(answer, &fail(key.id.clone()))?;
        let value = text(answer, "value", &fail(key.id.clone()))?;
        let written = match answer.get("authorities") {
            None => Vec::new(),
            Some(Json::Array(list)) => list
                .iter()
                .map(|a| {
                    a.as_str()
                        .ok_or(fail(format!("{}: authorities must be text", key.id)))
                })
                .collect::<Result<Vec<_>, _>>()?,
            Some(_) => return Err(fail(format!("{}: authorities must be a list", key.id))),
        };
        let (citations, unreadable_citations) = read_citations(&written);
        let mark = cited(key, written.len(), &citations);
        scored.push(Scored {
            id: key.id.clone(),
            era: key.era,
            value: if value.trim().is_empty() {
                Value::Unanswered
            } else if matches(key.kind, &key.value, value) {
                Value::Correct
            } else {
                Value::Wrong
            },
            cited: mark,
            citations,
            unreadable_citations,
        });
    }
    Ok(scored)
}

/// Score counts for one temporal era present in a scored run.
#[derive(Debug, PartialEq)]
pub struct EraSummary {
    pub era: Era,
    pub cases: usize,
    pub value_correct: usize,
    pub value_wrong: usize,
    pub unanswered: usize,
    pub correct_value_right_authority: usize,
}

/// Slice a scored run by law effective-date era, keeping only eras present in `scored`.
pub fn era_slices(scored: &[Scored]) -> Vec<EraSummary> {
    Era::ALL
        .iter()
        .filter_map(|&era| {
            let cases = scored.iter().filter(|s| s.era == era).count();
            (cases > 0).then(|| EraSummary {
                era,
                cases,
                value_correct: scored
                    .iter()
                    .filter(|s| s.era == era && s.value == Value::Correct)
                    .count(),
                value_wrong: scored
                    .iter()
                    .filter(|s| s.era == era && s.value == Value::Wrong)
                    .count(),
                unanswered: scored
                    .iter()
                    .filter(|s| s.era == era && s.value == Value::Unanswered)
                    .count(),
                correct_value_right_authority: scored
                    .iter()
                    .filter(|s| {
                        s.era == era && s.value == Value::Correct && s.cited == Cited::Right
                    })
                    .count(),
            })
        })
        .collect()
}

/// 95% Wilson score confidence interval for `hits` out of `total` trials.
/// Returns `(rate, low, high)` in `[0.0, 1.0]`, or `None` when `total == 0`.
pub fn wilson_ci95(hits: usize, total: usize) -> Option<(f64, f64, f64)> {
    if total == 0 {
        return None;
    }
    const Z: f64 = 1.959_963_984_540_054;
    let z2 = Z * Z;
    let n = total as f64;
    let p = hits as f64 / n;
    let denom = 1.0 + z2 / n;
    let centre = (p + z2 / (2.0 * n)) / denom;
    let margin = (Z / denom) * ((p * (1.0 - p) / n + z2 / (4.0 * n * n)).sqrt());
    Some((
        p,
        (centre - margin).clamp(0.0, 1.0),
        (centre + margin).clamp(0.0, 1.0),
    ))
}

fn round4(value: f64) -> f64 {
    (value * 10_000.0).round() / 10_000.0
}

/// Unlisted-citation rate against a closed authorities list, with a 95% Wilson CI.
#[derive(Debug, PartialEq)]
pub struct CitationRate {
    pub unlisted: usize,
    pub checked: usize,
    pub unreadable: usize,
    pub rate: Option<f64>,
    pub ci95_low: Option<f64>,
    pub ci95_high: Option<f64>,
}

/// Count readable citations on answered questions that are absent from `authorities`
/// (using the same containment rule as `gate --authorities`) and compute a 95% Wilson CI.
pub fn fabricated_citation_rate(
    scored: &[Scored],
    authorities: &HashSet<Authority>,
) -> CitationRate {
    let mut unlisted = 0;
    let mut checked = 0;
    let mut unreadable = 0;
    for s in scored.iter().filter(|s| s.value != Value::Unanswered) {
        unreadable += s.unreadable_citations;
        for a in &s.citations {
            checked += 1;
            if !a.is_listed(authorities) {
                unlisted += 1;
            }
        }
    }
    let (rate, ci95_low, ci95_high) = match wilson_ci95(unlisted, checked) {
        Some((r, lo, hi)) => (Some(round4(r)), Some(round4(lo)), Some(round4(hi))),
        None => (None, None, None),
    };
    CitationRate {
        unlisted,
        checked,
        unreadable,
        rate,
        ci95_low,
        ci95_high,
    }
}

fn tally(scored: &[Scored]) -> Vec<(&'static str, usize)> {
    let values = |v: Value| scored.iter().filter(|s| s.value == v).count();
    let answered = |c: Cited| {
        scored
            .iter()
            .filter(|s| s.value != Value::Unanswered && s.cited == c)
            .count()
    };
    vec![
        ("cases", scored.len()),
        ("value_correct", values(Value::Correct)),
        ("value_wrong", values(Value::Wrong)),
        ("unanswered", values(Value::Unanswered)),
        ("authority_right", answered(Cited::Right)),
        ("authority_mixed", answered(Cited::Mixed)),
        (
            "authority_partly_unreadable",
            answered(Cited::PartlyUnreadable),
        ),
        ("wrong_authority", answered(Cited::Wrong)),
        ("authority_unreadable", answered(Cited::Unreadable)),
        ("authority_missing", answered(Cited::Missing)),
        (
            "correct_value_wrong_authority",
            scored
                .iter()
                .filter(|s| s.value == Value::Correct && s.cited == Cited::Wrong)
                .count(),
        ),
        (
            "correct_value_right_authority",
            scored
                .iter()
                .filter(|s| s.value == Value::Correct && s.cited == Cited::Right)
                .count(),
        ),
    ]
}

/// What `bench compare` counts for each answer, with the scorer's meanings:
/// authority is right only on an answered question, as in `tally`.
type Measure = (&'static str, fn(&Scored) -> bool);
const MEASURES: [Measure; 5] = [
    ("value correct", |s| s.value == Value::Correct),
    ("value wrong", |s| s.value == Value::Wrong),
    ("unanswered", |s| s.value == Value::Unanswered),
    ("authority right", |s| {
        s.value != Value::Unanswered && s.cited == Cited::Right
    }),
    ("correct value and authority", |s| {
        s.value == Value::Correct && s.cited == Cited::Right
    }),
];

/// Measures a question holds only when its answer has them in every repeat,
/// so a question right in 2 of 3 repeats does not count.
const EVERY_REPEAT: [Measure; 2] = [
    ("value correct on every repeat", |s| {
        s.value == Value::Correct
    }),
    ("correct value and authority on every repeat", |s| {
        s.value == Value::Correct && s.cited == Cited::Right
    }),
];

fn on_every_repeat(runs: &[Vec<Scored>], q: usize, has: fn(&Scored) -> bool) -> bool {
    runs.iter().all(|r| has(&r[q]))
}

/// How many questions hold each `EVERY_REPEAT` measure across repeats of one
/// condition, each a list `score` returned for the same keys.
pub fn every_repeat(runs: &[Vec<Scored>]) -> Vec<(&'static str, usize)> {
    let questions = runs.first().map_or(0, Vec::len);
    EVERY_REPEAT
        .iter()
        .map(|&(measure, has)| {
            let held = (0..questions)
                .filter(|&q| on_every_repeat(runs, q, has))
                .count();
            (measure, held)
        })
        .collect()
}

/// One measure compared between conditions a and b. Each question is one
/// pair: the number of repeats in which a's answer has the measure against
/// the number in which b's does, or for an `every_repeat` measure, whether
/// a's answer has it in all of a's repeats against whether b's does.
#[derive(Debug, PartialEq)]
pub struct Paired {
    pub measure: &'static str,
    pub every_repeat: bool,
    pub a_total: usize,
    pub b_total: usize,
    pub a_higher: usize,
    pub b_higher: usize,
    pub ties: usize,
    /// The exact two-sided sign test on the untied questions, to 4 places:
    /// `p = 0.1250`, or `p < 0.0001` when that would show as 0.
    pub p: String,
}

/// The fewest untied questions whose most uneven split gives p below 0.05:
/// 5 allow 2 / 2^5 = 0.0625 at best, 6 allow 2 / 2^6 = 0.03125.
const UNTIED_FOR_P_BELOW_0_05: usize = 6;

/// The number of ways to choose `k` of `n`, and 0 when `k` exceeds `n`.
fn choose(n: usize, k: usize) -> BigInt {
    if k > n {
        return BigInt::from(0);
    }
    (0..k).fold(BigInt::from(1), |c, i| {
        c * BigInt::from(n - i) / BigInt::from(i + 1)
    })
}

/// pass^k over every question: the share that meet every criterion in all
/// `k` of `k` trials. Each answers file is one trial of every question; a
/// question it leaves out is a failed trial, as the single-trial score counts
/// it unanswered. With `n` files above `k`, a question counts C(c, k) / C(n, k)
/// for `c` passes: the chance that `k` of its trials drawn without
/// replacement all pass. `fewest_trials` and `most_trials` both equal `n`.
#[derive(Debug, PartialEq)]
pub struct PassK {
    pub k: usize,
    pub share: String,
    pub questions: usize,
    pub fewest_trials: usize,
    pub most_trials: usize,
}

/// pass^k from each file's scored answers, refusing fewer than `k` files.
pub fn pass_k(keys: &[Key], files: &[Vec<Scored>], k: usize) -> Result<PassK, String> {
    let n = files.len();
    if n < k {
        return Err(format!(
            "pass^{k} needs {k} answers files and {n} were given"
        ));
    }
    let mut sum = ratio(0, 1);
    for q in 0..keys.len() {
        let passed = files.iter().filter(|scored| strict(&scored[q])).count();
        sum = sum.add(&Q::new(choose(passed, k), choose(n, k)), 1);
    }
    Ok(PassK {
        k,
        share: gate::decimal(
            &sum.mul(&Q::new(BigInt::from(1), BigInt::from(keys.len()))),
            4,
        ),
        questions: keys.len(),
        fewest_trials: n,
        most_trials: n,
    })
}

/// The exact two-sided sign test for `a` pairs one way and `b` the other,
/// ties left out: twice the chance that `a + b` fair coin tosses split at
/// least as unevenly, and never more than 1. With no untied pair it is 1.
pub fn sign_test(a: usize, b: usize) -> String {
    let n = a + b;
    let twice_tail: BigInt = (0..=a.min(b)).map(|k| choose(n, k)).sum::<BigInt>() * 2;
    let outcomes = BigInt::from(1) << n;
    let p = Q::new(twice_tail.clone().min(outcomes.clone()), outcomes);
    match gate::decimal(&p, 4).as_str() {
        "0.0000" => "p < 0.0001".into(),
        shown => format!("p = {shown}"),
    }
}

/// Score every repeat of 2 conditions and pair them question by question.
/// Refuses a condition with no answers file, conditions with different
/// numbers of repeats, which cannot be paired, and any file the scorer
/// refuses, naming its condition and place.
pub fn compare(keys: &[Key], a: &[Json], b: &[Json]) -> Result<Vec<Paired>, String> {
    if a.is_empty() || b.is_empty() {
        return Err("each condition needs at least one answers file".into());
    }
    if a.len() != b.len() {
        return Err(format!(
            "the conditions are unpaired: a has {} repeats and b has {}",
            a.len(),
            b.len()
        ));
    }
    let scored = |side: &str, files: &[Json]| {
        files
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let place = format!("condition {side}, file {}", i + 1);
                let run = read_run(f).map_err(|e| format!("{e} ({place})"))?;
                if let Some(r) = run.filter(RunRecord::is_incomplete) {
                    let mut reasons = Vec::new();
                    if r.status.as_deref() == Some("INCOMPLETE") {
                        reasons.push("status INCOMPLETE".to_string());
                    }
                    if let Some(n) = r
                        .consecutive_errors
                        .filter(|&n| n >= MAX_CONSECUTIVE_ERRORS)
                    {
                        reasons.push(format!(
                            "consecutive_errors {n} >= {MAX_CONSECUTIVE_ERRORS}"
                        ));
                    }
                    return Err(format!(
                        "answers file: run is incomplete ({}); cannot compare incomplete runs ({place})",
                        reasons.join(", ")
                    ));
                }
                score(keys, f).map_err(|e| format!("{e} ({place})"))
            })
            .collect::<Result<Vec<_>, _>>()
    };
    let (a, b) = (scored("a", a)?, scored("b", b)?);
    let row = |measure, every_repeat, held: &dyn Fn(&[Vec<Scored>], usize) -> usize| {
        let pairs: Vec<(usize, usize)> = (0..keys.len())
            .map(|q| (held(&a, q), held(&b, q)))
            .collect();
        let a_higher = pairs.iter().filter(|(x, y)| x > y).count();
        let b_higher = pairs.iter().filter(|(x, y)| x < y).count();
        Paired {
            measure,
            every_repeat,
            a_total: pairs.iter().map(|p| p.0).sum(),
            b_total: pairs.iter().map(|p| p.1).sum(),
            a_higher,
            b_higher,
            ties: pairs.len() - a_higher - b_higher,
            p: sign_test(a_higher, b_higher),
        }
    };
    let mut rows: Vec<Paired> = MEASURES
        .iter()
        .map(|&(measure, has)| {
            row(measure, false, &|runs, q| {
                runs.iter().filter(|r| has(&r[q])).count()
            })
        })
        .collect();
    // With one repeat each, every repeat is the one answer: the rows above.
    if a.len() > 1 {
        rows.extend(EVERY_REPEAT.iter().map(|&(measure, has)| {
            row(measure, true, &|runs, q| {
                usize::from(on_every_repeat(runs, q, has))
            })
        }));
    }
    Ok(rows)
}

const ESTIMATE_CAVEAT: &str = "Token counts use a 4-character-per-token approximation; actual spend varies by tokeniser, prompt caching and reasoning/thinking tokens.";

/// Configured model pricing in USD per million input and output tokens.
#[derive(Debug)]
pub struct ModelPrice {
    pub name: String,
    input_per_million: Q,
    output_per_million: Q,
}

/// A pricing file: each model's rates, and the date they were read when the
/// file gives one.
#[derive(Debug)]
pub struct Pricing {
    pub as_of: Option<Date>,
    pub models: Vec<ModelPrice>,
}

/// Read a pricing JSON file: `{"as_of": "2026-11-29", "models": [{"name": "...", "input_per_million": "3.00", "output_per_million": "15.00"}]}`.
pub fn load_pricing(body: &str) -> Result<Pricing, String> {
    let fail = |m: String| format!("pricing file: {m}");
    let payload = pyjson::loads(body).map_err(|e| fail(format!("not valid JSON ({e})")))?;
    let Json::Object(top) = &payload else {
        return Err(fail("top level must be an object".into()));
    };
    if let Some((key, _)) = top.iter().find(|(k, _)| k != "models" && k != "as_of") {
        return Err(fail(format!(
            "unknown key {key}; the keys are 'as_of' and 'models'"
        )));
    }
    let as_of = match payload.get("as_of") {
        None => None,
        Some(_) => Some(date(
            text(&payload, "as_of", "pricing file")?,
            "pricing file: as_of",
        )?),
    };
    let rows = items(&payload, "models", "pricing file")?;
    let mut seen = HashSet::new();
    let models = rows
        .iter()
        .map(|row| {
            let Json::Object(fields) = row else {
                return Err(fail("each model must be an object".into()));
            };
            if let Some((k, _)) = fields.iter().find(|(k, _)| {
                !["name", "input_per_million", "output_per_million"].contains(&k.as_str())
            }) {
                return Err(fail(format!("unknown field {k}")));
            }
            let name = text(row, "name", "pricing file")?.trim().to_string();
            if name.is_empty() {
                return Err(fail("model name must not be empty".into()));
            }
            if !seen.insert(name.clone()) {
                return Err(fail(format!("duplicate model {name}")));
            }
            let at = format!("pricing file {name}");
            Ok(ModelPrice {
                input_per_million: price(row, "input_per_million", &at)?,
                output_per_million: price(row, "output_per_million", &at)?,
                name,
            })
        })
        .collect::<Result<_, _>>()?;
    Ok(Pricing { as_of, models })
}

/// Estimated USD spend for one configured model.
#[derive(Debug, PartialEq)]
pub struct ModelEstimate {
    pub name: String,
    pub input_usd: String,
    pub output_usd: String,
    pub total_usd: String,
}

/// Offline pre-run token and optional USD cost estimate for a benchmark subset.
#[derive(Debug, PartialEq)]
pub struct EstimateReport {
    pub topic: String,
    pub cases: usize,
    pub reps: u32,
    pub with_guide: bool,
    pub output_tokens_per_case: u32,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub total_tokens: u64,
    pub models: Vec<ModelEstimate>,
    pub total_usd: Option<String>,
    pub budget_usd: Option<String>,
    pub within_budget: Option<bool>,
}

/// Options for offline pre-run cost estimation.
///
/// When `budget_usd` is supplied, it checks the exact rational combined cost
/// across selected models (`--models model-a` checks `model-a`,
/// `--models model-a,model-b` checks their combined estimate and omitting
/// `--models` checks every configured model in `--pricing`). This is an
/// estimated spending ceiling only, not an API-enforced spend limit.
pub struct EstimateOptions<'a> {
    pub topic: &'a str,
    pub era: Option<Era>,
    pub cases: &'a [String],
    pub reps: u32,
    pub output_tokens: u32,
    pub with_guide: bool,
    pub pricing: Option<&'a Pricing>,
    pub models: &'a [String],
    pub budget_usd: Option<&'a str>,
}

fn parse_budget_usd(raw: &str) -> Result<(Q, String), String> {
    let trimmed = raw.trim();
    let body = trimmed.strip_prefix('$').unwrap_or(trimmed);
    let (whole, frac) = match body.split_once('.') {
        Some((w, f)) => (w, Some(f)),
        None => (body, None),
    };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let valid_whole = if whole.contains(',') {
        let mut groups = whole.split(',');
        let first = groups.next().expect("non-empty split");
        (1..=3).contains(&first.len())
            && first.bytes().all(|b| b.is_ascii_digit())
            && groups.all(|g| g.len() == 3 && g.bytes().all(|b| b.is_ascii_digit()))
    } else {
        digits(whole)
    };
    let valid_frac = frac.is_none_or(digits);
    if !valid_whole || !valid_frac {
        return Err(format!(
            "--budget-usd {raw} must be a non-negative USD amount (optional leading $, valid comma grouping, no %)"
        ));
    }
    let plain = body.replace(',', "");
    let (q, _, _) = gate::number(&plain).expect("validated decimal");
    Ok((q, plain))
}

fn price_models(
    table: &[ModelPrice],
    requested: &[String],
    input_tokens: u64,
    output_tokens: u64,
) -> Result<(Vec<ModelEstimate>, Option<String>, Q), String> {
    let chosen: Vec<&ModelPrice> = if requested.is_empty() {
        table.iter().collect()
    } else {
        let mut seen = HashSet::new();
        requested
            .iter()
            .map(|name| {
                if !seen.insert(name.as_str()) {
                    return Err(format!("model {name} is listed more than once"));
                }
                table
                    .iter()
                    .find(|m| &m.name == name)
                    .ok_or_else(|| format!("unknown model {name}"))
            })
            .collect::<Result<Vec<_>, _>>()?
    };
    let cost =
        |tokens: u64, rate: &Q| Q::new(BigInt::from(tokens), BigInt::from(1_000_000)).mul(rate);
    let mut grand_total = ratio(0, 1);
    let mut models = Vec::with_capacity(chosen.len());
    for m in chosen {
        let in_usd = cost(input_tokens, &m.input_per_million);
        let out_usd = cost(output_tokens, &m.output_per_million);
        let sum = in_usd.add(&out_usd, 1);
        grand_total = grand_total.add(&sum, 1);
        models.push(ModelEstimate {
            name: m.name.clone(),
            input_usd: gate::decimal(&in_usd, 4),
            output_usd: gate::decimal(&out_usd, 4),
            total_usd: gate::decimal(&sum, 4),
        });
    }
    let total_usd = (!models.is_empty()).then(|| gate::decimal(&grand_total, 4));
    Ok((models, total_usd, grand_total))
}

/// Estimate offline token counts and optional USD cost across selected cases and configured models.
pub fn estimate(root: &PyPath, opts: &EstimateOptions<'_>) -> Result<EstimateReport, String> {
    if opts.reps == 0 {
        return Err("reps must be at least 1".into());
    }
    if opts.output_tokens == 0 {
        return Err("output-tokens must be at least 1".into());
    }
    if !opts.models.is_empty() && opts.pricing.is_none() {
        return Err("--models requires --pricing".into());
    }
    if opts.budget_usd.is_some() && opts.pricing.is_none() {
        return Err("--budget-usd requires --pricing".into());
    }
    let parsed_budget = opts.budget_usd.map(parse_budget_usd).transpose()?;
    let keys = load_keys(root, opts.topic)?;
    let topic = Topic::find(opts.topic)?;
    let questions_file = topic.file("questions.json");
    let questions_json = read_json(root, &questions_file)?;
    let instructions = text(&questions_json, "instructions", &questions_file)?;
    let question_rows = items(&questions_json, "questions", &questions_file)?;
    let mut selected_ids = HashSet::new();
    for id in opts.cases {
        if !keys.iter().any(|k| &k.id == id) {
            return Err(format!("unknown question {id}"));
        }
        if !selected_ids.insert(id.as_str()) {
            return Err(format!("question {id} is listed more than once"));
        }
    }
    let guide_chars = if opts.with_guide {
        builder::read_text(&root.join("drdebits.md"))
            .map_err(|e| format!("drdebits.md: {e}"))?
            .chars()
            .count()
    } else {
        0
    };
    let base_chars = instructions.chars().count() + guide_chars + 2;
    let mut cases = 0usize;
    let mut per_rep_input = 0u64;
    for (key, row) in keys.iter().zip(question_rows) {
        if opts.era.is_some_and(|e| key.era != e)
            || (!selected_ids.is_empty() && !selected_ids.contains(key.id.as_str()))
        {
            continue;
        }
        let prompt_chars = base_chars
            + text(row, "question", &questions_file)?.chars().count()
            + text(row, "answer_format", &questions_file)?.chars().count();
        per_rep_input += prompt_chars.div_ceil(4) as u64;
        cases += 1;
    }
    if cases == 0 {
        return Err("no questions match the selected filters".into());
    }
    let reps = u64::from(opts.reps);
    let overflow = || "token estimate overflowed u64".to_string();
    let input_tokens = per_rep_input.checked_mul(reps).ok_or_else(overflow)?;
    let output_tokens = (cases as u64)
        .checked_mul(u64::from(opts.output_tokens))
        .and_then(|n| n.checked_mul(reps))
        .ok_or_else(overflow)?;
    let total_tokens = input_tokens
        .checked_add(output_tokens)
        .ok_or_else(overflow)?;
    let (models, total_usd, grand_total) = match opts.pricing {
        Some(table) => price_models(&table.models, opts.models, input_tokens, output_tokens)?,
        None => (Vec::new(), None, ratio(0, 1)),
    };
    let (budget_usd, within_budget) = match parsed_budget {
        Some((limit, plain)) => (Some(plain), Some(!limit.less_than(&grand_total))),
        None => (None, None),
    };
    Ok(EstimateReport {
        topic: opts.topic.to_string(),
        cases,
        reps: opts.reps,
        with_guide: opts.with_guide,
        output_tokens_per_case: opts.output_tokens,
        input_tokens,
        output_tokens,
        total_tokens,
        models,
        total_usd,
        budget_usd,
        within_budget,
    })
}

#[derive(clap::Args)]
struct EstimateArgs {
    /// Limit to questions in this era (pre-2025, 2025-26 or post-1-Jul-2026).
    #[arg(long)]
    era: Option<String>,
    /// Limit to specific question ids (comma-separated or repeated).
    #[arg(long = "cases", value_delimiter = ',')]
    cases: Vec<String>,
    /// Number of repeats per question.
    #[arg(long, default_value_t = 1)]
    reps: u32,
    /// Estimated output tokens per question.
    #[arg(long, default_value_t = 350)]
    output_tokens: u32,
    /// Include drdebits.md in each question's input token estimate.
    #[arg(long)]
    with_guide: bool,
    /// A JSON pricing file mapping configured models to USD rates per million tokens.
    #[arg(long)]
    pricing: Option<String>,
    /// Configured model names from `--pricing` to estimate (comma-separated or repeated).
    #[arg(long, value_delimiter = ',')]
    models: Vec<String>,
    /// Estimated USD ceiling across selected models (requires `--pricing`).
    /// Checks one model when `--models` names one, or the combined estimate
    /// across selected/all configured models otherwise. Exits 1 when exceeded.
    #[arg(long, value_name = "USD", allow_hyphen_values = true)]
    budget_usd: Option<String>,
    /// Print the estimate as JSON.
    #[arg(long)]
    json: bool,
}

#[derive(clap::Args)]
pub struct Args {
    /// The benchmark folder under `benchmarks/`: payday-div7a, payg-medicare
    /// or state-revenue-employment.
    #[arg(long, global = true, default_value = DEFAULT_TOPIC)]
    topic: String,
    #[command(subcommand)]
    command: Command,
}

#[derive(clap::Subcommand)]
enum Command {
    /// Recompute the keys and compare them with any recorded engine output.
    Keys,
    /// Mark a JSON answers file on value and authority, or several repeats
    /// of one condition with the questions right on every repeat.
    Score {
        /// The answers file, or one file per repeat.
        #[arg(required = true)]
        answers: Vec<String>,
        /// A JSON authorities file in the form `gate --authorities` reads;
        /// reports `fabricated_citation_rate` with a 95% Wilson CI.
        #[arg(long)]
        authorities: Option<String>,
        /// Print each question's marks and the totals as JSON.
        #[arg(long)]
        json: bool,
        /// Report pass^K: the share of questions meeting every criterion in
        /// all K trials, where each answers file is one trial.
        #[arg(long, value_name = "K", value_parser = clap::value_parser!(u32).range(1..))]
        pass_k: Option<u32>,
    },
    /// Compare 2 conditions question by question across equal repeats, with
    /// an exact two-sided sign test on each measure.
    Compare {
        /// Condition a's answers files, one per repeat.
        #[arg(long = "a", num_args = 1.., required = true)]
        a: Vec<String>,
        /// Condition b's answers files, one per repeat, as many as a's.
        #[arg(long = "b", num_args = 1.., required = true)]
        b: Vec<String>,
        /// Print each answer's cost and latency and each condition's totals,
        /// from the token counts and `latency_ms` each answer records.
        #[arg(long)]
        usage: bool,
        /// A dated JSON pricing file, as `estimate --pricing` reads with an
        /// `as_of` date, that prices each file's `run.model`.
        #[arg(long, requires = "usage")]
        pricing: Option<String>,
    },
    /// Estimate offline token counts and optional USD cost before running a model.
    Estimate(EstimateArgs),
    /// Report strict and partial pass rates, topic and difficulty slices,
    /// unstable questions, recorded cost per passed task, elapsed latency,
    /// the accuracy against cost frontier and saturated questions across
    /// answers files grouped by `run.model`.
    Runs {
        /// The answers files: repeats of one condition share a `run.model`.
        #[arg(required = true)]
        answers: Vec<String>,
        /// Print the report as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Run the offline 6-strategy adversarial selftest across every published
    /// topic and key. Tests the scorer implementation, not model quality or
    /// legal correctness of keys.
    Selftest {
        /// Print the selftest report as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Verify and list every SHA-256 attested rate and calendar schedule in
    /// `benchmarks/schedules.json` for the `guide-plus-calculator` arm.
    Schedules {
        /// Print the verified schedule manifest as JSON.
        #[arg(long)]
        json: bool,
    },
    /// Evaluate one answer-free calculation against the SHA-256 attested
    /// schedules in `benchmarks/schedules.json`. Reads a JSON request file or
    /// `-` for standard input; never reads `keys.json` or `questions.json`.
    Calc {
        /// Path to the JSON request file, or `-` to read from standard input.
        request: String,
        /// Print the verified calculation output as JSON.
        #[arg(long)]
        json: bool,
    },
}

fn run_keys(root: &PyPath, topic: &str) -> Result<u8, String> {
    let report = check_keys(root, topic)?;
    for problem in &report.problems {
        errln!("bench keys: {problem}");
    }
    if !report.problems.is_empty() {
        return Ok(EXIT_MISMATCH);
    }
    let engine = if Topic::find(topic)?.engine {
        format!(
            ", {} agree with the recorded engine output",
            report.engine_checked
        )
    } else {
        String::new()
    };
    outln!(
        "bench keys: {} recomputed, {} source-derived keys not independently recomputed{engine}",
        report.computed,
        report.not_recomputed,
    );
    Ok(EXIT_OK)
}

/// Read an answers file, refusing one whose `run.topic` names another topic,
/// so a file is never marked against another benchmark's keys.
fn read_answers(path: &str, topic: &str) -> Result<Json, String> {
    let body = builder::read_text(&PyPath::new(path)).map_err(|e| format!("answers file: {e}"))?;
    let answers = pyjson::loads(&body).map_err(|e| format!("answers file: {e}"))?;
    match answers
        .get("run")
        .and_then(|run| run.get("topic"))
        .and_then(Json::as_str)
    {
        Some(recorded) if recorded != topic => Err(format!(
            "answers file: run: topic {recorded} is not the topic being scored, {topic}"
        )),
        _ => Ok(answers),
    }
}

/// Refuse a file given twice: each answers file is one repeat. The same file
/// under 2 spellings, such as `x.json` and `./x.json`, is still one file; a
/// path that does not resolve fails when it is read.
fn once_each<'a>(mut paths: impl Iterator<Item = &'a String>) -> Result<(), String> {
    let mut seen = HashSet::new();
    let file = |p: &String| std::fs::canonicalize(p).unwrap_or_else(|_| p.into());
    match paths.find(|p| !seen.insert(file(p))) {
        Some(twice) => Err(format!(
            "{twice} is given more than once: each answers file is one repeat of one condition"
        )),
        None => Ok(()),
    }
}

fn citation_rate_json(rate: Option<&CitationRate>) -> Json {
    let Some(r) = rate else {
        return Json::Null;
    };
    let int = |n: usize| Json::Int(BigInt::from(n));
    let float = |v: Option<f64>| v.map_or(Json::Null, Json::Float);
    Json::Object(vec![
        ("unlisted".into(), int(r.unlisted)),
        ("checked".into(), int(r.checked)),
        ("unreadable".into(), int(r.unreadable)),
        ("rate".into(), float(r.rate)),
        ("ci95_low".into(), float(r.ci95_low)),
        ("ci95_high".into(), float(r.ci95_high)),
        ("method".into(), Json::str_obj("wilson_95")),
    ])
}

fn slice_json(label_key: &str, slices: &[Slice]) -> Json {
    let int = |n: usize| Json::Int(BigInt::from(n));
    Json::Array(
        slices
            .iter()
            .map(|s| {
                Json::Object(vec![
                    (label_key.into(), Json::str_obj(&s.name)),
                    ("questions".into(), int(s.questions)),
                    ("answers".into(), int(s.answers)),
                    ("strict_passed".into(), int(s.strict_passed)),
                    ("criteria_met".into(), int(s.criteria_met)),
                    ("value_correct".into(), int(s.value_correct)),
                    ("value_wrong".into(), int(s.value_wrong)),
                    ("unanswered".into(), int(s.unanswered)),
                ])
            })
            .collect(),
    )
}

fn family_json(families: &[Slice]) -> Json {
    slice_json("family", families)
}

fn difficulty_json(slices: &[Slice]) -> Json {
    slice_json("difficulty", slices)
}

/// The strict pass and partial credit counts and rates for some answers.
fn rates_json(answers: usize, strict_passed: usize, criteria_met: usize) -> Vec<(String, Json)> {
    let int = |n: usize| Json::Int(BigInt::from(n));
    vec![
        (
            "strict_pass".into(),
            Json::Object(vec![
                ("passed".into(), int(strict_passed)),
                ("answers".into(), int(answers)),
                ("rate".into(), Json::str_obj(&share(strict_passed, answers))),
            ]),
        ),
        (
            "partial_credit".into(),
            Json::Object(vec![
                ("criteria_met".into(), int(criteria_met)),
                ("criteria_possible".into(), int(2 * answers)),
                (
                    "rate".into(),
                    Json::str_obj(&share(criteria_met, 2 * answers)),
                ),
            ]),
        ),
    ]
}

/// `n/d (rate%)`, the rate to 2 places.
fn percent(n: usize, d: usize) -> String {
    let rate = Q::new(BigInt::from(n * 100), BigInt::from(d.max(1)));
    format!("{n}/{d} ({}%)", gate::decimal(&rate, 2))
}

fn rate_lines(answers: usize, strict_passed: usize, criteria_met: usize, families: &[Slice]) {
    outln!(
        "strict pass: {} answers met every criterion",
        percent(strict_passed, answers)
    );
    outln!(
        "partial credit: {} criteria met",
        percent(criteria_met, 2 * answers)
    );
    for f in families {
        outln!(
            "family {}: {} strict, {} criteria",
            f.name,
            percent(f.strict_passed, f.answers),
            percent(f.criteria_met, 2 * f.answers),
        );
    }
}

fn score_json(
    keys: &[Key],
    totals: &[(&str, usize)],
    scored: &[Scored],
    citation_rate: Option<&CitationRate>,
) -> Vec<(String, Json)> {
    let int = |n: usize| Json::Int(BigInt::from(n));
    let word = |m: String| Json::Str(m.to_lowercase());
    let eras = era_slices(scored)
        .into_iter()
        .map(|slice| {
            (
                slice.era.as_str().to_string(),
                Json::Object(vec![
                    ("cases".into(), int(slice.cases)),
                    ("value_correct".into(), int(slice.value_correct)),
                    ("value_wrong".into(), int(slice.value_wrong)),
                    ("unanswered".into(), int(slice.unanswered)),
                    (
                        "correct_value_right_authority".into(),
                        int(slice.correct_value_right_authority),
                    ),
                ]),
            )
        })
        .collect();
    let diff_slices = difficulties(keys, &[scored]);
    let mut fields: Vec<(String, Json)> = vec![
        (
            "totals".into(),
            Json::Object(
                totals
                    .iter()
                    .map(|(k, v)| (k.to_string(), int(*v)))
                    .collect(),
            ),
        ),
        ("eras".into(), Json::Object(eras)),
    ];
    fields.extend(rates_json(
        scored.len(),
        scored.iter().filter(|s| strict(s)).count(),
        scored.iter().map(criteria).sum(),
    ));
    fields.push(("families".into(), family_json(&families(keys, &[scored]))));
    if !diff_slices.is_empty() {
        fields.push(("difficulties".into(), difficulty_json(&diff_slices)));
    }
    fields.extend([
        (
            "fabricated_citation_rate".into(),
            citation_rate_json(citation_rate),
        ),
        (
            "questions".into(),
            Json::Array(
                scored
                    .iter()
                    .map(|s| {
                        Json::Object(vec![
                            ("id".into(), Json::str_obj(&s.id)),
                            ("era".into(), Json::str_obj(s.era.as_str())),
                            ("value".into(), word(format!("{:?}", s.value))),
                            ("authority".into(), word(format!("{:?}", s.cited))),
                        ])
                    })
                    .collect(),
            ),
        ),
    ]);
    fields
}

/// One file prints its totals, as it always has. Several print each
/// repeat's totals under its file, then the questions right on every repeat.
fn run_score(
    root: &PyPath,
    topic: &str,
    paths: &[String],
    authorities: Option<&str>,
    json: bool,
    k: Option<u32>,
) -> Result<u8, String> {
    let keys = load_keys(root, topic)?;
    once_each(paths.iter())?;
    let corpus = gate::load_list(authorities, "authorities", gate::load_authorities)?;
    let runs = paths
        .iter()
        .map(|p| {
            let scored = read_answers(p, topic).and_then(|a| score(&keys, &a));
            match paths {
                [_] => scored,
                _ => scored.map_err(|e| format!("{e} ({p})")),
            }
        })
        .collect::<Result<Vec<Vec<Scored>>, _>>()?;
    let passed = k.map(|k| pass_k(&keys, &runs, k as usize)).transpose()?;
    let tallies: Vec<_> = runs.iter().map(|s| tally(s)).collect();
    let rates: Vec<Option<CitationRate>> = runs
        .iter()
        .map(|s| {
            corpus
                .as_ref()
                .map(|list| fabricated_citation_rate(s, list))
        })
        .collect();
    let held = every_repeat(&runs);
    let int = |n: usize| Json::Int(BigInt::from(n));
    if json {
        let mut payload = if let [scored] = &runs[..] {
            score_json(&keys, &tallies[0], scored, rates[0].as_ref())
        } else {
            let repeats =
                paths
                    .iter()
                    .zip(&tallies)
                    .zip(&runs)
                    .zip(&rates)
                    .map(|(((p, t), s), r)| {
                        let mut run = vec![("file".to_string(), Json::str_obj(p))];
                        run.extend(score_json(&keys, t, s, r.as_ref()));
                        Json::Object(run)
                    });
            let mut every = vec![("repeats".to_string(), int(runs.len()))];
            every.extend(held.iter().map(|(m, n)| (m.replace(' ', "_"), int(*n))));
            vec![
                ("repeats".into(), Json::Array(repeats.collect())),
                ("every_repeat".into(), Json::Object(every)),
            ]
        };
        if let Some(p) = &passed {
            payload.push((
                "pass_k".into(),
                Json::Object(vec![
                    ("k".into(), int(p.k)),
                    ("share".into(), Json::str_obj(&p.share)),
                    ("questions".into(), int(p.questions)),
                    ("fewest_trials".into(), int(p.fewest_trials)),
                    ("most_trials".into(), int(p.most_trials)),
                ]),
            ));
        }
        outln!("{}", pyjson::dumps(&Json::Object(payload), false));
        return Ok(EXIT_OK);
    }
    for (i, (((path, totals), scored), rate)) in paths
        .iter()
        .zip(&tallies)
        .zip(&runs)
        .zip(&rates)
        .enumerate()
    {
        if runs.len() > 1 {
            outln!("repeat {}: {path}", i + 1);
        }
        for (label, count) in totals {
            outln!("{}: {count}", label.replace('_', " "));
        }
        for slice in era_slices(scored) {
            outln!(
                "era {}: {}/{} value correct, {}/{} value wrong, {}/{} unanswered, {}/{} correct value and authority",
                slice.era.as_str(),
                slice.value_correct,
                slice.cases,
                slice.value_wrong,
                slice.cases,
                slice.unanswered,
                slice.cases,
                slice.correct_value_right_authority,
                slice.cases,
            );
        }
        rate_lines(
            scored.len(),
            scored.iter().filter(|s| strict(s)).count(),
            scored.iter().map(criteria).sum(),
            &families(&keys, &[scored]),
        );
        for d in difficulties(&keys, &[scored]) {
            outln!(
                "difficulty {}: {} strict, {} criteria",
                d.name,
                percent(d.strict_passed, d.answers),
                percent(d.criteria_met, 2 * d.answers),
            );
        }
        if let Some(r) = rate {
            match (r.rate, r.ci95_low, r.ci95_high) {
                (Some(p), Some(lo), Some(hi)) => outln!(
                    "fabricated citation rate: {}/{} ({:.2}%, 95% Wilson CI {:.2}% to {:.2}%; {} unreadable)",
                    r.unlisted,
                    r.checked,
                    p * 100.0,
                    lo * 100.0,
                    hi * 100.0,
                    r.unreadable,
                ),
                _ => outln!(
                    "fabricated citation rate: n/a (0 readable citations; {} unreadable)",
                    r.unreadable,
                ),
            }
        }
    }
    if runs.len() > 1 {
        outln!("across {} repeats of {} questions:", runs.len(), keys.len());
        for (measure, count) in &held {
            outln!("{measure}: {count}");
        }
    }
    if let Some(p) = &passed {
        let n = p.most_trials;
        let count = |n: usize| match n {
            1 => "1 trial".to_string(),
            _ => format!("{n} trials"),
        };
        let trials = match p.k {
            _ if n == p.k => format!("{} of each question", count(n)),
            1 => format!(
                "{} of each question; each question counts each of its trials",
                count(n)
            ),
            k => format!(
                "{} of each question; each question counts every set of {k} of its trials",
                count(n)
            ),
        };
        let all = match p.k {
            1 => "1 trial".to_string(),
            k => format!("all {k} trials"),
        };
        outln!(
            "pass^{}: {} of {} questions met every criterion in {all} ({trials})",
            p.k,
            p.share,
            p.questions
        );
    }
    Ok(EXIT_OK)
}

fn estimate_json(report: &EstimateReport) -> Json {
    let int = |n: u64| Json::Int(BigInt::from(n));
    let models = report
        .models
        .iter()
        .map(|m| {
            Json::Object(vec![
                ("name".into(), Json::str_obj(&m.name)),
                ("input_usd".into(), Json::str_obj(&m.input_usd)),
                ("output_usd".into(), Json::str_obj(&m.output_usd)),
                ("total_usd".into(), Json::str_obj(&m.total_usd)),
            ])
        })
        .collect();
    Json::Object(vec![
        ("topic".into(), Json::str_obj(&report.topic)),
        ("cases".into(), int(report.cases as u64)),
        ("reps".into(), int(u64::from(report.reps))),
        ("with_guide".into(), Json::Bool(report.with_guide)),
        (
            "output_tokens_per_case".into(),
            int(u64::from(report.output_tokens_per_case)),
        ),
        ("input_tokens".into(), int(report.input_tokens)),
        ("output_tokens".into(), int(report.output_tokens)),
        ("total_tokens".into(), int(report.total_tokens)),
        ("models".into(), Json::Array(models)),
        (
            "total_usd".into(),
            report
                .total_usd
                .as_deref()
                .map_or(Json::Null, Json::str_obj),
        ),
        (
            "budget_usd".into(),
            report
                .budget_usd
                .as_deref()
                .map_or(Json::Null, Json::str_obj),
        ),
        (
            "within_budget".into(),
            report.within_budget.map_or(Json::Null, Json::Bool),
        ),
        ("caveat".into(), Json::str_obj(ESTIMATE_CAVEAT)),
    ])
}

fn run_estimate(root: &PyPath, topic: &str, args: &EstimateArgs) -> Result<u8, String> {
    let era = args.era.as_deref().map(Era::parse).transpose()?;
    let loaded_pricing = gate::load_list(args.pricing.as_deref(), "pricing", load_pricing)?;
    let report = estimate(
        root,
        &EstimateOptions {
            topic,
            era,
            cases: &args.cases,
            reps: args.reps,
            output_tokens: args.output_tokens,
            with_guide: args.with_guide,
            pricing: loaded_pricing.as_ref(),
            models: &args.models,
            budget_usd: args.budget_usd.as_deref(),
        },
    )?;
    let exit = if report.within_budget == Some(false) {
        EXIT_MISMATCH
    } else {
        EXIT_OK
    };
    if args.json {
        outln!("{}", pyjson::dumps(&estimate_json(&report), false));
        return Ok(exit);
    }
    let guide = if report.with_guide {
        "guide included"
    } else {
        "guide excluded"
    };
    outln!(
        "bench estimate: {} question(s) (topic {}), {} repeat(s), {guide}",
        report.cases,
        report.topic,
        report.reps,
    );
    outln!("estimated input tokens: {}", report.input_tokens);
    outln!(
        "estimated output tokens: {} ({} per question)",
        report.output_tokens,
        report.output_tokens_per_case,
    );
    outln!("estimated total tokens: {}", report.total_tokens);
    for m in &report.models {
        outln!(
            "model {}: ${} USD (input ${}, output ${})",
            m.name,
            m.total_usd,
            m.input_usd,
            m.output_usd,
        );
    }
    match &report.total_usd {
        Some(total) => outln!(
            "combined total across {} model(s): ${total} USD",
            report.models.len()
        ),
        None => outln!("note: pass --pricing FILE to estimate USD cost across configured models"),
    }
    if let (Some(budget), Some(within)) = (&report.budget_usd, report.within_budget) {
        let status = if within {
            "within budget"
        } else {
            "exceeds budget"
        };
        outln!("budget ceiling: ${budget} USD ({status}; combined across selected models)");
    }
    outln!("note: {ESTIMATE_CAVEAT}");
    Ok(exit)
}

fn run_compare(
    root: &PyPath,
    topic: &str,
    a: &[String],
    b: &[String],
    usage: bool,
    pricing: Option<&str>,
) -> Result<u8, String> {
    let keys = load_keys(root, topic)?;
    once_each(a.iter().chain(b))?;
    let pricing = gate::load_list(pricing, "pricing", load_pricing)?;
    let dated = match &pricing {
        Some(Pricing { as_of: None, .. }) => {
            return Err(
                "pricing file: as_of is needed for bench compare: the date the prices were read"
                    .into(),
            );
        }
        Some(Pricing {
            as_of: Some(day), ..
        }) => format!("prices as of {} from the pricing file", day.isoformat()),
        None => "no pricing file".into(),
    };
    let read = |side: &str, paths: &[String]| {
        paths
            .iter()
            .map(|p| read_answers(p, topic).map_err(|e| format!("{e} (condition {side}, {p})")))
            .collect::<Result<Vec<_>, _>>()
    };
    let (a_files, b_files) = (read("a", a)?, read("b", b)?);
    let paired = compare(&keys, &a_files, &b_files)?;
    let repeats = a.len();
    let mean = |total: usize| gate::decimal(&Q::new(BigInt::from(total), BigInt::from(repeats)), 2);
    outln!(
        "bench compare: {} questions paired by question; answers files per condition: {repeats}",
        keys.len()
    );
    for m in &paired {
        let few = if m.a_higher + m.b_higher < UNTIED_FOR_P_BELOW_0_05 {
            "; too few untied questions for any split to give p below 0.05"
        } else {
            ""
        };
        let totals = if m.every_repeat {
            format!(
                "a {}, b {} of {} questions",
                m.a_total,
                m.b_total,
                keys.len()
            )
        } else {
            format!(
                "a {} (mean {}), b {} (mean {})",
                m.a_total,
                mean(m.a_total),
                m.b_total,
                mean(m.b_total)
            )
        };
        outln!(
            "{}: {totals}; a higher on {}, b higher on {}, ties {}; two-sided sign test {}{few}",
            m.measure,
            m.a_higher,
            m.b_higher,
            m.ties,
            m.p
        );
    }
    if usage {
        outln!("usage: {dated}; a figure an answers file does not record reads not recorded");
        for (side, paths, files) in [("a", a, &a_files), ("b", b, &b_files)] {
            let files: Vec<_> = paths.iter().zip(files.iter()).collect();
            usage::usage_lines(&keys, side, &files, pricing.as_ref())?;
        }
    }
    Ok(EXIT_OK)
}

pub fn main(root: Option<&str>, args: Args) -> u8 {
    let result = crate::root_for(root)
        .map_err(|e| e.to_string())
        .and_then(|root| match args.command {
            Command::Keys => run_keys(&root, &args.topic),
            Command::Score {
                answers,
                authorities,
                json,
                pass_k,
            } => run_score(
                &root,
                &args.topic,
                &answers,
                authorities.as_deref(),
                json,
                pass_k,
            ),
            Command::Compare {
                a,
                b,
                usage,
                pricing,
            } => run_compare(&root, &args.topic, &a, &b, usage, pricing.as_deref()),
            Command::Estimate(est) => run_estimate(&root, &args.topic, &est),
            Command::Runs { answers, json } => runs::run_runs(&root, &args.topic, &answers, json),
            Command::Selftest { json } => selftest::run_selftest(&root, json),
            Command::Schedules { json } => calc::run_schedules(&root, json),
            Command::Calc { request, json } => calc::run_calc(&root, &request, json),
        });
    result.unwrap_or_else(|e| {
        errln!("bench: {e}");
        EXIT_COULD_NOT_RUN
    })
}
