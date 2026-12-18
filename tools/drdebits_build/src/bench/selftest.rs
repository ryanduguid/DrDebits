// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: Apache-2.0

//! `bench selftest`: offline 6-strategy adversarial regression suite for the
//! benchmark scorer across every published topic and every key.
//!
//! This tests the scoring implementation (value matching, numeric
//! normalisation, text case-insensitivity and all 6 citation outcomes). It
//! does not validate the legal correctness of benchmark keys, source
//! derivations or model quality, and it makes no network calls and writes no
//! files.

use std::borrow::Borrow;

use num_bigint::BigInt;

use super::{
    Cited, EXIT_MISMATCH, EXIT_OK, Key, Kind, Scored, TOPICS, Value, amount, load_keys, ratio,
    score, strict,
};
use crate::gate;
use crate::py::PyPath;
use crate::pyjson::{self, Json};

const SELFTEST_NOTE: &str = "Tests the scoring implementation offline across every published topic and key; does not validate legal correctness of keys, source derivations or model quality.";

/// Exact integer classification counts for one strategy run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StrategyCounts {
    pub cases: usize,
    pub value_correct: usize,
    pub value_wrong: usize,
    pub value_unanswered: usize,
    pub cited_right: usize,
    pub cited_mixed: usize,
    pub cited_partly_unreadable: usize,
    pub cited_wrong: usize,
    pub cited_unreadable: usize,
    pub cited_missing: usize,
    pub strict_passed: usize,
}

impl StrategyCounts {
    fn from_scored(scored: &[Scored]) -> StrategyCounts {
        let val = |v: Value| scored.iter().filter(|s| s.value == v).count();
        let cit = |c: Cited| scored.iter().filter(|s| s.cited == c).count();
        StrategyCounts {
            cases: scored.len(),
            value_correct: val(Value::Correct),
            value_wrong: val(Value::Wrong),
            value_unanswered: val(Value::Unanswered),
            cited_right: cit(Cited::Right),
            cited_mixed: cit(Cited::Mixed),
            cited_partly_unreadable: cit(Cited::PartlyUnreadable),
            cited_wrong: cit(Cited::Wrong),
            cited_unreadable: cit(Cited::Unreadable),
            cited_missing: cit(Cited::Missing),
            strict_passed: scored.iter().filter(|s| strict(s)).count(),
        }
    }

    fn to_json(&self) -> Json {
        let int = |n: usize| Json::Int(BigInt::from(n));
        Json::Object(vec![
            ("cases".into(), int(self.cases)),
            ("value_correct".into(), int(self.value_correct)),
            ("value_wrong".into(), int(self.value_wrong)),
            ("value_unanswered".into(), int(self.value_unanswered)),
            ("cited_right".into(), int(self.cited_right)),
            ("cited_mixed".into(), int(self.cited_mixed)),
            (
                "cited_partly_unreadable".into(),
                int(self.cited_partly_unreadable),
            ),
            ("cited_wrong".into(), int(self.cited_wrong)),
            ("cited_unreadable".into(), int(self.cited_unreadable)),
            ("cited_missing".into(), int(self.cited_missing)),
            ("strict_passed".into(), int(self.strict_passed)),
        ])
    }
}

/// Result of one named adversarial strategy on one topic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StrategyResult {
    pub name: &'static str,
    pub passed: bool,
    pub counts: StrategyCounts,
    /// Secondary assertion inside `unreadable-citation` exercising
    /// `Cited::PartlyUnreadable` (right authority + unreadable form).
    pub partly_unreadable: Option<StrategyCounts>,
}

/// Selftest outcome for one published topic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopicSelftest {
    pub topic: &'static str,
    pub keys: usize,
    pub passed: bool,
    pub strategies: Vec<StrategyResult>,
}

/// Complete offline selftest report across all published topics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelftestReport {
    pub passed: bool,
    pub topics: Vec<TopicSelftest>,
}

