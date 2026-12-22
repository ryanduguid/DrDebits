// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: Apache-2.0

//! Polarity and negation word check for `gate --preserve-from`.

/// Closed set of polarity and tax-treatment words checked by count per
/// plain-prose paragraph pair. Hyphenated forms (`non-deductible`,
/// `non-assessable`) are tokenised whole so they never match their root word.
const POLARITY_TERMS: [&str; 20] = [
    "not",
    "never",
    "no",
    "neither",
    "nor",
    "exempt",
    "taxable",
    "deductible",
    "non-deductible",
    "assessable",
    "non-assessable",
    "loss",
    "gain",
    "profit",
    "payable",
    "refundable",
    "credit",
    "debit",
    "prohibited",
    "permitted",
];

fn normalise_dashes(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\u{00AD}' => {}
            '\u{2010}'..='\u{2015}' | '\u{2212}' | '\u{FE63}' | '\u{FF0D}' => out.push('-'),
            _ => out.push(ch),
        }
    }
    out
}

fn count_terms(text: &str) -> [usize; POLARITY_TERMS.len()] {
    let cleaned = normalise_dashes(text).replace("--", " ");
    let mut counts = [0usize; POLARITY_TERMS.len()];
    for token in cleaned.split(|c: char| !c.is_ascii_alphabetic() && c != '-') {
        let word = token.trim_matches('-');
        if word.is_empty() {
            continue;
        }
        if let Some(index) = POLARITY_TERMS
            .iter()
            .position(|term| term.eq_ignore_ascii_case(word))
        {
            counts[index] += 1;
        }
    }
    counts
}

/// Return the polarity or negation terms whose count changed between `original`
/// and `response`, in `POLARITY_TERMS` order.
pub fn changed_terms(original: &str, response: &str) -> Vec<&'static str> {
    let before = count_terms(original);
    let after = count_terms(response);
    POLARITY_TERMS
        .iter()
        .enumerate()
        .filter_map(|(i, term)| (before[i] != after[i]).then_some(*term))
        .collect()
}
