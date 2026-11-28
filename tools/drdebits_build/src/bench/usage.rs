// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: Apache-2.0

//! `bench compare --usage`: cost and latency for each answer and in total.
//! The token counts and timing come from the fields an answers file records
//! against each answer; the price comes only from the `--pricing` file the
//! user gives, by the file's `run.model`, stamped with the date it was read.
//! A figure the files do not give reads 'not recorded', never 0.

use num_bigint::BigInt;

use super::{Key, Pricing, ratio, read_run};
use crate::evals::json_int;
use crate::gate::{self, Q};
use crate::pyjson::Json;

/// The fields an answer may record beside `value` and `authorities`.
pub const ANSWER_USAGE: [&str; 3] = ["input_tokens", "output_tokens", "latency_ms"];

/// One answer's recorded input tokens, output tokens and latency in
/// milliseconds, each absent when the answer does not record it.
pub fn answer_usage(answer: &Json, at: &str) -> Result<[Option<u64>; 3], String> {
    let mut found = [None; 3];
    for (slot, field) in found.iter_mut().zip(ANSWER_USAGE) {
        *slot = answer
            .get(field)
            .map(|v| {
                json_int(v)
                    .and_then(|n| u64::try_from(n).ok())
                    .ok_or_else(|| format!("{at}: {field} must be a whole number"))
            })
            .transpose()?;
    }
    Ok(found)
}

/// A running total that stays a figure only whilst every answer gives one.
struct Total {
    sum: Q,
    missing: usize,
}

impl Total {
    fn new() -> Self {
        Total {
            sum: ratio(0, 1),
            missing: 0,
        }
    }

    fn add(&mut self, figure: Option<&Q>) {
        match figure {
            Some(q) => self.sum = self.sum.add(q, 1),
            None => self.missing += 1,
        }
    }

    fn shown(&self, answers: usize, show: fn(&Q) -> String) -> String {
        match self.missing {
            _ if answers == 0 => "not recorded".into(),
            0 => show(&self.sum),
            n => format!("not recorded ({n} of {answers} answers lack it)"),
        }
    }
}

/// `q` in full, to at least 2 places. A price is read from decimal text, so
/// its denominator is a power of 10 (times 100 for a percentage), and a cost
/// of whole token counts at such prices has one too: the search always ends,
/// at no more places than the price shows plus 8.
fn exact(q: &Q) -> String {
    (2..)
        .map(|p| gate::decimal(q, p))
        .find(|shown| gate::number(shown).is_some_and(|(r, ..)| r.equals(q)))
        .expect("a terminating decimal")
}

fn usd(q: &Q) -> String {
    format!("${} USD", exact(q))
}

fn ms(q: &Q) -> String {
    format!("{} ms", gate::decimal(q, 0))
}

fn or_not_recorded(figure: Option<&Q>, show: fn(&Q) -> String) -> String {
    figure.map_or_else(|| "not recorded".into(), show)
}

/// Print each answer's cost and latency for one condition's files, then
/// the condition's totals. Each file has already passed the scorer.
pub fn usage_lines(
    keys: &[Key],
    side: &str,
    files: &[(&String, &Json)],
    pricing: Option<&Pricing>,
) -> Result<(), String> {
    let (mut cost, mut latency, mut answers) = (Total::new(), Total::new(), 0);
    for (i, (path, file)) in files.iter().enumerate() {
        let model = read_run(file)?.and_then(|r| r.model);
        let price = pricing
            .zip(model.as_ref())
            .and_then(|(p, m)| p.models.iter().find(|row| &row.name == m));
        let priced = match (price, &model) {
            (Some(p), _) => format!(
                "${} input and ${} output per million tokens",
                exact(&p.input_per_million),
                exact(&p.output_per_million)
            ),
            (None, Some(m)) if pricing.is_some() => format!("no price for model {m}"),
            _ => "price not recorded".into(),
        };
        let name = model.as_deref().unwrap_or("not recorded");
        outln!("{side} repeat {}: {path}; model {name}; {priced}", i + 1);
        for key in keys {
            let Some(answer) = file.get("answers").and_then(|a| a.get(&key.id)) else {
                continue;
            };
            let [input, output, took] = answer_usage(answer, &key.id)?;
            let per = |t: u64, rate: &Q| Q::new(BigInt::from(t), BigInt::from(1_000_000)).mul(rate);
            let answer_cost = match (price, input, output) {
                (Some(p), Some(i), Some(o)) => {
                    Some(per(i, &p.input_per_million).add(&per(o, &p.output_per_million), 1))
                }
                _ => None,
            };
            let took = took.map(|t| Q::new(BigInt::from(t), BigInt::from(1)));
            outln!(
                "{side} repeat {} {}: cost {}, latency {}",
                i + 1,
                key.id,
                or_not_recorded(answer_cost.as_ref(), usd),
                or_not_recorded(took.as_ref(), ms)
            );
            cost.add(answer_cost.as_ref());
            latency.add(took.as_ref());
            answers += 1;
        }
    }
    outln!(
        "{side} total over {answers} answers: cost {}, latency {}",
        cost.shown(answers, usd),
        latency.shown(answers, ms)
    );
    Ok(())
}