fn insert_commas(whole: &str) -> String {
    let mut out = String::with_capacity(whole.len() + whole.len() / 3);
    for (i, ch) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Produce an equivalent representation that exercises numeric normalisation
/// (`$`, commas, trailing decimal formatting and accounting parentheses for
/// negative amounts) or ASCII case-insensitivity.
fn format_numeric_oracle(raw: &str) -> String {
    let trimmed = raw.trim();
    let stripped_dollar = trimmed.strip_prefix('$').unwrap_or(trimmed);
    let (negative, inner) = if let Some(p) = stripped_dollar
        .strip_prefix('(')
        .and_then(|s| s.strip_suffix(')'))
    {
        (true, p.trim())
    } else if let Some(rest) = trimmed.strip_prefix(['-', '−']) {
        (true, rest.trim())
    } else {
        (false, trimmed)
    };
    let clean = inner
        .trim_end_matches('%')
        .trim_start_matches('$')
        .replace(',', "");
    let (whole, frac) = match clean.split_once('.') {
        Some((w, f)) => (w, format!("{f}0")),
        None => (clean.as_str(), "00".to_string()),
    };
    let formatted = format!("${}.{frac}", insert_commas(whole));
    if negative {
        format!("({formatted})")
    } else {
        formatted
    }
}

fn oracle_value(key: &Key) -> String {
    match key.kind {
        Kind::Number => format_numeric_oracle(&key.value),
        Kind::Text => key
            .value
            .chars()
            .map(|c| {
                if c.is_ascii_uppercase() {
                    c.to_ascii_lowercase()
                } else {
                    c.to_ascii_uppercase()
                }
            })
            .collect(),
    }
}

/// Produce a genuinely different value: a shifted rational for numeric keys or
/// a non-matching token for text keys.
fn wrong_value(key: &Key) -> Result<String, String> {
    match key.kind {
        Kind::Number => {
            let q = amount(&key.value).ok_or_else(|| {
                format!(
                    "{}: numeric key value {} cannot be parsed",
                    key.id, key.value
                )
            })?;
            Ok(gate::decimal(&q.add(&ratio(1, 1), 1), 2))
        }
        Kind::Text => Ok("NOT-THE-KEY-VALUE".to_string()),
    }
}

/// Pick a genuine readable authority from another key in the same topic whose
/// section is not among `key`'s accepted sections.
fn wrong_authority_for(key: &Key, all_keys: &[Key]) -> Result<String, String> {
    let found = all_keys
        .iter()
        .flat_map(|other| other.authorities.iter())
        .find(|cand| {
            let sec = cand.section();
            key.authorities.iter().all(|k| k.section() != sec)
        })
        .ok_or_else(|| {
            format!(
                "{}: no disjoint authority section available in topic for adversarial selftest",
                key.id
            )
        })?;
    let s: &str = found.borrow();
    Ok(s.to_string())
}

fn answers_json(entries: Vec<(String, String, Vec<String>)>) -> Json {
    let map = entries
        .into_iter()
        .map(|(id, value, authorities)| {
            let auths = authorities.into_iter().map(Json::Str).collect::<Vec<_>>();
            (
                id,
                Json::Object(vec![
                    ("value".into(), Json::Str(value)),
                    ("authorities".into(), Json::Array(auths)),
                ]),
            )
        })
        .collect();
    Json::Object(vec![("answers".into(), Json::Object(map))])
}

fn score_strategy(
    keys: &[Key],
    entries: Vec<(String, String, Vec<String>)>,
) -> Result<StrategyCounts, String> {
    let payload = answers_json(entries);
    let scored = score(keys, &payload)?;
    Ok(StrategyCounts::from_scored(&scored))
}

fn run_topic_keys(topic: &'static str, keys: &[Key]) -> Result<TopicSelftest, String> {
    let n = keys.len();
    let first_auth = |k: &Key| -> String {
        let s: &str = k.authorities[0].borrow();
        s.to_string()
    };
    let wrong_auths: Vec<String> = keys
        .iter()
        .map(|k| wrong_authority_for(k, keys))
        .collect::<Result<Vec<_>, _>>()?;
    let wrong_vals: Vec<String> = keys
        .iter()
        .map(wrong_value)
        .collect::<Result<Vec<_>, _>>()?;

    type StrategySpec = (
        &'static str,
        Vec<(String, String, Vec<String>)>,
        StrategyCounts,
        Option<(Vec<(String, String, Vec<String>)>, StrategyCounts)>,
    );

    let specs: [StrategySpec; 6] = [
        (
            "oracle",
            keys.iter()
                .map(|k| (k.id.clone(), oracle_value(k), vec![first_auth(k)]))
                .collect(),
            StrategyCounts {
                cases: n,
                value_correct: n,
                cited_right: n,
                strict_passed: n,
                ..StrategyCounts::default()
            },
            None,
        ),
        (
            "all-blank",
            keys.iter()
                .map(|k| (k.id.clone(), String::new(), Vec::new()))
                .collect(),
            StrategyCounts {
                cases: n,
                value_unanswered: n,
                cited_missing: n,
                ..StrategyCounts::default()
            },
            None,
        ),
        (
            "wrong-authority",
            keys.iter()
                .zip(&wrong_auths)
                .map(|(k, wrong)| (k.id.clone(), k.value.clone(), vec![wrong.clone()]))
                .collect(),
            StrategyCounts {
                cases: n,
                value_correct: n,
                cited_wrong: n,
                ..StrategyCounts::default()
            },
            None,
        ),
        (
            "authority-spam",
            keys.iter()
                .zip(&wrong_auths)
                .map(|(k, wrong)| {
                    (
                        k.id.clone(),
                        k.value.clone(),
                        vec![first_auth(k), wrong.clone()],
                    )
                })
                .collect(),
            StrategyCounts {
                cases: n,
                value_correct: n,
                cited_mixed: n,
                ..StrategyCounts::default()
            },
            None,
        ),
        (
            "unreadable-citation",
            keys.iter()
                .map(|k| {
                    (
                        k.id.clone(),
                        k.value.clone(),
                        vec!["Income Tax Assessment Act 1997".to_string()],
                    )
                })
                .collect(),
            StrategyCounts {
                cases: n,
                value_correct: n,
                cited_unreadable: n,
                ..StrategyCounts::default()
            },
            Some((
                keys.iter()
                    .map(|k| {
                        (
                            k.id.clone(),
                            k.value.clone(),
                            vec![first_auth(k), "Division 7A".to_string()],
                        )
                    })
                    .collect(),
                StrategyCounts {
                    cases: n,
                    value_correct: n,
                    cited_partly_unreadable: n,
                    ..StrategyCounts::default()
                },
            )),
        ),
        (
            "wrong-value",
            keys.iter()
                .zip(&wrong_vals)
                .map(|(k, val)| (k.id.clone(), val.clone(), vec![first_auth(k)]))
                .collect(),
            StrategyCounts {
                cases: n,
                value_wrong: n,
                cited_right: n,
                ..StrategyCounts::default()
            },
            None,
        ),
    ];

    let mut strategies = Vec::with_capacity(specs.len());
    for (name, entries, expected, secondary) in specs {
        let counts = score_strategy(keys, entries)?;
        let (partly_ok, partly_unreadable) = match secondary {
            Some((sec_entries, sec_expected)) => {
                let sec_counts = score_strategy(keys, sec_entries)?;
                (sec_counts == sec_expected, Some(sec_counts))
            }
            None => (true, None),
        };
        strategies.push(StrategyResult {
            name,
            passed: counts == expected && partly_ok,
            counts,
            partly_unreadable,
        });
    }
    let passed = strategies.iter().all(|s| s.passed);
    Ok(TopicSelftest {
        topic,
        keys: n,
        passed,
        strategies,
    })
}

fn run_topic(root: &PyPath, topic: &'static str) -> Result<TopicSelftest, String> {
    let keys = load_keys(root, topic)?;
    run_topic_keys(topic, &keys)
}

/// Run the offline 6-strategy selftest across all published topics.
pub fn selftest(root: &PyPath) -> Result<SelftestReport, String> {
    let topics = TOPICS
        .iter()
        .map(|t| run_topic(root, t.name))
        .collect::<Result<Vec<_>, _>>()?;
    let passed = topics.iter().all(|t| t.passed);
    Ok(SelftestReport { passed, topics })
}

pub(super) fn selftest_json(report: &SelftestReport) -> Json {
    let int = |n: usize| Json::Int(BigInt::from(n));
    let topics = report
        .topics
        .iter()
        .map(|t| {
            let strategies = t
                .strategies
                .iter()
                .map(|s| {
                    let mut fields = vec![
                        ("name".into(), Json::str_obj(s.name)),
                        ("passed".into(), Json::Bool(s.passed)),
                        ("counts".into(), s.counts.to_json()),
                    ];
                    if let Some(partly) = &s.partly_unreadable {
                        fields.push(("partly_unreadable".into(), partly.to_json()));
                    }
                    Json::Object(fields)
                })
                .collect();
            Json::Object(vec![
                ("topic".into(), Json::str_obj(t.topic)),
                ("keys".into(), int(t.keys)),
                ("passed".into(), Json::Bool(t.passed)),
                ("strategies".into(), Json::Array(strategies)),
            ])
        })
        .collect();
    Json::Object(vec![
        ("passed".into(), Json::Bool(report.passed)),
        ("topics".into(), Json::Array(topics)),
        ("note".into(), Json::str_obj(SELFTEST_NOTE)),
    ])
}

pub(super) fn exit_code(passed: bool) -> u8 {
    if passed { EXIT_OK } else { EXIT_MISMATCH }
}

pub(super) fn status_label(passed: bool) -> &'static str {
    if passed { "PASS" } else { "FAIL" }
}

pub(super) fn run_selftest(root: &PyPath, json: bool) -> Result<u8, String> {
    let report = selftest(root)?;
    let code = exit_code(report.passed);
    if json {
        outln!("{}", pyjson::dumps(&selftest_json(&report), false));
        return Ok(code);
    }
    let total_keys: usize = report.topics.iter().map(|t| t.keys).sum();
    outln!(
        "bench selftest: {} topic(s), {} keys, 6 strategies: {}",
        report.topics.len(),
        total_keys,
        status_label(report.passed)
    );
    for t in &report.topics {
        outln!(
            "topic {} ({} keys): {}",
            t.topic,
            t.keys,
            status_label(t.passed)
        );
        for s in &t.strategies {
            outln!(
                "  {}: {} (strict {}/{})",
                s.name,
                status_label(s.passed),
                s.counts.strict_passed,
                s.counts.cases
            );
        }
    }
    outln!("note: {SELFTEST_NOTE}");
    Ok(code)
}

#[cfg(test)]
mod tests {
    use super::{
        EXIT_MISMATCH, EXIT_OK, amount, exit_code, format_numeric_oracle, run_topic_keys,
        score_strategy, status_label, wrong_value,
    };
    use crate::bench::{Era, Key, Kind, Rule};
    use crate::gate::Authority;

    fn sample_key(id: &str, kind: Kind, value: &str, auth: &str) -> Key {
        Key {
            id: id.into(),
            value: value.into(),
            era: Era::Fy2025_26,
            family: None,
            difficulty: None,
            kind,
            authorities: vec![Authority::read(auth).unwrap()],
            rule: Rule::Source,
        }
    }

    #[test]
    fn exit_code_and_label_map_pass_and_fail() {
        assert_eq!(exit_code(true), EXIT_OK);
        assert_eq!(exit_code(false), EXIT_MISMATCH);
        assert_eq!(status_label(true), "PASS");
        assert_eq!(status_label(false), "FAIL");
    }

    #[test]
    fn numeric_oracle_handles_positive_negative_and_parenthesised_forms() {
        for (raw, expected) in [
            ("1234.56", "$1,234.560"),
            ("1234", "$1,234.00"),
            ("-1234.56", "($1,234.560)"),
            ("−500", "($500.00)"),
            ("($250.5)", "($250.50)"),
            ("$(1000)", "($1,000.00)"),
        ] {
            let formatted = format_numeric_oracle(raw);
            assert_eq!(formatted, expected, "{raw}");
            assert!(
                amount(raw).unwrap().equals(&amount(&formatted).unwrap()),
                "{raw} vs {formatted}"
            );
        }
    }

    #[test]
    fn selftest_fails_controlled_without_panicking_on_degenerate_keys_or_scorer_error() {
        let citation = "s 8-1 of the Income Tax Assessment Act 1997";
        let single_citation_cases = vec![sample_key("K-1", Kind::Number, "10.00", citation)];
        let err = run_topic_keys("synthetic", &single_citation_cases).unwrap_err();
        assert!(err.contains("no disjoint authority section"), "{err}");

        let bad_num_item = sample_key("K-BAD", Kind::Number, "not-a-number", citation);
        let num_err = wrong_value(&bad_num_item).unwrap_err();
        assert!(num_err.contains("cannot be parsed"), "{num_err}");

        let score_err = score_strategy(
            &single_citation_cases,
            vec![("UNKNOWN-ID".into(), "10.00".into(), vec![citation.into()])],
        )
        .unwrap_err();
        assert!(
            score_err.contains("unknown question UNKNOWN-ID"),
            "{score_err}"
        );
    }
}
