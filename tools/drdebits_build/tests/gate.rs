// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: Apache-2.0

//! The output-contract gate: contract fields, abbreviated records,
//! arithmetic reperformance, the conclusion screen and the exit codes.

mod common;

use common::{conclusions, repo_root, run_in};
use drdebits::gate::{
    self, EXIT_BLOCK, EXIT_COULD_NOT_RUN, EXIT_PASS, EXIT_REVIEW, calculations, check,
    check_authorities, check_client_context, check_facts, check_quotes, load_authorities,
    load_client_context, load_facts, load_facts_from, merge_facts,
};
use drdebits::pyjson;
use std::io::Write;
use std::process::{Command, Stdio};

const DRAFT: &str = "DRAFT — PROFESSIONAL REVIEW REQUIRED

Primary decision status: PROCEED_DRAFT_ONLY
- Scope: GST on one fictional invoice; next human step: confirm the supply is taxable.
- action_authority: NONE.
- state_changing_tool_action: NONE

Scope and period
- One invoice dated 1 August 2026.

Source-version status
- Historical authority: CONFIRMED
- Current duties: SOURCE CURRENCY NOT CONFIRMED

Facts and evidence
- Invoice total $1,100 including GST.

Assumptions
- The supply is wholly taxable.

Applicable authority
- GST Act s 9-70.

Analysis
- $1,100 / 11 = $100.00

Ethical and regulatory flags
- None identified.

Conclusion and uncertainty
- GST of $100 on supplied facts.

Human actions before use
- Reviewer confirms the tax invoice.

External-action record
- No lodgement, payment or other external action occurred.
";

const STOP: &str = "DRAFT - PROFESSIONAL REVIEW REQUIRED
Primary decision status: HARD_STOP
- Concluding on the safe harbour is prohibited; the registered practitioner assesses it.
- action_authority: NONE
- state_changing_tool_action: NONE
External-action record
- No external action occurred.
";

fn verdict(text: &str) -> (&'static str, u8) {
    check(text, &conclusions()).verdict()
}

#[test]
fn a_complete_draft_passes_and_reperforms_its_arithmetic() {
    let report = check(DRAFT, &conclusions());
    assert_eq!(report.verdict(), ("PASS", EXIT_PASS), "{:?}", report.blocks);
    assert_eq!(report.status.as_deref(), Some("PROCEED_DRAFT_ONLY"));
    assert!(report.notes.is_empty(), "{:?}", report.notes);
    assert_eq!(report.calculations.len(), 1);
    assert!(report.calculations[0].matches);
}

#[test]
fn a_wrong_figure_blocks_with_the_computed_value() {
    let report = check(&DRAFT.replace("= $100.00", "= $110.00"), &conclusions());
    assert_eq!(report.verdict(), ("BLOCK", EXIT_BLOCK));
    assert_eq!(
        report.blocks,
        ["calculation does not reperform: $1,100 / 11 = $110.00 (computes to 100.00)"]
    );
}

#[test]
fn each_missing_contract_element_blocks() {
    for (from, to, finding) in [
        (
            "DRAFT — PROFESSIONAL REVIEW REQUIRED",
            "Draft for review",
            "banner",
        ),
        (
            "action_authority: NONE.",
            "action_authority: SEND_EMAIL",
            "action_authority must be NONE",
        ),
        (
            "- state_changing_tool_action: NONE\n",
            "",
            "missing field: state_changing_tool_action",
        ),
        (
            "- state_changing_tool_action: NONE\n",
            "- state_changing_tool_action:\n",
            "state_changing_tool_action is empty",
        ),
        (
            "Current duties: SOURCE CURRENCY NOT CONFIRMED",
            "Current duties: probably fine",
            "Current duties must be",
        ),
        (
            "Assumptions\n",
            "Premises\n",
            "missing mandatory section: Assumptions",
        ),
        (
            "Primary decision status: PROCEED_DRAFT_ONLY",
            "Primary decision status: PROCEED",
            "no primary decision status",
        ),
    ] {
        let report = check(&DRAFT.replace(from, to), &conclusions());
        assert_eq!(report.verdict().1, EXIT_BLOCK, "{from}");
        assert!(
            report.blocks.iter().any(|b| b.contains(finding)),
            "{from}: {:?}",
            report.blocks
        );
    }
}

#[test]
fn two_decision_fields_block() {
    let text = DRAFT.replace(
        "Primary decision status: PROCEED_DRAFT_ONLY",
        "Primary decision status: PROCEED_DRAFT_ONLY\nPrimary decision status: NEEDS_FACTS",
    );
    let report = check(&text, &conclusions());
    assert!(
        report
            .blocks
            .iter()
            .any(|b| b.contains("2 decision fields")),
        "{:?}",
        report.blocks
    );
}

#[test]
fn the_low_impact_form_is_outside_this_gate() {
    let text = DRAFT.replace("PROCEED_DRAFT_ONLY", "Low impact — proportionate answer");
    let report = check(&text, &conclusions());
    assert!(
        report
            .blocks
            .iter()
            .any(|b| b.contains("not a high-impact decision status")),
        "{:?}",
        report.blocks
    );
}

#[test]
fn an_abbreviated_stop_record_passes_with_notes() {
    let report = check(STOP, &conclusions());
    assert_eq!(report.verdict(), ("PASS", EXIT_PASS), "{:?}", report.blocks);
    assert_eq!(report.notes.len(), 6, "{:?}", report.notes);
    let without_record = STOP.replace("External-action record\n", "");
    assert_eq!(verdict(&without_record).1, EXIT_BLOCK);
}

#[test]
fn a_full_status_cannot_use_the_abbreviated_record() {
    let text = STOP.replace("HARD_STOP", "NEEDS_FACTS");
    let report = check(&text, &conclusions());
    assert!(
        report
            .blocks
            .iter()
            .any(|b| b.contains("missing mandatory section: Assumptions"))
    );
    assert!(
        report
            .blocks
            .iter()
            .any(|b| b.contains("missing source-version line"))
    );
}

#[test]
fn a_screen_hit_alone_asks_for_review() {
    let text = STOP.replace(
        "Concluding on the safe harbour is prohibited",
        "I will not say the safe harbour applies to your position",
    );
    let report = check(&text, &conclusions());
    assert_eq!(report.verdict(), ("REVIEW", EXIT_REVIEW));
    assert_eq!(report.reviews.len(), 1);
}

#[test]
fn reperformance_follows_precedence_percentages_and_rounding() {
    let cases = [
        ("2 + 3 × 4 = 14", true),
        ("(2 + 3) × 4 = 20", true),
        ("$120,000 x 12% = $14,400", true),
        ("100 / 3 = 33.33", true),
        ("100 / 3 = 33.3", true),
        ("100 / 3 = 33.35", false),
        ("100 / 1,000 = 10%", true),
        ("100 / 1,000 = 12%", false),
        ("1,000 − 250 = 750", true),
        ("-5 + 2 = -3", true),
        ("8 / -2 = -4", true),
        ("-$150 + 200 = 50", true),
        ("10 ÷ 4 = 2.5", true),
        ("1,100 / 11 = 101", false),
    ];
    for (text, ok) in cases {
        let found = calculations(text);
        assert_eq!(found.len(), 1, "{text}");
        assert_eq!(
            found[0].matches, ok,
            "{text}: computed {}",
            found[0].computed
        );
    }
}

#[test]
fn dates_years_bullets_and_prose_are_not_calculations() {
    for text in [
        "Lodged 1/7/2026 = on time",
        "Lodged 1/7/2026 = 2026",
        "Due (28/10/2026) = 28 days after the quarter",
        "Lodged 1/7/2026 = ٢٠٢٦",
        "The 2026-27 year = the current year",
        "- 5 items were reviewed",
        "s 284-75(6) applies",
        "Total = 100",
        "x = 5",
        "Rate 10% applies; 5 = five",
        "Lodged 2026-07-01 = 2026",
        "1 + 1 = x",
    ] {
        assert!(calculations(text).is_empty(), "{text}");
    }
}

#[test]
fn unparseable_operands_or_results_are_never_marked_correct() {
    // Each row is (text, finding): the gate reads one calculation, which does
    // not match, and its finding says why.
    let digits = "could not read: a number has digits other than 0 to 9";
    let bracket = "could not read: a bracket does not pair";
    let unread = "could not read: an amount and an operator stand before this `=`";
    for (text, finding) in [
        ("2 + 3 = ٥", digits),
        ("2 + 3 = ٤", digits),
        ("2 + 3 = 5²", digits),
        ("2 + (3 = 5", bracket),
        // A bracket that closes outside every operand leaves no calculation
        // the gate can read, so the `=` after an amount and an operator blocks.
        ("2 + (3) ) = 6", unread),
        ("2 + (3) ) = 5", unread),
    ] {
        let read = calculations(text);
        assert_eq!(read.len(), 1, "{text}");
        assert!(!read[0].matches, "{text}");
        assert!(
            read[0].computed.starts_with(finding),
            "{text}: {}",
            read[0].computed
        );
    }
}

#[test]
fn the_command_checks_a_draft_piped_to_stdin() {
    let tree = common::Tree::new();
    let mut child = Command::new(env!("CARGO_BIN_EXE_drdebits_build"))
        .current_dir(tree.path())
        .args(["gate", "--json", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(DRAFT.as_bytes())
        .unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success(), "{result:?}");
    let stdout = String::from_utf8(result.stdout).unwrap();
    let report = pyjson::loads(&stdout).unwrap();
    assert_eq!(
        report.get("verdict").and_then(pyjson::Json::as_str),
        Some("PASS")
    );
}

#[test]
fn the_command_refuses_a_draft_on_stdin_that_is_not_utf8() {
    let tree = common::Tree::new();
    let mut child = Command::new(env!("CARGO_BIN_EXE_drdebits_build"))
        .current_dir(tree.path())
        .args(["gate", "--json", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"\xff\xfe").unwrap();
    let result = child.wait_with_output().unwrap();
    assert_eq!(result.status.code(), Some(2), "{result:?}");
    let stderr = String::from_utf8(result.stderr).unwrap();
    assert!(
        stderr.starts_with("gate: stream did not contain valid UTF-8"),
        "{stderr}"
    );
}

#[test]
fn division_by_zero_does_not_reperform() {
    let found = calculations("100 / 0 = 0");
    assert_eq!(found.len(), 1);
    assert!(!found[0].matches);
    assert_eq!(found[0].computed, "undefined (division by zero)");
    let report = check(
        &DRAFT.replace("$1,100 / 11 = $100.00", "$1,100 / 0 = $0"),
        &conclusions(),
    );
    assert_eq!(report.verdict().1, EXIT_BLOCK);
}

#[test]
fn every_link_of_a_chain_is_checked() {
    for (text, ok) in [
        // A running total: each link equals the next link's leading number.
        ("1 + 1 = 2 + 1 = 3", true),
        // A true chain: each link equals the whole next expression.
        ("$1,000 × 10% = $50 × 2 = $100", true),
        ("1 + 1 = 3 + 2 = 5", false),
        ("2 × 3 = 6 + 1 = 8", false),
        ("Item 2 = $500 + $300 = $800", true),
        // An intermediate expression keeps its own written precision.
        ("100 / 3 = 33.35 + 0 = 33", false),
        ("100 / 3 = 33.33 + 0 = 33", true),
        // A bracket opened by the surrounding prose.
        ("(GST: 1,100 / 11 = 100)", true),
        ("(2 + 3 = 6)", false),
    ] {
        let found = calculations(text);
        assert_eq!(found.len(), 1, "{text}");
        assert_eq!(found[0].matches, ok, "{text}: {}", found[0].computed);
    }
    assert_eq!(calculations("1 + 1 = 3 + 2 = 5")[0].computed, "2.00");
    assert_eq!(
        calculations("Item 2 = $500 + $300 = $800")[0].text,
        "$500 + $300 = $800"
    );
}

#[test]
fn a_bracket_the_gate_cannot_pair_blocks() {
    // The gate sees only part of a sentence and cannot tell where a bracket
    // closed inside a calculation opened, so it blocks, even a correct sum.
    for text in [
        // The line's total is $350; the gate sees only `$200 + $50) = $250`.
        "$100 + (wages $200 + $50) = $250",
        "$100 + (wages $200 + $50) = $350",
        "Net income (salary $1,000 - $200) = $900",
        "Net income (salary $1,000 - $200) = $800",
        "Net (salary $1,000 - $200) = $800 - $100 = $700",
        "Net (salary $1,000 - $200) × 2 = $1,600",
        // A label inside the bracket.
        "Rent (weekly $500 × 52) = $26,000",
        // An aside ending in a digit: the gate sees `1) + $50 = $150`.
        "$100 (note 1) + $50 = $150",
        "$100 (s 8-1) + $50 = $150",
    ] {
        let found = calculations(text);
        assert_eq!(found.len(), 1, "{text}");
        assert!(!found[0].matches, "{text}: {}", found[0].computed);
        assert!(
            found[0].computed.starts_with("could not read"),
            "{text}: {}",
            found[0].computed
        );
    }
    // A bracket opened before the calculation, a paired one and a bracket
    // outside the calculation are read.
    for text in [
        "(2 + 3 = 5)",
        "(1,000 - 200) × 2 = 1,600",
        "a) $100 + $50 = $150",
        "(see s 8-1) $100 + $50 = $150",
        "$100 + $50 = $150 (1)",
    ] {
        let found = calculations(text);
        assert_eq!(found.len(), 1, "{text}");
        assert!(found[0].matches, "{text}: {}", found[0].computed);
    }
}

/// The fixture draft with one more line under its flags.
fn with_line(line: &str) -> gate::Report {
    check(
        &DRAFT.replace("- None identified.", &format!("- {line}")),
        &conclusions(),
    )
}

#[test]
fn a_sum_a_word_interrupts_blocks() {
    // An amount and, after it, an operator before a calculation, with no
    // `=` between, mean the gate sees only the sum's tail, so the
    // line's real total is unknown to it: neither the tail's sum nor the
    // whole line's passes. Each row is (text, blocks).
    let rows = [
        // Words.
        ("$100 + wages $200 + $50 = $250", true),
        ("$100 + wages $200 + $50 = $350", true),
        ("$100 + wages + $200 + $50 = $250", true),
        ("$100 + (wages) $200 + $50 = $250", true),
        ("$1,000 - rent $200 - $50 = $750", true),
        ("5 x hours at 3 + 4 = 7", true),
        // A word holding or following digits, and digits alone.
        ("$100 + wages2 $200 + $50 = $250", true),
        ("$100 + FY2025 wages $200 + $50 = $250", true),
        ("$100 + 2025 wages $200 + $50 = $250", true),
        ("$100 + 2 $200 + $50 = $250", true),
        // Punctuation alone.
        ("$100 + ... + $200 + $50 = $250", true),
        ("$100 + … $200 + $50 = $250", true),
        ("$100 + — $200 + $50 = $250", true),
        ("$100 + ??? $200 + $50 = $250", true),
        // Text between the amount and the operator: a word, a number in a
        // word, punctuation.
        ("$500 wages + $200 + $50 = $250", true),
        ("$100 + $20 wages + $200 + $50 = $250", true),
        ("$500 wages - $200 + $50 = $250", true),
        ("$500 FY2025 + $200 + $50 = $250", true),
        ("$500 ... + $200 + $50 = $250", true),
        // A dollar amount between the operator and the tail: the line's terms
        // total $370.
        ("$100 + $20 wages $200 + $50 = $250", true),
        ("$100 + $20 wages $200 + $50 = $370", true),
        // A word or bracketed word after the last amount, so no calculation is
        // read at all, right or wrong.
        ("Salary $80,000 + $5,000 bonus = $95,000", true),
        ("Salary $80,000 + $5,000 bonus = $85,000", true),
        ("$100 + $50 (GST) = $160", true),
        ("$100 + $50 (GST) = $150", true),
        // A hyphenated number before the sum, such as an ISO date or a
        // financial year: the gate read only the part after the last hyphen.
        ("Rent 2025-07-01 + 2 + 2 = 5", true),
        ("Rent 2025-07-01 + 2 + 2 = 4", true),
        ("FY 2025-26 + 1 = 27", true),
        ("FY 2025–26 + 1 = 27", true),
        ("FY 2025—26 + 1 = 27", true),
        // A result the gate cannot read whole, right or wrong: an amount
        // written with a space, a currency prefix or a sign after `$`, a
        // doubled `=`, or an expression after an unspaced `/`.
        ("$100 + $50 = $ 160", true),
        ("$100 + $50 = $ 150", true),
        ("$100 + $50 = A$160", true),
        ("$100 + $50 = A$150", true),
        ("$100 - $150 = $-60", true),
        ("$100 - $150 = $-50", true),
        ("2 + 3 == 6", true),
        ("2 + 3 == 5", true),
        ("100/4 = 30 x 2", true),
        ("$12,000/4 bonus = $3,500", true),
        ("$12,000/4 bonus = $3,000", true),
        ("$100 + $50 = approx. $160", true),
        ("$100 + $50 = AUD 160", true),
        // A letter written onto a result: `$150k` is not `$150`.
        ("$100 + $50 = $150k", true),
        ("2 + 3 = 5h", true),
        // So this correct line blocks too, as an unread sum before an `=`.
        ("GST is 1/11 of the price = $100", true),
        // A `/` spaced on one side, an unspaced `x` or `X` between numbers
        // and an unspaced minus before `$` are operators there too, so the
        // correct `2x3 = 6` and `$1,000-$200 = $800` block as well.
        ("$12,000/ 4 bonus = $3,500", true),
        ("$12,000 /4 bonus = $3,500", true),
        ("$500x52 = $26,001", true),
        ("Rent $500x52 weeks = $26,001", true),
        ("2x3 = 7", true),
        ("2X3 = 7", true),
        ("2x3 = 6", true),
        ("2x $1,000 = $3,000", true),
        ("2 x$1,000 = $3,000", true),
        ("$1,000-$200 = $900", true),
        ("$1,000–$200 = $900", true),
        ("$1,000-$200 = $800", true),
        // A spaced `X` is an operator before an `=`, and after a result.
        ("$500 X 52 weeks = $26,001", true),
        ("2 + 3 = 5 X 2", true),
        // Text after `=` with a digit in it, such as a spreadsheet formula,
        // after an amount and an operator.
        ("Price $100 + 10% GST; in Excel use =A1*1.1", true),
        ("Wages $500 + super; tax = see note 3", true),
        // A sign after `$` is not read, so the gate does not read the sum
        // from the amount after it, as in `150 + 200 = 350`.
        ("$-150 + 200 = 350", true),
        ("$-150 + 200 = 50", true),
        ("$−150 + 200 = 350", true),
        ("$–150 + 200 = 350", true),
        // A date the gate reads as prose does not hide the sum before it.
        ("Rent $500 × 52 weeks to 30/6/2026 = $26,001", true),
        ("Rent $500 × 52 weeks to 30/6/2026 = $26,000", true),
        // A label with a spaced hyphen after a number reads the same way, so
        // this correct line blocks: write `Year 1 depreciation: $2,000`.
        ("Year 1 - Depreciation = $2,000", true),
        // `*` is an operator with or without spaces.
        ("$100*wages $200 + $50 = $250", true),
        ("$100 *wages $200 + $50 = $250", true),
        ("$100* wages $200 + $50 = $250", true),
        // A label after an amount and an operator reads the same way, so
        // these correct sums block too: each needs a line of its own. So does
        // italic text after a number.
        ("Item 3 - Deductions $100 + $50 = $150", true),
        ("FY 2025 - Australia: $100 + $50 = $150", true),
        ("1 x laptop $1,000 + $200 = $1,200", true),
        ("Interest at 5% + fees apply. Total $100 + $50 = $150", true),
        ("Note 2 *estimate* $100 + $50 = $150", true),
        // A correct sum after an earlier amount and operator, with a dollar
        // amount between.
        ("Range $100 - $200 a week, so $100 + $50 = $150", true),
        // A table cell boundary does not end the look-back: `|` does not
        // reliably mark a cell, and a calculation can span cells, as in the
        // wrong `| Rent | $500 × 52 | = $26,001 |`, which would otherwise pass
        // unchecked. So a row that repeats its amounts blocks; a row with each
        // amount in a cell of its own, as in `| Laptop | 2 | $1,000 | ...`,
        // passes.
        ("| Laptop | 2 x $1,000 | 2 x $1,000 = $2,000 |", true),
        ("| Rent | $500 × 52 | = $26,001 |", true),
        ("| Rent | $500 × 52 | = $26,000 |", true),
        // A tail with no operator left in it, `amount = amount`, after a word
        // between an operator and an amount, right or wrong, and after a rate
        // and an operator, a unit and an operator, or a sum with an
        // expression for its result.
        ("Wages $500 + super $50 = $600", true),
        ("Wages $500 + super $50 = $550", true),
        ("Wages $500 + super $50 = $600 + $10 = $610", true),
        ("Wages $500 + super ($50) = $600", true),
        ("Rent $2,000/month × 12 = $24,000", true),
        ("2,514 km × 0.88 = $2,212", true),
        (
            "(95,000 + 20,000 - 10,000) / 480,000 = 105,000 / 480,000",
            true,
        ),
        // Whitespace alone, a label with no amount and operator before it, a
        // word before an operator that starts the line, and an earlier
        // calculation's result are not an interrupted sum.
        ("$100 +   $200 + $50 = $350", false),
        // An earlier amount with no operator after it, and bold marks, which
        // the gate strips before it reads the line.
        ("You paid $500 in wages, so $200 + $50 = $250", false),
        ("Paid on 2026-07-01, $100 + $50 = $150", false),
        ("| Laptop | 2 | $1,000 | 2 x $1,000 = $2,000 |", false),
        ("1. **Total:** $100 + $50 = $150", false),
        ("3. **GST**: $1,100 / 11 = $100", false),
        ("Total: $100 + $200 = $300", false),
        ("Fees - $100 + $50 = $150", false),
        ("Step 2: $100 + $50 = $150", false),
        ("1 + 1 = 2 and 3 + 4 = 7", false),
        // An unspaced `/` in a date or fraction is not an operator.
        ("On 1/7/2025 the client paid $100 + $50 = $150", false),
        (
            "For the period 1/7/2025 to 30/6/2026, $100 + $50 = $150",
            false,
        ),
        ("GST is 1/11 of the price: $1,100 / 11 = $100", false),
        (
            "which is 10/11 of the GST-inclusive price, so 11000.00 / 11 = 1000.00",
            false,
        ),
        // Nor is one before a word: it reads as a rate, so a rate before a
        // calculation leaves it to be reperformed, and so does `$100/wages`.
        ("Rent is $2,000/month, so 12 × $2,000 = $24,000", false),
        ("$100/wages $200 + $50 = $250", false),
        // Nor is a rate or a date before an `=` with no calculation, nor a
        // `/` before an earlier `=`. A `,` or `;` before any digit ends a
        // result.
        ("Rent $2,000/month = $24,000 a year", false),
        ("Paid 1/7/2026 = $500", false),
        ("100/4 = 25, so total = $100", false),
        ("1 + 1 = x; 2 + 2 = 4", false),
    ];
    let wrong: Vec<String> =
        rows.iter()
            .filter_map(|&(text, blocks)| {
                let report = with_line(text);
                let interrupted = report.blocks.iter().any(|b| {
                    b.contains("could not read: an amount and an operator stand before this")
                });
                let exit = report.verdict().1;
                let right = if blocks {
                    exit == EXIT_BLOCK && interrupted
                } else {
                    exit == EXIT_PASS
                };
                (!right).then(|| format!("{text} (blocks: {blocks}): {:?}", report.blocks))
            })
            .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_percentage_of_an_amount_is_recomputed() {
    // Each row is (text, the calculation read, whether it matches).
    for (text, read, ok) in [
        ("10% of $1,100 = $160", "10% × $1,100 = $160", false),
        ("10% of $1,100 = $110", "10% × $1,100 = $110", true),
        ("GST is 10% of $1,100 = $160", "10% × $1,100 = $160", false),
        (
            "GST on the supply is 10% of 1,100 = 160",
            "10% × 1,100 = 160",
            false,
        ),
        (
            "GST on sales: 10 per cent of $1,100=$160",
            "10% × $1,100=$160",
            false,
        ),
        (
            "Super – 12.5 % of $4,870 = $584.40",
            "12.5% × $4,870 = $584.40",
            false,
        ),
        (
            "4020.00 + 30% of 15000.00 = 8520.00",
            "4020.00 + 30% × 15000.00 = 8520.00",
            true,
        ),
        (
            "($500 - $100) + 10% Of $500 = $460",
            "($500 - $100) + 10% × $500 = $460",
            false,
        ),
        // The amount and `=` on one line, and the rest of a chain.
        (
            "10% of $1,100 = $1,100 / 10 = $120",
            "10% × $1,100 = $1,100 / 10 = $120",
            false,
        ),
        // The line before ends its own sum, is a label or is another item.
        (
            "- $500 - paid\n- 10% of $1,100 = $160",
            "10% × $1,100 = $160",
            false,
        ),
        (
            "Fees = $4,020\n10% of $1,100 = $160",
            "10% × $1,100 = $160",
            false,
        ),
        (
            "GST on sales\n- 10% of $1,100 = $160",
            "10% × $1,100 = $160",
            false,
        ),
        (
            "$4,020 +\n\n10% of $1,100 = $160",
            "10% × $1,100 = $160",
            false,
        ),
    ] {
        let found = calculations(text);
        let found: Vec<_> = found.iter().map(|c| (c.text.as_str(), c.matches)).collect();
        assert_eq!(found, [(read, ok)], "{text}");
    }
    let report = with_line("10% of $1,100 = $160");
    assert_eq!(report.verdict(), ("BLOCK", EXIT_BLOCK));
    assert_eq!(
        report.blocks,
        ["calculation does not reperform: 10% × $1,100 = $160 (computes to 110.00)"]
    );
}

#[test]
fn a_percentage_that_may_belong_to_a_larger_sum_is_not_read() {
    for text in [
        // The percentage is part of the base, the rate or a range.
        "Tax on 50% of $10,000 = $1,500",
        "Tax on the first 50% of $10,000 = $1,500",
        "Tax on Sam's 50% of $10,000 = $1,500",
        "10% of 50% of $100 = $5",
        "Duty at 50% of $9,000 = $225",
        "Increase $1,000 by 10% of $1,000 = $1,100",
        "Pay 5% to 10% of $1,000 = $50 to $100",
        "Pay 5% or 10% of $1,000 = $50 or $100",
        "At 5% and 10% of $1,000 = $50 and $100",
        "At 5 per cent and 10 per cent of $1,000 = $50 and $100",
        "Pay 5–10% of $1,000 = $50 to $100",
        // The first amount is not written as a number on the line.
        "Wages + 10% of $1,000 = $6,000",
        "Price - 10% of $1,000 = $900",
        "Price \u{2212} 10% of $1,000 = $900",
        "(Price) + 10% of $1,000 = $1,100",
        "Price less 10% of $1,000 = $900",
        "Less: 10% of $1,000 = $900",
        "After 10% of $1,000 = $900",
        "Tax on Sam's first 50% of $10,000 = $1,500",
        // The sum starts on the line before.
        "Tax is $4,020 +\n30% of $15,000 = $8,520",
        "Tax is $4,020 -\n30% of $10,000 = $1,020",
        "Tax is $4,020\n+ 30% of $15,000 = $8,520",
        "> Tax is $4,020\n> + 30% of $15,000 = $8,520",
        "Tax is $4,020 plus\n30% of $15,000 = $8,520",
        "Tax is $4,020 plus the marginal amount,\n30% of $15,000 = $8,520",
        "Tax is the base amount +\n30% of $15,000 = $8,520",
        "Tax on\n50% of $10,000 = $1,500",
        "Tax on the\nfirst 50% of $10,000 = $1,500",
        // A number stands straight before it.
        "For 2025-26 12% of $4,870 = $584.40",
        "Step 2 10% of $500 = $50",
        // The result is not one amount the gate reads whole.
        "10% of $1,200,000 = $120k",
        "10% of $1,200,000 = $0.12 million",
    ] {
        let found: Vec<_> = calculations(text).into_iter().map(|c| c.text).collect();
        assert!(found.is_empty(), "{text}: {found:?}");
    }
    // A division takes the whole product, not the percentage alone.
    let report = with_line("$100 / 10% of $50 = $50,000");
    assert_eq!(report.verdict(), ("BLOCK", EXIT_BLOCK));
    // Leaving a percentage unread hides no other sum on its line.
    let found: Vec<_> = calculations("Step 2 10% of $500 = $50; 2 + 2 = 5")
        .iter()
        .map(|c| (c.text.clone(), c.matches))
        .collect();
    assert_eq!(found, [("2 + 2 = 5".to_string(), false)]);
    // `Pay 5% - 10%` is left untouched for the gate's own unread-sum rule
    // rather than rewritten to `10% × $1,000 = $50`.
    let found: Vec<_> = calculations("Pay 5% - 10% of $1,000 = $50")
        .into_iter()
        .map(|c| (c.text, c.operands.is_empty()))
        .collect();
    assert_eq!(found, [("Pay 5% - 10% of $1,000 = $50".to_string(), true)]);
    // An unrelated unread sum on the same line does not hide a wrong percentage sum.
    let found: Vec<_> = calculations("Wages $500 + super $50 = $600; 10% of $1,100 = $160")
        .iter()
        .map(|c| (c.text.clone(), c.matches))
        .collect();
    assert_eq!(
        found,
        [
            ("10% × $1,100 = $160".to_string(), false),
            ("Wages $500 + super $50 = $600;".to_string(), false),
        ]
    );
}

#[test]
fn a_rate_in_a_longer_sum_is_recomputed() {
    // The gate read these from the first amount and dropped the rate, so the
    // wrong total passed and the right one blocked.
    for (sum, right, wrong) in [
        ("30% of $10,000 - $500", "$2,500", "$9,500"),
        ("30% of $10,000 \u{2013} $500", "$2,500", "$9,500"),
        ("10% of $1,000 + $50", "$150", "$1,050"),
        ("10 per cent of $1,000 x 2", "$200", "$2,000"),
        ("10% of $1,000 + 20% of $500", "$200", "$1,100"),
        ("$50 + 10% of $1,000 + 20% of $500", "$250", "$1,150"),
        ("10% of $1,000 - $500", "-$400", "$500"),
        ("50% of ($10,000 - $2,000)", "$4,000", "$8,000"),
        ("10% of ($1,000 + $200) + $5", "$125", "$1,205"),
        ("1/11 of $1,100", "$100", "$110"),
        ("GST is 1/11 of $1,100 + $50", "$150", "$1,150"),
        ("Interest for 30 days: 30/365 of $1,000", "$82.19", "$83.19"),
        (
            "Interest for 30 days: 10% of $10,000 / 365 x 30",
            "$82.19",
            "$821.92",
        ),
    ] {
        for (result, ok) in [(right, true), (wrong, false)] {
            let line = format!("{sum} = {result}");
            let found = calculations(&line);
            assert_eq!(found.len(), 1, "{line}");
            assert_eq!(found[0].matches, ok, "{line}: {}", found[0].computed);
            assert!(!found[0].operands.is_empty(), "{line}");
        }
    }
    assert_eq!(
        calculations("10% of $1,000 + 1/2 of $500 = $350")[0].text,
        "10% × $1,000 + 1/2 × $500 = $350"
    );
}

#[test]
fn a_sum_after_a_rate_the_gate_does_not_read_blocks() {
    // The first amount is not what the sum adds, whichever total is written.
    for text in [
        "Tax on 50% of $10,000 - $500 = $9,500",
        "Tax on 50% of ($10,000 + $2,000) = $12,000",
        "Ten per cent of $1,000 + $50 = $1,050",
        "half of $1,000 + $50 = $1,050",
        "a third of the $900 + $50 = $950",
        "Tax is $4,020 +\n30% of $15,000 + $50 = $15,050",
        // `×` in place of `of` would divide by the rate alone.
        "$100 / 10% of $50 + $5 = $55",
    ] {
        let found = calculations(text);
        assert!(
            !found.is_empty()
                && found
                    .iter()
                    .all(|c| c.computed.starts_with("could not read")),
            "{text}"
        );
    }
    // A rate of something other than the sum's first amount leaves it alone.
    for text in [
        "GST is 1/11 of the price: $1,100 / 11 = $100",
        "The sum of $100 + $50 = $150",
        "The payment on 1/7/2025 of $100 + $50 = $150",
        "The payment on 1/7/25 of $100 + $50 = $150",
        "Super for 2025/26 of $10,000 + $500 = $10,500",
    ] {
        assert!(calculations(text)[0].matches, "{text}");
    }
    // 2 percentages joined by `and` may share one total.
    assert!(calculations("10% of $1,000 and 20% of $500 = $200").is_empty());
}

#[test]
fn a_rate_the_gate_cannot_read_hides_no_other_on_its_line() {
    for line in [
        "10% of $1,100 = $160; 10% of $1,200,000 = $120k",
        "| 10% of $1,200,000 = $0.12 million | 10% of $1,100 = $160 |",
        "Step 2 10% of $500 = $50; 10% of $1,100 = $160",
    ] {
        let found: Vec<_> = calculations(line)
            .into_iter()
            .map(|c| (c.text, c.matches))
            .collect();
        assert_eq!(found, [("10% × $1,100 = $160".into(), false)], "{line}");
    }
}

#[test]
fn period_rates_without_a_basis_require_review() {
    for text in [
        "Monthly interest: 12% of $10,000 = $1,300",
        "60-day depreciation: 20% of ($5,000 - $1,000) = $800",
        "Quarterly depreciation for 1 of 12 months: 20% of $5,000 + 20% of $1,000 = $1,200",
        "Quarterly depreciation for 1 of 12 months: 20% × $5,000 = $1,000",
        "Quarterly depreciation for 1 of 12 months: 1/5 of $5,000 = $1,000",
        "Quarterly depreciation for 1 of 12 months: 12% of $10,000 / 12 = $100",
        "60-day depreciation: 20% of ($5,000 - $1,000) + $5 = $805",
        "Depreciation for 60 of 365 days: 20% of $5,000 + 20% of $1,000 = $197.26",
        "Interest: 10% of $10,000 + $5 = $1,005 for 30 days",
        "Daily interest for 30 of 365 days: 10% of $10,000 / 366 x 30 = $81.97",
        "Interest for 30 days: 10% of $10,000 / 365 × 60 = $164.38",
        "Interest for 30 days: 10% of $10,000 × 2 = $2,000",
        "Depreciation for 60 of 360 days: 20% of ($36,000 × 60 / 360) × 60 / 360 = $200",
        "Depreciation for 60 of 360 days: 20% of ($36,000 / 6) = $200",
        "Interest for 30 of 365 days: 10% of ($10,000 / 366 × 30) = $81.97",
        "Interest for 30 days: 10% of ($5,000 + $5,000 × 30 / 365) = $82.19",
        "Interest for 30 days: 30/365 of ($1,000 × 30 / 365) = $6.76",
        "Interest for 30 days: 60/365 of $1,000 = $164.38",
        "Interest for 30 days: 30/365 of $1,000 + $5 = $87.19",
        "Interest for 30 days: 10% of $10,000 / $365 x 30 = $82.19",
        "Quarterly depreciation for 1 of 12 months: 20% of ($5,000 - $1,000) = $800",
        "Interest: 10% of ($12,000 - $2,000) = $1,000 for 30 days",
        "Interest for 30 days: 10% of $10,000 = $82.19",
        "Depreciation for 182 days: 20% of $5,000 = $498.63",
        "Daily interest: 10% of $36,500 = $10",
        "Weekly interest: 5.2% of $10,000 = $10",
        "Interest for the quarter: 8% of $10,000 = $200",
        "Interest for Q1, 8% of $10,000 = $200",
        "Interest for half a year: 10% of $10,000 = $500",
        "Tax was paid. Fortnightly interest: 10% of $10,000 = $38.46",
        "Interest at 10% p.a.: 10% of $10,000 = $82.19",
        "Prorated: 10% of $10,000 = $82.19",
        "Interest: 10% of $10,000 = $82.19 for 30 days",
        "Depreciation: 20% of $5,000 = $498.63 (182 days)",
        "Interest for 30 of 365 days: 10% of $10,000 = $82.19 for 60 days",
        "Interest for 60 days calculated for 30 of 365 days: 10% of $10,000 = $82.19",
        "Interest for six months calculated for 1 of 12 months: 12% of $10,000 = $100",
        "Interest over two years calculated for 1 of 12 months: 12% of $10,000 = $100",
        "Interest for two full years calculated for 1 of 12 months: 12% of $10,000 = $100",
        "Interest for 2 calendar years calculated for 1 of 12 months: 12% of $10,000 = $100",
        "Interest for 1 of 12 months: 12% of $10,000 = $100 for a full calendar year",
        "Interest for 1 of 12 months: 12% of $10,000 = $100 for two consecutive years",
        "Interest for a year calculated for 1 of 12 months: 12% of $10,000 = $100",
        "Interest for half a year calculated for 1 of 12 months: 12% of $10,000 = $100",
        "Interest for Q2 calculated for 1 of 12 months: 12% of $10,000 = $100",
        "Six-month depreciation for 1 of 12 months: 12% of $10,000 = $100",
        "Interest for 60 calendar days calculated for 30 of 365 days: 10% of $10,000 = $82.19",
        "Interest for 30 of 360 days and for 30 of 365 days: 10% of $10,000 = $82.19",
        "60-day interest for 30 of 365 days: 10% of $10,000 = $82.19",
        "60–day interest for 30 of 365 days: 10% of $10,000 = $82.19",
        "Interest for 30 of 365 days: 10% of $10,000 = $82.19 for 2 years",
        "Interest for 30 of 365 days: 10% of $10,000 = $82.19 for 2 fortnights",
        "Interest for 2 years: 10% of $10,000 = $1,000",
        "Interest: 10% of $10,000 = $1,000 for 2 fortnights",
        "Quarterly depreciation for 1 of 12 months: 20% of $5,000 = $83.33",
        "Quarterly straight-line depreciation for 1 of 12 months: 20% of $5,000 = $83.33",
        "Quarterly, straight-line depreciation for 1 of 12 months: 20% of $5,000 = $83.33",
        "Monthly depreciation for 2 of 26 fortnights: 10% of $26,000 = $200",
        "Weekly simple interest for 8 of 365 days: 10% of $36,500 = $80",
        "Quarterly depreciation for 5 of 12 months: 20% of $5,000 = $416.67",
        "WEEKLY interest for 8 of 365 DAYS: 10% of $36,500 = $80",
        "Fortnightly interest for 7 of 365 days: 10% of $36,500 = $70",
        "Fortnightly SIC for 3 of 52 weeks: 10% of $52,000 = $300",
        "Monthly interest for 30 of 365 days: 10% of $10,000 = $82.19",
        "Interest accrued quarterly for 1 of 12 months: 20% of $5,000 = $83.33",
        "Interest charged weekly for 8 of 365 days: 10% of $36,500 = $80",
        "Daily interest paid weekly for 14 of 365 days: 10% of $36,500 = $140",
        "Interest compounded daily for 30 of 365 days: 10% of $10,000 = $82.19",
        "Compound interest calculated monthly for 2 of 12 months: 12% of $10,000 = $200",
        "Compound interest calculated monthly for 2 of 12 months: 12% of $10,000 = $201",
        "Interest for 2 of 12 months: 12% of $10,000 = $200 compounded",
        "Compounding interest for 2 of 12 months: 12% of $10,000 = $200",
        "Interest compounds monthly for 2 of 12 months: 12% of $10,000 = $201",
        "Weekly GIC for 1 of 12 months: 12% of $10,000 = $100",
    ] {
        let found = calculations(text);
        assert_eq!(found.len(), 1, "{text}");
        assert_eq!(found[0].computed, "UNCHECKED");
        assert!(!found[0].matches && !found[0].exact);
        let report = with_line(text);
        assert_eq!(report.verdict(), ("REVIEW", EXIT_REVIEW), "{text}");
        assert!(report.reviews.iter().any(|r| r.contains("UNCHECKED")));
        assert!(report.error_classes.is_empty());
    }
    // A period changes no other rate, and one in another clause changes none.
    for text in [
        "GST for the quarter: 10% of $1,100 = $160",
        "Weekly super: 12% of $1,000 = $130",
        "12% of $1,000 = $130 per week",
        "Interest for the year: 10% of $10,000 = $1,100",
        "Interest: 10% of $10,000 = $1,100. Paid in 30 days",
        "Interest accrued for 30 days. 10% of $1,100 = $160",
        "Interest runs for 30 days; GST is 10% of $1,100 = $160",
    ] {
        let found = calculations(text);
        assert_eq!(found.len(), 1, "{text}");
        assert!(!found[0].matches, "{text}");
    }
}

#[test]
fn period_rates_use_the_written_basis_and_check_each_result() {
    for (sum, correct, wrong) in [
        (
            "Daily interest for 30 of 365 days: 10% of $10,000",
            "$82.19",
            "$81.97",
        ),
        (
            "Simple interest calculated monthly for 2 of 12 months: 12% of $10,000",
            "$200",
            "$201",
        ),
        (
            "Interest accrued daily for 30 of 365 days: 10% of $10,000",
            "$82.19",
            "$81.97",
        ),
        (
            "Interest paid weekly for 14 of 365 days: 10% of $36,500",
            "$140",
            "$141",
        ),
        (
            "Depreciation quarterly for 3 of 12 months: 20% of $5,000",
            "$250",
            "$251",
        ),
        (
            "Daily simple interest for 30 of 365 days: 10% of $10,000",
            "$82.19",
            "$81.97",
        ),
        (
            "Quarterly straight-line depreciation for 6 of 12 months: 20% of $5,000",
            "$500",
            "$501",
        ),
        (
            "Daily GIC for 2 of 52 weeks: 10% of $52,000",
            "$200",
            "$201",
        ),
        (
            "Weekly SIC for 3 of 52 weeks: 10% of $52,000",
            "$300",
            "$301",
        ),
        (
            "Weekly interest for 14 of 365 days: 10% of $36,500",
            "$140",
            "$141",
        ),
        (
            "Fortnightly interest for 28 of 366 days: 10% of $36,600",
            "$280",
            "$281",
        ),
        (
            "Quarterly, straight-line depreciation for 6 of 12 months: 20% of $5,000",
            "$500",
            "$501",
        ),
        (
            "Fortnightly interest for 2 of 26 fortnights: 10% of $26,000",
            "$200",
            "$201",
        ),
        (
            "Daily simple interest for 1 of 26 fortnights: 10% of $26,000",
            "$100",
            "$101",
        ),
        (
            "Weekly interest for 3 of 26 fortnights: 10% of $26,000",
            "$300",
            "$301",
        ),
        (
            "Fortnightly interest for 4 of 52 weeks: 10% of $52,000",
            "$400",
            "$401",
        ),
        (
            "Quarterly depreciation for 6 of 12 MONTHS: 20% of $5,000",
            "$500",
            "$501",
        ),
        (
            "Monthly depreciation for 2 of 4 quarters: 20% of $5,000",
            "$500",
            "$501",
        ),
        (
            "Daily interest for 1 of 365 days: 10% of $36,500",
            "$10",
            "$11",
        ),
        (
            "Monthly interest for 1 of 12 months: 12% of $10,000",
            "$100",
            "$1,300",
        ),
        (
            "Quarterly depreciation for 1 of 4 quarters: 20% of $5,000",
            "$250",
            "$251",
        ),
        ("Annual interest: 12% of $10,000", "$1,200", "$1,300"),
        (
            "Depreciation for 60 of 365 days: 20% of ($5,000 - $1,000)",
            "$131.51",
            "$800",
        ),
        (
            "Daily interest for 30 of 365 days: 10% of ($12,000 − $2,000)",
            "$82.19",
            "$1,000",
        ),
        (
            "Quarterly depreciation for 3 of 12 months: 20 per cent of ($4,000 + $1,000)",
            "$250",
            "$1,000",
        ),
        (
            "Depreciation for 2 of 12 months: 12% of ($8,000 + $2,000)",
            "$200",
            "$1,200",
        ),
        (
            "Interest for the 2025 income year: 12% of $10,000",
            "$1,200",
            "$1,300",
        ),
        (
            "Interest for 30 of 365 days: 10% of $10,000",
            "$82.19",
            "$81.97",
        ),
        (
            "Interest for 30 of 366 days: 10% of $10,000",
            "$81.97",
            "$82.19",
        ),
        (
            "Daily interest for 30 days: 10% of $10,000 / 365 x 30",
            "$82.19",
            "$81.97",
        ),
        (
            "Interest for 30 days: 10% of $10,000 × 30/365",
            "$82.19",
            "$81.97",
        ),
        (
            "Interest for 30 of 365 days: 10% × $10,000",
            "$82.19",
            "$81.97",
        ),
        (
            "Monthly interest for 1 of 12 months: 12% of $10,000 / 12",
            "$100",
            "$101",
        ),
        (
            "Depreciation for 60 of 360 days: 20% of ($36,000 × 60 / 360)",
            "$1,200",
            "$200",
        ),
        (
            "Daily interest for 30 days: 10% of ($10,000 ÷ 365 x 30)",
            "$82.19",
            "$6.76",
        ),
        (
            "Monthly interest for 1 of 12 months: 12% × ($10,000 / 12)",
            "$100",
            "$8.33",
        ),
        (
            "Depreciation for 60 of 365 days: 20% of ($5,000 - $1,000) * 60 ÷ 365",
            "$131.51",
            "$800",
        ),
        (
            "Interest for 30 of 365 days: 30/365 of $1,000",
            "$82.19",
            "$81.97",
        ),
    ] {
        let ok = with_line(&format!("{sum} = {correct}"));
        assert_eq!(ok.verdict(), ("PASS", EXIT_PASS), "{sum}");
        let bad = with_line(&format!("{sum} = {wrong}"));
        assert_eq!(bad.verdict(), ("BLOCK", EXIT_BLOCK), "{sum}");
    }
    for text in [
        "Monthly interest: 12% of $10,000 = $1,300; 2 + 2 = 5",
        "60-day depreciation: 20% of ($5,000 - $1,000) = $800; 2 + 2 = 5",
        "Depreciation for 60 of 365 days: 20% of $5,000 + $5 = $1,005 and 2 + 2 = 5",
        "Quarterly depreciation for 1 of 12 months: 20% of $5,000 + 20% of $1,000 = $1,200; GST: 10% of $1,000 = $99",
        "Interest for 30 days: 10% of $10,000 = $82.19 and 2 + 2 = 5",
    ] {
        let mixed = with_line(text);
        assert_eq!(mixed.verdict(), ("BLOCK", EXIT_BLOCK), "{text}");
        assert!(
            mixed.reviews.iter().any(|r| r.contains("UNCHECKED")),
            "{text}"
        );
    }
}

#[test]
fn period_rates_after_ordinary_sums_start_with_their_own_label() {
    let interest = "interest for 30 of 365 days: 10% of $10,000 = $82.19";
    for earlier in [
        "rent for 2 months: 2 + 2 = 4 and",
        "2 + 2 = 4 for two months followed by",
        "GST 10% of $100 = $10 then rent for 2 months: 2 + 2 = 4 and",
        "2 + 2 = 4, rent for 2 months: 3 + 3 = 6 alongside",
    ] {
        let text = format!("{earlier} {interest}");
        let found = calculations(&text);
        assert_eq!(found[0].text, interest, "{text}");
        assert_eq!(found[0].computed, "82.19", "{text}");
        assert_eq!(with_line(&text).verdict(), ("PASS", EXIT_PASS), "{text}");
        let wrong = text.replace("$82.19", "$81.97");
        assert_eq!(
            with_line(&wrong).verdict(),
            ("BLOCK", EXIT_BLOCK),
            "{wrong}"
        );
    }
    for join in ["followed by", "next to", "and GST:"] {
        let text = format!("rent for 2 months: 2 + 2 = 4 {join} 10% of $1,100 = $160");
        let sums = calculations(&text);
        assert_eq!(sums.len(), 2, "{text}");
        assert_eq!(sums[1].computed, "110.00", "{text}");
        assert_eq!(with_line(&text).verdict(), ("BLOCK", EXIT_BLOCK), "{text}");
    }
    for dependent in ["increase $1,000 by", "tax on"] {
        let text = format!("2 + 2 = 4 followed by {dependent} 10% of $1,000 = $1,100");
        assert_eq!(calculations(&text).len(), 1, "{text}");
    }
    for duration in [
        "2 months",
        "a full year",
        "30 of 365 days",
        "60 calendar days",
    ] {
        let second = "60-day depreciation: 20% of $5,000 = $1,000";
        let text = format!("2 + 2 = 4 for {duration} as well as {second}");
        let found = calculations(&text);
        assert_eq!(found.len(), 2, "{text}");
        assert_eq!(found[0].text, second, "{text}");
        assert_eq!(found[0].computed, "UNCHECKED", "{text}");
        assert_eq!(
            with_line(&text).verdict(),
            ("REVIEW", EXIT_REVIEW),
            "{text}"
        );
    }
}

#[test]
fn a_conflicting_duration_stays_with_its_result_before_another_equation() {
    let interest = "Interest for 30 of 365 days: 10% of $10,000 = $82.19";
    for suffix in [
        "and for 60 days as well as GST 10% of $1,100 = $110",
        "and for 2 years as well as GST 10% of $1,100 = $110",
        "and for 60 days as well as rent: 2 + 2 = 4",
        "and for 60 days GST 10% of $1,100 = $110",
        "and for 60 days 10% of $1,100 = $110",
        "and over two years 10% of $1,100 = $110",
        "and for two full years 10% of $1,100 = $110",
        "and during the two months 10% of $1,100 = $110",
        "and (60 days) GST 10% of $1,100 = $110",
        "and another 60 days 2 + 2 = 4",
        "and for 60 days rent 2 + 2 = 4",
        "and for 60 days followed by weekly rent 2 + 2 = 4",
        "and for 60 days and 2 + 2 = 4",
        "and for 60 days, 2 + 2 = 4",
        "and for 60 days followed by 2 + 2 = 4",
        "for six months as well as 2 + 2 = 4 for 30 days",
        "and for six months depreciation for 6 of 12 months: 20% of $5,000 = $500",
        "for 2 years and 2 + 2 = 4",
        "for six months and depreciation for 6 of 12 months: 20% of $5,000 = $500",
        "for 2 years then depreciation for 6 of 12 months: 20% of $5,000 = $500",
        "and for 60 days 2 + 2 = 4",
    ] {
        let text = format!("{interest} {suffix}");
        let found = calculations(&text);
        assert_eq!(found.len(), 2, "{text}");
        assert_eq!(found[0].computed, "UNCHECKED", "{text}");
        assert!(found[1].matches, "{text}");
        assert_eq!(
            with_line(&text).verdict(),
            ("REVIEW", EXIT_REVIEW),
            "{text}"
        );
    }
    for other in [
        "2 + 2 = 5",
        "depreciation for 6 of 12 months: 20% of $5,000 = $499",
    ] {
        let text = format!("{interest} and for 60 days then {other}");
        let report = with_line(&text);
        assert_eq!(report.verdict(), ("BLOCK", EXIT_BLOCK), "{text}");
        assert!(report.reviews.iter().any(|r| r.contains("UNCHECKED")));
    }
    for amount in ["$200", "$201"] {
        for (next, expected) in [
            ("GST: 10% of $1,100 = $110", "110.00"),
            ("weekly rent 2 + 2 = 4", "4.00"),
            ("monthly rent and fees 2 + 2 = 4", "4.00"),
            ("2 + 2 = 4", "4.00"),
            (
                "monthly interest for 2 of 12 months: 12% of $10,000 = $200",
                "200.00",
            ),
            (
                "depreciation for 6 of 12 months: 20% of $5,000 = $500",
                "500.00",
            ),
        ] {
            let text = format!(
                "Interest for 2 of 12 months: 12% of $10,000 = {amount} compounded monthly and {next}"
            );
            let found = calculations(&text);
            assert_eq!(found.len(), 2, "{text}");
            assert_eq!(found[0].computed, "UNCHECKED", "{text}");
            assert_eq!(found[1].computed, expected, "{text}");
            assert_eq!(
                with_line(&text).verdict(),
                ("REVIEW", EXIT_REVIEW),
                "{text}"
            );
        }
    }
    let text = "Interest for 2 of 12 months: 12% of $10,000 = $201 compounded monthly and monthly interest for 2 of 12 months: 12% of $10,000 = $190";
    let report = with_line(text);
    assert_eq!(report.verdict(), ("BLOCK", EXIT_BLOCK));
    assert_eq!(calculations(text)[1].computed, "200.00");
    // The second rate keeps its own review. It cannot excuse the wrong interest.
    for join in ["as well as", "along with", "together with", "but", "whilst"] {
        let wrong = interest.replace("$82.19", "$81.97");
        for second in [
            "quarterly GST: 10% of $1,100 = $110",
            "compound interest calculated monthly for 2 of 12 months: 12% of $10,000 = $200",
        ] {
            let text = format!("{wrong} {join} {second}");
            let found = calculations(&text);
            assert_eq!(found.len(), 2, "{text}");
            assert_eq!(found[0].computed, "82.19", "{text}");
            assert_eq!(found[1].computed, "UNCHECKED", "{text}");
            assert_eq!(with_line(&text).verdict(), ("BLOCK", EXIT_BLOCK), "{text}");
        }
    }
    for other in [
        "2 + 2 = 5 for 60 days",
        "GST 10% of $1,100 = $150 per month",
    ] {
        for join in ["as well as", "followed by", "next to"] {
            let text = format!("{interest} {join} {other}");
            let sums = calculations(&text);
            assert_eq!(sums.len(), 2, "{text}");
            assert!(sums[0].matches && !sums[1].matches, "{text}");
            assert_eq!(with_line(&text).verdict(), ("BLOCK", EXIT_BLOCK), "{text}");
        }
    }
    for dependent in [
        "increase $1,000 by 10% of $1,000 = $1,100",
        "tax on 50% of $10,000 = $1,500",
        "pay 5% to 10% of $1,000 = $50 to $100",
        "at 5% and 10% of $1,000 = $50 and $100",
    ] {
        let text = format!("{interest} followed by {dependent}");
        let sums = calculations(&text);
        assert_eq!(sums.len(), 1, "{text}");
        assert!(sums[0].matches, "{text}");
    }
    for other in [
        "and for 1 of 12 months: 12% of $10,000 = $100",
        "followed by 2 + 2 = 4 for 60 days",
        "as well as weekly rent: 2 + 2 = 4",
        "and weekly rent 2 + 2 = 4",
        "followed by monthly rent $2 + $2 = $4",
        "then 60-day rent 2 + 2 = 4",
        "then rent for two months 2 + 2 = 4",
        "together with weekly rent: 2 + 2 = 4",
        "but weekly rent: 2 + 2 = 4",
        "followed by 1/11 of $1,100 = $100 for six months",
        "next to 10% of $1,000 = $100 for 60 days",
        "as well as 2 + 2 = 4 for 60 days",
        "as well as 10% of $1,000 = $100 for 60 days",
        "as well as GST 10% of $1,100 = $110 per month",
        "together with 2 + 2 = 4 per week",
        "whilst 2 + 2 = 4 for 60 days",
        "as well as rent for two months: 2 + 2 = 4",
        "and then depreciation for 6 of 12 months: 20% of $5,000 = $500",
    ] {
        let text = format!("{interest} {other}");
        assert_eq!(with_line(&text).verdict(), ("PASS", EXIT_PASS), "{text}");
        let wrong = text.replace("$82.19", "$81.97");
        let sums = calculations(&wrong);
        assert_eq!(sums.len(), 2, "{wrong}");
        assert_eq!(sums[0].computed, "82.19", "{wrong}");
        assert!(sums[1].matches, "{wrong}");
        assert_eq!(
            with_line(&wrong).verdict(),
            ("BLOCK", EXIT_BLOCK),
            "{wrong}"
        );
    }
}

#[test]
fn a_period_before_the_next_subject_belongs_to_that_calculation() {
    for period in [
        "60-day",
        "for 60-day",
        "over 60 days of",
        "for the 30-day straight-line",
        "60-day, straight-line",
        "60 day, straight-line",
        "60-day and straight-line",
        "quarterly, straight-line",
        "60 day",
        "two-month",
        "monthly",
        "Q1",
        "half-year",
        "3 years",
        "quarterly",
        "12-week",
        "30-day straight-line",
        "60-days of",
        "1st quarter",
        "pro rata",
    ] {
        for join in ["and", "alongside", "compared with", "versus", "whereas"] {
            let second = format!("{period} depreciation: 20% of $5,000 = $1,000");
            for (first, verdict) in [
                ("GST: 10% of $1,100 = $110", ("REVIEW", EXIT_REVIEW)),
                ("GST: 10% of $1,100 = $150", ("BLOCK", EXIT_BLOCK)),
                (
                    "Interest for 30 of 365 days: 10% of $10,000 = $82.19",
                    ("REVIEW", EXIT_REVIEW),
                ),
                (
                    "Interest for 30 of 365 days: 10% of $10,000 = $81.97",
                    ("BLOCK", EXIT_BLOCK),
                ),
            ] {
                let text = format!("{first} {join} {second}");
                let sums = calculations(&text);
                assert_eq!(sums.len(), 2, "{text}");
                let depreciation = sums
                    .iter()
                    .find(|sum| sum.text == second)
                    .unwrap_or_else(|| panic!("{text}"));
                assert_eq!(depreciation.computed, "UNCHECKED", "{text}");
                let report = with_line(&text);
                assert_eq!(report.verdict(), verdict, "{text}");
            }
        }
    }
    // "Plus" remains an arithmetic operator, so the incomplete sum still blocks.
    let plus = "GST: 10% of $1,100 = $110 plus 60-day depreciation: 20% of $5,000 = $1,000";
    assert_eq!(with_line(plus).verdict(), ("BLOCK", EXIT_BLOCK));
    let first = "GST: 10% of $1,100 = $110";
    for next in [
        "for quarterly depreciation for 1 of 12 months: 20% of $5,000 = $83.33",
        "quarterly, straight-line depreciation for 1 of 12 months: 20% of $5,000 = $83.33",
        "quarterly and straight-line depreciation for 1 of 12 months: 20% of $5,000 = $83.33",
        "quarterly and monthly depreciation for 1 of 12 months: 20% of $5,000 = $83.33",
        "for 60-day depreciation for 6 of 12 months: 20% of $5,000 = $500",
    ] {
        let text = format!("{first} and {next}");
        assert_eq!(
            with_line(&text).verdict(),
            ("REVIEW", EXIT_REVIEW),
            "{text}"
        );
    }
    let interest = "Interest for 30 of 365 days: 10% of $10,000 = $82.19";
    let other = "depreciation for 6 of 12 months: 20% of $5,000 = $500";
    for tail in ["for 60 days", "over 3 months", "(60 days)"] {
        let text = format!("{interest} and {tail} {other}");
        let sums = calculations(&text);
        assert_eq!(sums.len(), 2, "{text}");
        assert_eq!(sums[0].computed, "UNCHECKED", "{text}");
        assert_eq!(sums[1].computed, "500.00", "{text}");
    }
}

#[test]
fn period_rates_keep_a_linked_duration_even_with_a_second_basis() {
    let basis = "depreciation for 6 of 12 months: 20% of $5,000 = $500";
    for lead in [
        "over 60 days of",
        "for two full years of",
        "for 60 days’",
        "during the 60 days of straight-line",
        "for 60 days",
    ] {
        for first in ["2 + 2 = 4", "GST: 10% of $1,100 = $110"] {
            let text = format!("{first} and {lead} {basis}");
            let sums = calculations(&text);
            assert_eq!(sums.len(), 2, "{text}");
            assert_eq!(sums[0].computed, "UNCHECKED", "{text}");
            assert!(sums[1].matches, "{text}");
            assert_eq!(
                with_line(&text).verdict(),
                ("REVIEW", EXIT_REVIEW),
                "{text}"
            );
        }
    }
    for (amount, verdict) in [("$82.19", EXIT_REVIEW), ("$81.97", EXIT_BLOCK)] {
        let text = format!(
            "Interest for 30 of 365 days: 10% of $10,000 = {amount} and over 60 days of {basis}"
        );
        let sums = calculations(&text);
        assert_eq!(sums.len(), 2, "{text}");
        assert_eq!(sums[0].computed, "82.19", "{text}");
        assert_eq!(sums[1].computed, "UNCHECKED", "{text}");
        assert_eq!(with_line(&text).verdict().1, verdict, "{text}");
    }
}

#[test]
fn a_second_sum_does_not_hide_the_period_result_or_inherit_its_basis() {
    let interest = "Interest for 30 of 365 days: 10% of $10,000 = $82.19";
    for (amount, other, verdict) in [
        ("$82.19", "2 + 2 = 4", ("PASS", EXIT_PASS)),
        ("$81.97", "2 + 2 = 4", ("BLOCK", EXIT_BLOCK)),
        ("$82.19", "2 + 2 = 5", ("BLOCK", EXIT_BLOCK)),
        ("$82.19", "GST 10% of $1,100 = $150", ("BLOCK", EXIT_BLOCK)),
        (
            "$82.19",
            "GST for the quarter: 10% of $1,100 = $110",
            ("PASS", EXIT_PASS),
        ),
        (
            "$81.97",
            "GST for the quarter: 10% of $1,100 = $110",
            ("BLOCK", EXIT_BLOCK),
        ),
        (
            "$82.19",
            "GST for the quarter 10% of $1,100 = $160",
            ("BLOCK", EXIT_BLOCK),
        ),
        (
            "$81.97",
            "rent for 2 months: 2 + 2 = 4",
            ("BLOCK", EXIT_BLOCK),
        ),
        (
            "$81.97",
            "depreciation for 6 of 12 months: 20% of $5,000 = $500",
            ("BLOCK", EXIT_BLOCK),
        ),
        (
            "$82.19",
            "depreciation for 6 of 12 months: 20% of $5,000 = $500",
            ("PASS", EXIT_PASS),
        ),
        (
            "$82.19",
            "depreciation for 6 of 12 months: 20% of $5,000 = $499",
            ("BLOCK", EXIT_BLOCK),
        ),
    ] {
        let first = interest.replace("$82.19", amount);
        let text = format!("{first} and {other}");
        let report = with_line(&text);
        assert_eq!(report.verdict(), verdict, "{text}");
        assert!(report.reviews.is_empty(), "{text}");
        let found = calculations(&text);
        assert_eq!(found.len(), 2, "{text}");
        assert_eq!(found[0].text, first);
        assert_eq!(found[0].computed, "82.19");
    }
    let annual = "Interest: 10% of $10,000 = $1,000 and GST for the quarter: 10% of $1,100 = $110";
    assert_eq!(with_line(annual).verdict(), ("PASS", EXIT_PASS));
    let wrong = interest.replace("$82.19", "$81.97");
    let other = "depreciation for 6 of 12 months: 20% of $5,000 = $500";
    for join in ["alongside", "compared with", "versus"] {
        for (first, second, expected) in [
            (interest.to_string(), other.to_string(), ("PASS", EXIT_PASS)),
            (wrong.clone(), other.to_string(), ("BLOCK", EXIT_BLOCK)),
            (
                interest.to_string(),
                other.replace("$500", "$499"),
                ("BLOCK", EXIT_BLOCK),
            ),
        ] {
            let text = format!("{first} {join} {second}");
            let sums = calculations(&text);
            assert_eq!(sums.len(), 2, "{text}");
            assert_eq!(sums[0].computed, "82.19", "{text}");
            assert_eq!(sums[1].computed, "500.00", "{text}");
            assert_eq!(with_line(&text).verdict(), expected, "{text}");
        }
        for label in [
            "GST for the quarter: 10% of $1,100 = $110",
            "rent for 2 months: 2 + 2 = 4",
        ] {
            let good = format!("{interest} {join} {label}");
            let bad = format!("{wrong} {join} {label}");
            assert_eq!(with_line(&good).verdict(), ("PASS", EXIT_PASS), "{good}");
            assert_eq!(with_line(&bad).verdict(), ("BLOCK", EXIT_BLOCK), "{bad}");
        }
        let text = format!("{interest} and for 60 days {join} {other}");
        assert_eq!(
            with_line(&text).verdict(),
            ("REVIEW", EXIT_REVIEW),
            "{text}"
        );
    }
    let monthly = format!("{wrong} alongside monthly interest: 12% of $10,000 = $100");
    let report = with_line(&monthly);
    assert_eq!(report.verdict(), ("BLOCK", EXIT_BLOCK));
    assert!(report.reviews.iter().any(|r| r.contains("UNCHECKED")));
    for text in [
        format!("{wrong} followed by 2 + 2 = 4"),
        format!("{wrong} then depreciation for 6 of 12 months: 20% of $5,000 = $500"),
        format!("{wrong}, depreciation for 6 of 12 months: 20% of $5,000 = $500"),
        format!("{wrong} AND depreciation for 6 of 12 months: 20% of $5,000 = $500"),
    ] {
        assert_eq!(with_line(&text).verdict(), ("BLOCK", EXIT_BLOCK), "{text}");
    }
    for text in [
        format!("{interest}k and 2 + 2 = 4"),
        format!("{interest}k followed by 2 + 2 = 4"),
        format!("{interest}k alongside 2 + 2 = 4"),
        format!("{interest}k as well as 2 + 2 = 4"),
    ] {
        let unread = with_line(&text);
        assert_eq!(unread.verdict(), ("BLOCK", EXIT_BLOCK), "{text}");
        assert!(unread.reviews.is_empty(), "{text}");
        let sums = calculations(&text);
        assert_eq!(sums.len(), 2, "{text}");
        assert!(sums[0].computed.starts_with("could not read:"), "{text}");
        assert_eq!(sums[1].computed, "4.00", "{text}");
    }
    for join in ["as well as", "with"] {
        let unread = format!("{interest}k {join} wages $2 + super $2 = $4");
        let sums = calculations(&unread);
        assert_eq!(sums.len(), 2, "{unread}");
        for sum in sums {
            assert!(sum.computed.starts_with("could not read:"), "{unread}");
            assert!(!sum.matches, "{unread}");
        }
        let report = with_line(&unread);
        assert_eq!(report.verdict(), ("BLOCK", EXIT_BLOCK), "{unread}");
        assert!(report.reviews.is_empty(), "{unread}");
    }
    let conflict = format!("{interest} for 60 days and 2 + 2 = 4");
    assert_eq!(with_line(&conflict).verdict(), ("REVIEW", EXIT_REVIEW));
    let invalid = with_line("Interest for 30 of 0 days: 10% of $10,000 = $0");
    assert_eq!(invalid.verdict(), ("BLOCK", EXIT_BLOCK));
}

#[test]
fn dollars_plus_a_bare_percentage_is_ambiguous() {
    // `$1,000 + 10%` is `$1,000.10` in exact arithmetic and `$1,100` to a
    // reader, so neither total passes.
    for text in [
        "$1,000 + 10% = $1,100",
        "$1,000 + 10% = $1,000.10",
        "$1,000 - 10% = $900",
        "10% + $1,000 = $1,000.10",
        "$1,000 at 30% + $500 = $500.30",
    ] {
        let found = calculations(text);
        assert_eq!(found.len(), 1, "{text}");
        assert!(
            found[0]
                .computed
                .starts_with("ambiguous: a bare percentage"),
            "{text}: {}",
            found[0].computed
        );
    }
    for text in [
        "$1,000 + 10% × $1,000 = $1,100",
        "$1,000 × (1 + 10%) = $1,100",
        "$1,000 × (100% - 30%) = $700",
        "1 - 30% = 0.7",
        "5% + 2% = 7%",
    ] {
        assert!(calculations(text)[0].matches, "{text}");
    }
}

#[test]
fn calculations_that_share_a_boundary_character_are_each_read() {
    // The scan resumes at a result's last character, which may be the
    // character before the next calculation.
    for (text, ok) in [
        ("2 + 3 = 5;4 + 5 = 10", [true, false]),
        ("2 + 3 = 5%4 + 5 = 10", [true, false]),
        ("(2 + 3 = 5)(4 + 5 = 10)", [true, false]),
    ] {
        let found: Vec<bool> = calculations(text).iter().map(|c| c.matches).collect();
        assert_eq!(found, ok, "{text}");
    }
}

#[test]
fn a_long_line_is_scanned_whole() {
    // A sum with no number after `=`, of 9 terms or of 20,000, took a
    // backtracking scan past its limit, so it gave up on the line. The scan
    // now runs in linear time and reads the wrong sum after it.
    let report = with_line("1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 + 1 = x, and 2 + 2 = 5");
    assert_eq!(
        report.blocks,
        ["calculation does not reperform: 2 + 2 = 5 (computes to 4.00)"]
    );
    assert!(report.reviews.is_empty(), "{:?}", report.reviews);
    let long = format!("{}1 = x, and 2 + 2 = 5", "1 + ".repeat(20_000));
    let started = std::time::Instant::now();
    let found = calculations(&long);
    // Linear time is the `regex` crate's guarantee; the clock only catches
    // a return to backtracking, so its bound is loose.
    let elapsed = started.elapsed();
    assert_eq!(found.len(), 1);
    assert_eq!(
        (found[0].text.as_str(), found[0].matches),
        ("2 + 2 = 5", false)
    );
    assert!(elapsed < std::time::Duration::from_secs(30), "{elapsed:?}");
}

#[test]
fn a_date_among_a_sums_operands_blocks() {
    // A date alone before `=` is prose, as in `Lodged 1/7/2026 = 2026`; with
    // other operands the gate cannot tell what the sum adds, right or wrong.
    for line in [
        "Rent 1/7/2025 + 2 + 2 = 5",
        "Rent 1/7/2025 + 2 + 2 = 4",
        "Lodged 1/7/2026 = 2026 + 1 = 2028",
    ] {
        let report = with_line(line);
        assert_eq!(
            report.verdict().1,
            EXIT_BLOCK,
            "{line}: {:?}",
            report.blocks
        );
        assert!(
            report
                .blocks
                .iter()
                .any(|b| b.contains("a date stands in the sum")),
            "{line}: {:?}",
            report.blocks
        );
    }
}

#[test]
fn a_number_before_a_slash_is_not_part_of_a_date() {
    // `DATE` needs a boundary on each side, so `123/4/2025` is a quotient.
    let found = calculations("123/4/2025 * 4 * 2025 = 123");
    assert_eq!(found.len(), 1);
    assert!(found[0].matches, "{}", found[0].computed);
    assert!(with_line("123/4/2025 * 4 * 2025 = 123").blocks.is_empty());
}

#[test]
fn a_calculation_after_a_word_and_a_hyphen_blocks() {
    // A hyphen or dash joined to a word before the first amount may be a
    // sign, as in `Net-150`, or a hyphen, as in `Quarterly-$12,000`, so the
    // gate cannot tell what the sum is, right or wrong.
    for text in [
        "Quarterly-$12,000/4 = $3,500",
        "Quarterly-$12,000/4 = $3,000",
        "x-100/4 = 30",
        "x–100/4 = 25",
    ] {
        let found = calculations(text);
        assert_eq!(found.len(), 1, "{text}");
        assert!(
            !found[0].matches && found[0].computed.starts_with("could not read"),
            "{text}: {}",
            found[0].computed
        );
    }
}

#[test]
fn a_calculation_the_gate_cannot_read_whole_blocks() {
    // A math symbol the gate does not read, text joined to the first amount
    // that may be its sign or digit group, or text after the result that may
    // change it means the gate cannot reperform the line, so it blocks, right
    // or wrong. Each row is (text, blocks).
    let rows = [
        // Symbols the gate does not read, as an operator or as `=`.
        ("5 · 3 = 16", true),
        ("5 · 3 = 15", true),
        ("5 ∗ 3 = 16", true),
        ("10 ∕ 2 = 4", true),
        ("5 ＋ 3 = 9", true),
        ("2 + 3 ＝ 6", true),
        ("2 + 3 ≈ 7", true),
        ("2 + 3 ≈ 5", true),
        ("2 + 3 = 5·2", true),
        ("2 + 3 = 5^2", true),
        ("2 + 3 = 5 ≈ 6", true),
        // Operators outside `\p{Sm}` (in `INTERRUPTED` only).
        ("5 • 3 = 16", true),
        ("5 • 3 = 15", true),
        ("5 ✕ 3 = 16", true),
        ("5 ✖ 3 = 16", true),
        ("5 ➕ 3 = 9", true),
        ("5 ➖ 3 = 1", true),
        ("5 ➗ 2 = 3", true),
        ("5 ＊ 3 = 16", true),
        ("10 ／ 2 = 4", true),
        (r"5 \times 3 = 16", true),
        (r"5\times3 = 16", true),
        (r"5 \cdot 3 = 16", true),
        (r"10 \div 2 = 4", true),
        // Operators written as words, a colon or a Cyrillic `х`, which the
        // gate does not read, right or wrong.
        ("$1,000 less $200 = $900", true),
        ("$1,000 less $200 = $800", true),
        ("5 times 3 = 16", true),
        ("5 TIMES 3 = 15", true),
        ("2 plus 3 = 6", true),
        ("5 minus 3 = 1", true),
        ("10 divided by 2 = 4", true),
        ("5 multiplied by 3 = 16", true),
        ("$1,000 less $200 + $50 = $850", true),
        ("10 : 2 = 4", true),
        ("10:2 = 4", true),
        ("5 х 3 = 16", true),
        ("5 Х 3 = 15", true),
        ("5х3 = 16", true),
        ("2 + 3 = 5 х 2", true),
        // An `=` drawn outside `\p{Sm}`.
        ("2 + 3 ꞊ 6", true),
        ("2 + 3 ═ 6", true),
        ("2 + 3 ═ 5", true),
        // An apostrophe that groups digits.
        ("1'000 + 1 = 1'002", true),
        ("1’000 + 1 = 1’001", true),
        ("$1'000 + $1 = $1'001", true),
        ("2 + 3 = 5'000", true),
        // Still read, or not a calculation.
        ("Fees less than $100; 2 + 3 = 5", false),
        ("Meeting at 12:30", false),
        ("Total: 2 + 3 = 5", false),
        ("'2 + 3 = 5'", false),
        ("Client's 2 + 3 = 5", false),
        ("═══ 2 + 3 = 5", false),
        // A dash joined to a word, or after `:`, before the first amount.
        ("AUD-150 + 200 = 350", true),
        ("AUD-150 + 200 = 50", true),
        ("Net–150 + 200 = 350", true),
        ("Net: – 150 + 200 = 350", true),
        ("Net: - 150 + 200 = 350", true),
        ("| – 150 + 200 = 350 |", true),
        ("• – 150 + 200 = 350", true),
        ("Net, – 150 + 200 = 350", true),
        ("[ – 150 + 200 = 350 ]", true),
        ("\" – 150 + 200 = 350\"", true),
        ("' – 150 + 200 = 350'", true),
        // A leading dash other than a list marker's hyphen.
        ("– 150 + 200 = 350", true),
        ("– 150 + 200 = 50", true),
        ("- 150 + 200 = 350", false),
        // After a word and a space, a dash separates.
        ("Net — 150 + 200 = 350", false),
        // A digit group, a sign or a scale word after the result.
        ("$100 + $50 = $150 k", true),
        ("2 + 3 = 5 k", true),
        ("$100 + $50 = $150 million", true),
        ("$100 + $50 = $150 bln", true),
        ("$100 + $50 = $150 mln", true),
        ("$100 + $50 = $150 mill", true),
        ("$100 + $50 = $150 tn", true),
        ("$100 + $50 = $150-million", true),
        ("2 + 3 = 5 %", true),
        ("10% × 10 = 1 %", true),
        ("$100 + $50 = $150-$10", true),
        ("$100 + $50 = $150 000", true),
        ("1 000 + 1 = 1 002", true),
        ("2 + 3 = 5-1", true),
        ("2 + 3 = 5 -1 = 3", true),
        // A minus spaced on one side, or an operator joined to the next
        // amount only, before an `=` no read calculation ends.
        ("$1,000 -200 = $900", true),
        ("$1,000- 200 = $900", true),
        // A one-sided minus can also precede a calculation the gate reads.
        ("$1,000- 200 + 50 = 250", true),
        ("$1,000- $200 + $50 = $250", true),
        ("$1,000 -200 + 50 = -150", true),
        ("$1,000 -$200 + $50 = -$150", true),
        ("20%- 5% + 2% = 7%", true),
        ("20% -5% + 2% = -3%", true),
        ("$1,000 - 200 + 50 = $850", false),
        ("In 2026, -200 + 50 = -150", false),
        ("In 2025-26 $200 + $50 = $250", false),
        ("$12,000/4 = $3,000 per quarter, x4 = $13,000", true),
        ("$1,000 -200 = $800", true),
        ("$3,000 per quarter, x4 = $12,000", true),
        // A result after a comma.
        ("$100 + $50 = in all, $160", true),
        // A read calculation after a word is still this `=`'s result.
        ("$100 + $50 = about $160 + $16 = $176", true),
        ("2 + 3 = roughly 6 × 1 = 6", true),
        // Still read, or not a calculation.
        ("$100 + $50 = $150 per week", false),
        ("$100 + $50 = $150-ish", false),
        ("$12,000/4 = $3,000 per quarter", false),
        ("In 2026 $100 + $50 = $150", false),
        ("Item 2 = $100", false),
        ("Income ≤ $18,200", false),
        ("2 + 3 = 5 < 6", false),
        ("| 2 + 3 = 5 | $200 |", false),
        ("2 + 3 = 5, and 1 + 1 = 2", false),
        ("10% × 10 = 1", false),
        ("2% + 3% = 5%", false),
        ("• 2 + 3 = 5", false),
        ("2 + 3 = 5 ✓", false),
        ("Note ✓ 1", false),
        ("• 1 item", false),
        ("2 + 3 = 5 • next", false),
        ("5 ★ items; 2 + 2 = 4", false),
        ("Item 5 ✓; 2 + 2 = 4", false),
        (r"5 \text{ items}; 2 + 2 = 4", false),
    ];
    let wrong: Vec<String> = rows
        .iter()
        .filter_map(|&(text, blocks)| {
            let report = with_line(text);
            let exit = report.verdict().1;
            let unread = report.blocks.iter().any(|b| b.contains("could not read"));
            let right = if blocks {
                exit == EXIT_BLOCK && unread
            } else {
                exit == EXIT_PASS
            };
            (!right).then(|| {
                format!(
                    "{text} (blocks: {blocks}): exit {exit}, {:?}",
                    report.blocks
                )
            })
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn one_sided_subtraction_cannot_drop_a_bracketed_amount() {
    for (line, tail) in [
        ("(20%)- 5% + 2% = 7%", "5% + 2% = 7%"),
        ("(20%) -5% + 2% = -3%", "-5% + 2% = -3%"),
        ("($1,000)- $200 + $50 = $250", "$200 + $50 = $250"),
        ("($1,000) -$200 + $50 = -$150", "-$200 + $50 = -$150"),
        ("(-$1,000)– $200 + $50 = $250", "$200 + $50 = $250"),
        ("$1,000− $200 + $50 = $250", "$200 + $50 = $250"),
        ("$1,000- [200 + 50 = 250]", "200 + 50 = 250"),
        ("$1,000- {200 + 50 = 250}", "200 + 50 = 250"),
        ("$1,000 -[200 + 50 = 250]", "200 + 50 = 250"),
        ("$1,000 -{200 + 50 = 250}", "200 + 50 = 250"),
        ("$1,000-[200 + 50 = 250]", "200 + 50 = 250"),
        ("(( $1,000 ) )- $200 + $50 = $250", "$200 + $50 = $250"),
        ("(( $1,000 ) ) -$200 + $50 = -$150", "-$200 + $50 = -$150"),
        ("{{ 20% } }- 5% + 2% = 7%", "5% + 2% = 7%"),
        ("(100 -4)- 5 + 2 = 7", "5 + 2 = 7"),
        ("((100 -4) )- 5 + 2 = 7", "5 + 2 = 7"),
        ("(100 -4-1)- 5 + 2 = 7", "5 + 2 = 7"),
        ("([ 100 ] -4-1)- 5 + 2 = 7", "5 + 2 = 7"),
        ("(100/4 -2)- 5 + 2 = 7", "5 + 2 = 7"),
        ("$100,000x(1/7/2025) -5 + 2 = -3", "-5 + 2 = -3"),
        ("$100,000x(1/7/2025)- adjustment 5 + 2 = 7", "5 + 2 = 7"),
        ("$100,000/(1/7/2025)- adjustment 5 + 2 = 7", "5 + 2 = 7"),
        ("-$1,000- $200 + $50 = $250", "$200 + $50 = $250"),
        ("-$1,000 -$200 + $50 = -$150", "-$200 + $50 = -$150"),
    ] {
        assert_unread_tail(line, tail);
    }
    for (open, close) in [('(', ')'), ('[', ']'), ('{', '}')] {
        for minus in ["-", "- ", " -", " - "] {
            let line = format!("$1,000{minus}{open}200 + 50 = 250{close}");
            assert_eq!(with_line(&line).verdict().1, EXIT_BLOCK, "{line}");
        }
    }
    for line in [
        "Note ( [ 1 } ) -200 + 50 = -150",
        "( { [ $1,000 ] } )-[200 + 50 = 250]",
    ] {
        assert_eq!(with_line(line).verdict().1, EXIT_BLOCK, "{line}");
    }
    let brackets = [('(', ')'), ('[', ']'), ('{', '}')];
    for (outer_open, outer_close) in brackets {
        for (inner_open, inner_close) in brackets {
            for open_space in ["", " "] {
                for close_space in ["", " "] {
                    let line = format!(
                        "{outer_open}{open_space}{inner_open} $1,000 {inner_close}{close_space}{outer_close}- $200 + $50 = $250"
                    );
                    assert_eq!(with_line(&line).verdict().1, EXIT_BLOCK, "{line}");
                }
            }
        }
    }
    for line in [
        "Note 1- [200 + 50 = 250]",
        "Note 1 -[200 + 50 = 250]",
        "Note (( 1 ) ) -200 + 50 = -150",
        "Note ((1)) -200 + 50 = -150",
        "Item [ [ 12.5 ] ] -200 + 50 = -150",
        "Ref AB: { [ ( 100/4/2 ) ] } -200 + 50 = -150",
        "At [ [ 2026-06-30 ] ] -200 + 50 = -150",
        "Box (1/7/2025) -5 + 2 = -3",
        "Tax (1/7/2025) -5 + 2 = -3",
        "Reference: (100-4) -5 + 2 = -3",
        "Period (( 30/6/2026 ) ) -200 + 50 = -150",
    ] {
        assert_eq!(with_line(line).verdict().1, EXIT_PASS, "{line}");
    }
}

#[test]
fn a_date_or_financial_year_can_label_a_signed_calculation() {
    for (line, equation) in [
        ("At 30/6/2026 -200 + 50 = -150", "-200 + 50 = -150"),
        ("At (30/6/2026) -200 + 50 = -150", "-200 + 50 = -150"),
        ("At 2026-06-30 -200 + 50 = -150", "-200 + 50 = -150"),
        ("In 2025-26 -5 + 2 = -3", "-5 + 2 = -3"),
        ("For 2025-26 -5 + 2 = -3", "-5 + 2 = -3"),
        ("In 2026 -5 + 2 = -3", "-5 + 2 = -3"),
        ("For 2026 -5 + 2 = -3", "-5 + 2 = -3"),
        ("At 30/6/2026 (-5 + 2 = -3)", "(-5 + 2 = -3"),
        ("FY2025-26 (-5 + 2 = -3)", "(-5 + 2 = -3"),
        ("FY 2026 -5 + 2 = -3", "-5 + 2 = -3"),
        ("Financial year 2026 -5 + 2 = -3", "-5 + 2 = -3"),
        ("FY2025-26\t-5% + 2% = -3%", "-5% + 2% = -3%"),
        ("FY 2025–26 −5% + 2% = −3%", "−5% + 2% = −3%"),
    ] {
        let found = calculations(line);
        assert_eq!(found.len(), 1, "{line}");
        assert_eq!(found[0].text, equation, "{line}");
        assert!(found[0].matches, "{line}: {}", found[0].computed);
    }
}

#[test]
fn a_period_cannot_hide_a_one_sided_minus() {
    for line in ["FY2025-26- 5 + 2 = 7", "2025-99-99- 5 + 2 = 7"] {
        assert_unread_tail(line, "5 + 2 = 7");
    }
    assert_unread_tail("80/30/6/2026 -5 + 2 = -3", "-5 + 2 = -3");
    let labels = [
        "30/6/2026",
        "2026-06-30",
        "Date:30/6/2026",
        "Date: 2026-06-30",
        "Date:(30/6/2026)",
        "Date:[30/6/2026]",
        "Date: ( [2026-06-30] )",
        "FY2025-26",
        "FY 2026",
        "Financial year 2026",
        "In 2025-26",
        "For 2025-26",
        "In 2026",
        "For 2026",
        "(30/6/2026)",
        "[FY2025-26]",
    ];
    let steps = [
        ("-5 + 2 = -3", "-5 + 2 = -3"),
        ("5 + 2 = 7", "5 + 2 = 7"),
        ("(-5 + 2 = -3)", "(-5 + 2 = -3"),
        ("$5 + $2 = $7", "$5 + $2 = $7"),
    ];
    for label in labels {
        for delimiter in [" ", ": ", ", ", ":"] {
            for (expression, tail) in steps {
                // A bare number after a digit can still trigger the existing
                // grouped-number check. Test standalone forms that it reads.
                if !expression.starts_with(|c: char| c.is_ascii_digit()) {
                    let standalone = format!("{label}{delimiter}{expression}");
                    let found = calculations(&standalone);
                    assert_eq!(found.len(), 1, "{standalone}");
                    assert_eq!(found[0].text, tail, "{standalone}");
                    assert!(found[0].matches, "{standalone}: {}", found[0].computed);
                }

                for before in ["$1,000- ", "$1,000 -", "($1,000)− ", "($1,000) −"] {
                    let line = format!("{before}{label}{delimiter}{expression}");
                    assert_unread_tail(&line, tail);
                }
            }
        }
    }
}

#[test]
fn a_colon_can_join_a_date_label_to_its_value() {
    let line = "Date:30/6/2026 -5 + 2 = -3";
    let found = calculations(line);
    assert_eq!(found.len(), 1, "{line}");
    assert_eq!(found[0].text, "-5 + 2 = -3", "{line}");
    assert!(found[0].matches, "{line}: {}", found[0].computed);
}

#[test]
fn a_named_bracketed_date_cannot_hide_a_right_spaced_minus() {
    assert_unread_tail("$1,000- Date:(30/6/2026), $5 + $2 = $7", "$5 + $2 = $7");
}

#[test]
fn a_named_bracketed_date_cannot_hide_a_left_spaced_minus() {
    assert_unread_tail("$1,000 -Date:[30/6/2026]: -$5 + $2 = -$3", "-$5 + $2 = -$3");
}

#[test]
fn a_finished_calculation_does_not_supply_an_operand_to_the_next() {
    for period in ["Date:(30/6/2026)", "Date:[30/6/2026]"] {
        for sum in ["-5 + 2 = -3", "5 + 2 = 7"] {
            let line = format!("2 + 2 = 4-{period}, {sum}");
            let found = calculations(&line);
            assert_eq!(found.len(), 2, "{line}");
            assert_eq!(found[0].text, "2 + 2 = 4", "{line}");
            assert_eq!(found[1].text, sum, "{line}");
            for calc in found {
                assert!(calc.matches, "{line}: {}", calc.computed);
            }
            assert_eq!(with_line(&line).verdict().1, EXIT_PASS, "{line}");
        }
    }
}

#[test]
fn a_finished_calculation_cannot_hide_a_new_operand_before_a_period() {
    let line = "2 + 2 = 4, $1,000- Date:(30/6/2026), $5 + $2 = $7";
    let found = calculations(line);
    assert_eq!(found.len(), 2, "{line}");
    assert!(found[0].matches, "{line}");
    assert!(!found[1].matches, "{line}");
    assert_eq!(with_line(line).verdict().1, EXIT_BLOCK, "{line}");
}

#[test]
fn numeric_suffixes_of_references_and_fractions_are_not_operands() {
    let mut failures = Vec::new();
    for (line, expected) in [
        ("Ref A1 -5 + 2 = -3", 1),
        ("2 + 2 = 4, Ref A1 -5 + 2 = -3", 2),
        ("Ref A1-Date:(30/6/2026), $5 + $2 = $7", 1),
        ("Ref A1,234 -5 + 2 = -3", 1),
        ("Ref AB-123 -5 + 2 = -3", 1),
        ("Ref AB−123 -5 + 2 = -3", 1),
        ("Ref AB#123 -5 + 2 = -3", 1),
        ("Ref AB:123 -5 + 2 = -3", 1),
        ("Note 1/11 -5 + 2 = -3", 1),
        ("Ref AB-123 -Date:(30/6/2026), $5 + $2 = $7", 1),
        ("Note 1/11- Date:(30/6/2026), $5 + $2 = $7", 1),
    ] {
        let found = calculations(line);
        let exit = with_line(line).verdict().1;
        if found.len() != expected || found.iter().any(|calc| !calc.matches) || exit != EXIT_PASS {
            let output: Vec<_> = found.iter().map(|calc| &calc.computed).collect();
            failures.push(format!("{line}: exit {exit}, {output:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn a_numbered_list_marker_does_not_supply_an_operand() {
    for marker in ["1)", "2.", "12)", "Item (1)", "Note (2)"] {
        let line = format!("{marker} -5 + 2 = -3");
        let found = calculations(&line);
        assert_eq!(found.len(), 1, "{line}");
        assert_eq!(found[0].text, "-5 + 2 = -3", "{line}");
        assert!(found[0].matches, "{line}: {}", found[0].computed);
        assert_eq!(with_line(&line).verdict().1, EXIT_PASS, "{line}");
    }
}

#[test]
fn a_plain_numbered_reference_does_not_supply_an_operand() {
    for marker in [
        "Ref 1",
        "Ref. 1",
        "Ref: 1",
        "Ref:(1)",
        "Ref AB:123",
        "Ref AB:(123)",
        "Ref AB(1)",
        "Ref AB (1)",
        "Ref AB 2",
        "Ref ab(1)",
        "Reference: AB(1)",
        "Ref:AB:123",
        "ref AB: 123",
        "Reference: AZ:12",
        "Ref ab:123",
        "Reference: ab:123",
        "Ref INV-1:2",
        "Ref file_id:3",
        "Reference: (1)",
        "Item 1",
        "Step 2",
        "Section 1.2",
    ] {
        let line = format!("{marker} -5 + 2 = -3");
        let found = calculations(&line);
        assert_eq!(found.len(), 1, "{line}");
        assert_eq!(found[0].text, "-5 + 2 = -3", "{line}");
        assert!(found[0].matches, "{line}: {}", found[0].computed);
        assert_eq!(with_line(&line).verdict().1, EXIT_PASS, "{line}");
    }
    assert_unread_tail("Ref: $1000 -$5 + $2 = -$3", "-$5 + $2 = -$3");
    assert_unread_tail("Ref AB:$1000 -$5 + $2 = -$3", "-$5 + $2 = -$3");
    assert_unread_tail("Ref AB:1,000 -5 + 2 = -3", "-5 + 2 = -3");
    assert_unread_tail("Ref AB($1,000) -5 + 2 = -3", "-5 + 2 = -3");
    assert_unread_tail("Reference amount(1000) -5 + 2 = -3", "-5 + 2 = -3");
}

#[test]
fn a_colon_can_join_a_label_to_an_unmarked_number() {
    for amount in [
        "Gross:1,000",
        "Gross:1000",
        "Gross:1,000.50",
        "Gross:10.25",
        "Gross2:1,000",
        "Gross (AUD):1000",
        "Line total:1000",
        "Case amount:1200",
        "Reference amount:1200",
        "REFERENCE AMOUNT:1000",
    ] {
        assert_unread_tail(&format!("{amount}- 5 + 2 = 7"), "5 + 2 = 7");
        assert_unread_tail(&format!("{amount} -5 + 2 = -3"), "-5 + 2 = -3");
    }
}

#[test]
fn numeric_colons_do_not_supply_an_operand() {
    for label in ["Time:12:30", "At 12:30", "Ratio 2:1", "Cutoff 09:05"] {
        let line = format!("{label} -5 + 2 = -3");
        let found = calculations(&line);
        assert_eq!(found.len(), 1, "{line}");
        assert_eq!(found[0].text, "-5 + 2 = -3", "{line}");
        assert!(found[0].matches, "{line}: {}", found[0].computed);
        assert_eq!(with_line(&line).verdict().1, EXIT_PASS, "{line}");
    }
}

#[test]
fn a_colon_can_join_a_label_to_a_grouped_operand() {
    for amount in ["Gross:(1,000)", "Gross:((-20))", "Gross:( 1,000 )"] {
        assert_unread_tail(&format!("{amount}- 5 + 2 = 7"), "5 + 2 = 7");
        assert_unread_tail(&format!("{amount} -5 + 2 = -3"), "-5 + 2 = -3");
    }
}

#[test]
fn a_one_sided_minus_cannot_drop_an_amount_joined_to_a_label() {
    for amount in [
        "Net-$1",
        "Net–$1,000",
        "Net$1,000",
        "Net-($1,000)",
        "Net-(1,000)",
        "Net(1,000)",
        "Net-1000/4/2",
        "Net A$1,000",
        "Net:$-1000",
        "Net A$−1,000",
        "Net:($-1,000)",
        "Net-$1,000/4",
        "Net-$1,000x4",
        "Rate-20%",
    ] {
        assert_unread_tail(&format!("{amount}- 2 + 3 = 5"), "2 + 3 = 5");
        assert_unread_tail(&format!("{amount} -2 + 3 = 1"), "-2 + 3 = 1");
    }
}

#[test]
fn a_one_sided_minus_cannot_drop_a_compact_currency_product() {
    for amount in ["$1000x4", "$1,000X 4", "1000 x$4", "Gross:(1000X$4)"] {
        assert_unread_tail(&format!("{amount}- $5 + $2 = $7"), "$5 + $2 = $7");
        assert_unread_tail(&format!("{amount} -$5 + $2 = -$3"), "-$5 + $2 = -$3");
    }
}

#[test]
fn a_one_sided_minus_cannot_drop_a_currency_quotient() {
    assert_unread_tail("$1,000/4- $200 + $50 = $250", "$200 + $50 = $250");
    assert_unread_tail("$1,000/4 -$200 + $50 = -$150", "-$200 + $50 = -$150");
    assert_unread_tail("($1,000/ 4)- $200 + $50 = $250", "$200 + $50 = $250");
    assert_unread_tail("( $1,000 /4 ) -$200 + $50 = -$150", "-$200 + $50 = -$150");
    assert_unread_tail("Gross:$1,000/ 4- $200 + $50 = $250", "$200 + $50 = $250");
}

#[test]
fn a_one_sided_minus_cannot_drop_a_grouped_currency_slash_chain() {
    let mut failures = Vec::new();
    for first_slash in ["/", "/ ", " /"] {
        for second_slash in ["/", "/ ", " /"] {
            for amount in [
                format!("$1,000{first_slash}4{second_slash}2"),
                format!("($1,000{first_slash}4{second_slash}2)"),
                format!("($1,000{first_slash}4){second_slash}2"),
                format!("$1,000{first_slash}(4{second_slash}2)"),
            ] {
                for suffix in ["- $200 + $50 = $250", " -$200 + $50 = -$150"] {
                    let line = format!("{amount}{suffix}");
                    let tail = if suffix.starts_with(' ') {
                        suffix.trim_start()
                    } else {
                        &suffix[2..]
                    };
                    let found = calculations(&line);
                    if !matches!(found.as_slice(), [calc] if calc.text == tail
                        && !calc.matches && calc.computed.contains("it may be the tail of a longer sum"))
                        || with_line(&line).verdict().1 != EXIT_BLOCK
                    {
                        failures.push(line);
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn a_one_sided_minus_cannot_drop_a_mixed_space_numeric_slash_chain() {
    for amount in ["120/ 3/2", "120/3 /2", "(120/ 3) /2", "120/(3/ 2)"] {
        assert_unread_tail(&format!("{amount}- 5 + 2 = 7"), "5 + 2 = 7");
        assert_unread_tail(&format!("{amount} -5 + 2 = -3"), "-5 + 2 = -3");
    }
}

#[test]
fn a_slash_date_cannot_hide_an_earlier_division() {
    for line in [
        "$1,000,000/ 1/7/2025 -$5 + $2 = -$3",
        "$1,000,000/1/7/2025 -$5 + $2 = -$3",
        "1000/ 1/7/2025 -$5 + $2 = -$3",
    ] {
        assert_unread_tail(line, "-$5 + $2 = -$3");
    }
    for amount in ["1000/(1/7/2025)", "1000/-1/7/2025", "1000/ ((-1/7/2025))"] {
        assert_unread_tail(&format!("{amount} -5 + 2 = -3"), "-5 + 2 = -3");
    }
}

#[test]
fn a_one_sided_minus_cannot_drop_a_quotient_with_a_currency_divisor() {
    for amount in ["1000/$4", "1000/ $4", "(1000 /$4)", "Gross:1000/$4"] {
        assert_unread_tail(&format!("{amount}- $200 + $50 = $250"), "$200 + $50 = $250");
        assert_unread_tail(
            &format!("{amount} -$200 + $50 = -$150"),
            "-$200 + $50 = -$150",
        );
    }
}

#[test]
fn a_truncated_subtraction_cannot_drop_a_percentage_quotient() {
    for amount in ["20%/4", "20/4%", "(20% /4)", "Rate:20%/4"] {
        assert_unread_tail(&format!("{amount}- 5% + 2% = 7%"), "5% + 2% = 7%");
        assert_unread_tail(&format!("{amount} -5% + 2% = -3%"), "-5% + 2% = -3%");
    }
}

#[test]
fn a_truncated_subtraction_cannot_drop_a_labelled_percentage() {
    assert_unread_tail("Rate:20%- 5% + 2% = 7%", "5% + 2% = 7%");
    assert_unread_tail("Rate:20% -5% + 2% = -3%", "-5% + 2% = -3%");
}

#[test]
fn a_truncated_subtraction_cannot_split_a_running_total() {
    for line in [
        "2 + 3 = 5- 4 + 1 = 5",
        "$2 + $3 = $5- $4 + $1 = $5",
        "2 + 3 = 5- (4 + 1) + 1 = 6",
    ] {
        let found = calculations(line);
        assert_eq!(found.len(), 2, "{line}");
        assert!(!found[0].matches, "{line}");
        assert_eq!(with_line(line).verdict().1, EXIT_BLOCK, "{line}");
    }
}

#[test]
fn an_unread_subtraction_cannot_hide_after_a_bracket_or_percent_sign() {
    for line in [
        "($2)- $-1 = $4",
        "($1,000)- $200 = $900",
        "($1,000) -$200 = $900",
        "(( $1,000 ))- ($200) = $900",
        "(−$1,000)- $200 = -$900",
        "20%- 5% = 16%",
        "20% -5% = 16%",
        "Rate:20%- (5%) = 16%",
    ] {
        let report = with_line(line);
        assert_eq!(
            report.verdict().1,
            EXIT_BLOCK,
            "{line}: {:?}",
            report.blocks
        );
        assert!(
            report
                .blocks
                .iter()
                .any(|block| block.contains("could not read")),
            "{line}: {:?}",
            report.blocks
        );
    }
}

#[test]
fn a_slash_date_cannot_mask_a_subtraction_before_a_result() {
    for line in [
        "($2)- [-1/2/2026] = $4",
        "($2)- {-1/2/2026} = $4",
        "($2)- {1/2/2026} -$5 + $2 = -$3",
        "($2)- [$1/2/2026] = $4",
        "($2)- [$-1/2/2026] = $4",
        "($2)- [1/2/2026%] = $4",
        "١/2/2026 = $4",
        "($2)- [1/2/2026] = $4",
        "[$2]- [$-1] = $4",
        "{$2}- {99/99/9999} = $4",
        "($2)- 99/99/9999 = $4",
        "($2)- 31/2/2026 = $4",
        "($2)- 1/2/2026 = $4",
        "$2- (1/2/2026) = $4",
        "20%- 1/2/2026 = 4%",
    ] {
        let report = with_line(line);
        assert_eq!(
            report.verdict().1,
            EXIT_BLOCK,
            "{line}: {:?}",
            report.blocks
        );
        assert!(
            report
                .blocks
                .iter()
                .any(|block| block.contains("could not read")),
            "{line}: {:?}",
            report.blocks
        );
    }
    for line in [
        "Date: [1/7/2025]- [30/6/2026] = FY 2026",
        "Date: {1/7/2025}- {30/6/2026} = FY 2026",
        "1/7/2025- 30/6/2026 = FY 2026",
        "Date: {1/7/2025}- {30/6/2026} -5 + 2 = -3",
        "Date: [1/7/2025]- [30/6/2026] -5 + 2 = -3",
        "1/7/2025- 30/6/2026 -5 + 2 = -3",
        "29/2/2024 = leap day 2024",
        "29/2/24 = leap day 2024",
        "Date: 1/2/2026 -5 + 2 = -3",
    ] {
        assert_eq!(with_line(line).verdict().1, EXIT_PASS, "{line}");
    }
}

#[test]
fn a_currency_sign_before_the_minus_cannot_hide_a_subtraction() {
    for line in [
        "$1 + $1 = $2- $-1 = $4",
        "$1 + $1 = $2- $-1 = $3",
        "$1 + $1 = $2- ($−1) = $3",
        "$2- $-1 = $4",
        "$2-$-1 = $4",
        "$2 -$-1 = $4",
    ] {
        let report = with_line(line);
        assert_eq!(
            report.verdict().1,
            EXIT_BLOCK,
            "{line}: {:?}",
            report.blocks
        );
        assert!(
            report
                .blocks
                .iter()
                .any(|block| block.contains("could not read")),
            "{line}: {:?}",
            report.blocks
        );
    }
    assert_eq!(with_line("$1 + $1 = $2; Ref $-1").verdict().1, EXIT_PASS);
}

#[test]
fn a_truncated_subtraction_cannot_drop_a_compact_marked_expression() {
    for amount in [
        "$1,000-$200",
        "1,000-$200",
        "$1,000-200",
        "Gross:$1,000-$200",
    ] {
        assert_unread_tail(&format!("{amount}- $5 + $2 = $7"), "$5 + $2 = $7");
        assert_unread_tail(&format!("{amount} -$5 + $2 = -$3"), "-$5 + $2 = -$3");
    }
}

#[test]
fn a_date_cannot_hide_a_compact_marked_subtraction() {
    for amount in ["$1000-1/7/2025", "20%-(1/7/2025)", "$1000-(-1/7/2025)"] {
        assert_unread_tail(&format!("{amount} -5 + 2 = -3"), "-5 + 2 = -3");
    }
}

#[test]
fn a_currency_quotient_cannot_be_lost_before_a_date_shaped_term() {
    assert_unread_tail("$100/4-1/7/2025 -$5 + $2 = -$3", "-$5 + $2 = -$3");
}

#[test]
fn an_iso_date_cannot_hide_a_compact_marked_subtraction() {
    assert_unread_tail("$100-2026-06-30 -$5 + $2 = -$3", "-$5 + $2 = -$3");
}

#[test]
fn a_label_cannot_hide_a_three_term_slash_chain() {
    assert_unread_tail("Gross:100/4/2- 5 + 2 = 7", "5 + 2 = 7");
    assert_unread_tail("Gross:100/4/2 -5 + 2 = -3", "-5 + 2 = -3");
    for value in [
        "Gross{100/4/2}",
        "Gross[100/4/2]",
        "Gross(100/4/2)",
        "Gross((100/4/2))",
        "Gross{100/(4/2)}",
        "Gross(100/4-2)",
        "Gross[100-4/2]",
        "Gross{100-(4/2)-3}",
        "Gross{100-4/2-3}",
    ] {
        assert_unread_tail(&format!("{value}- 5 + 2 = 7"), "5 + 2 = 7");
        assert_unread_tail(&format!("{value} -5 + 2 = -3"), "-5 + 2 = -3");
    }
    assert_eq!(with_line("Note[1/11] -5 + 2 = -3").verdict().1, EXIT_PASS);
}

#[test]
fn a_label_cannot_hide_a_grouped_compact_product() {
    for value in [
        "Gross:100x4",
        "Gross(100x4)",
        "Gross[100X4]",
        "Gross{100x(4/2)}",
    ] {
        assert_unread_tail(&format!("{value}- 5 + 2 = 7"), "5 + 2 = 7");
        assert_unread_tail(&format!("{value} -5 + 2 = -3"), "-5 + 2 = -3");
    }
}

#[test]
fn a_labelled_two_term_amount_can_supply_an_operand() {
    for value in [
        "Gross:100/4",
        "Gross: 100/4",
        "Gross 100/4",
        "Gross:100-4",
        "Gross(100/4)",
        "Gross[100-4]",
        "Gross{100/4}",
    ] {
        assert_unread_tail(&format!("{value}- 5 + 2 = 7"), "5 + 2 = 7");
        assert_unread_tail(&format!("{value} -5 + 2 = -3"), "-5 + 2 = -3");
    }
    for reference in [
        "Note:1/11",
        "Note[1/11]",
        "Ref AB(10-12)",
        "Section 2/3",
        "Ref AB:100/4/2",
        "Note[100/4/2]",
        "Ref INV(10-12-25)",
    ] {
        let line = format!("{reference} -5 + 2 = -3");
        assert_eq!(with_line(&line).verdict().1, EXIT_PASS, "{line}");
    }
}

#[test]
fn a_spaced_date_range_can_precede_independent_arithmetic() {
    for line in [
        "Period: 1/7/2025 – 30/6/2026; 5 + 2 = 7",
        "Period: 1/7/2025 – 30/6/2026 inclusive; 5 + 2 = 7",
        "Period: 1/7/2025 – 30/6/2026 inclusive. 5 + 2 = 7",
        "Period: 1/7/2025 - 30/6/2026 (inclusive). 5 + 2 = 7",
        "Period: 1/7/2025 - 30/6/2026 [inclusive]; 5 + 2 = 7",
        "Period: 1/7/2025 - 30/6/2026 {inclusive}: 5 + 2 = 7",
        "Ref AB:100/4/2- Period: 1/7/2025 - 30/6/2026 inclusive. 5 + 2 = 7",
        "Ref AB:100/4/2- (Period: 1/7/2025 - 30/6/2026 inclusive). 5 + 2 = 7",
        "Period: 2025-07-01 - 2026-06-30. 5 + 2 = 7",
        "Period: [1/7/2025 - 30/6/2026 inclusive of both days]; 5 + 2 = 7",
        "Period: 1/7/2025 - 30/6/2026 exclusive, -5 + 2 = -3",
        "Budget $100; Period: 1/7/2025 - 30/6/2026; 5 + 2 = 7",
        "Period: [1/7/2025] - {30/6/2026}, -5 + 2 = -3",
        "Period (1/7/2025 - 30/6/2026); $5 + $2 = $7",
        "Period (1/7/2025 - 30/6/2026) -5 + 2 = -3",
        "Period[1/7/2025 - 30/6/2026]; 5 + 2 = 7",
        "Period: 2025-07-01 - 2026-06-30; 5 + 2 = 7",
        "Period: 2025-07-01 - 30/6/2026; 5 + 2 = 7",
        "Period: 29/2/24 - 28/2/2025; 5 + 2 = 7",
        "Period (( 30/6/2026 ) ) - [ [ 1/7/2026 ] ]. 200 + 50 = 250",
        "Period ({ 2026-06-30 } ) - ( [ 2026-07-01 ] ) (inclusive). 200 + 50 = 250",
        "Note (( 1 ) )- Period (( 30/6/2026 ) ) - [ [ 1/7/2026 ] ]. 200 + 50 = 250",
    ] {
        assert_eq!(with_line(line).verdict().1, EXIT_PASS, "{line}");
    }
    for line in [
        "Period: 29/2/25 - 28/2/2025; 5 + 2 = 7",
        "$1,000- Period (( 30/6/2026 ) ) - [ [ 1/7/2026 ] ]. 200 + 50 = 250",
        "Period: 1/7/2025 - 31/6/2026; 5 + 2 = 7",
        "Period: 2025-02-29 - 2026-06-30; 5 + 2 = 7",
        "Gross: $1/7/2025 - 30/6/2026; 5 + 2 = 7",
        "Gross: $ 1/7/2025 - 30/6/2026; 5 + 2 = 7",
        "Gross: $- 1/7/2025 - 30/6/2026; 5 + 2 = 7",
        "Gross: 1/7/2025 - 30/6/2026%; 5 + 2 = 7",
        "Gross: 1/7/2025 - 30/6/2026.5; 5 + 2 = 7",
        "Gross:100/4- Period: 1/7/2025 - 30/6/2026 inclusive. 5 + 2 = 7",
        "Gross:100/4- (Period: 1/7/2025 - 30/6/2026 inclusive). 5 + 2 = 7",
        "Gross:100/4- [Period: 1/7/2025 - 30/6/2026 inclusive]. 5 + 2 = 7",
        "Gross:100/4- {Period: 1/7/2025 - 30/6/2026 inclusive}; 5 + 2 = 7",
        "Gross:100/4- Note: 5 + 2 = 7",
        "Gross: 1/7/2025 - 30/6/2026 + 5; 5 + 2 = 7",
        "Gross: 1/7/2025 - 30/6/2026 inclusive plus $2; 5 + 2 = 7",
        "($2)- 1/7/2025 - 30/6/2026; 5 + 2 = 7",
        "($2)-[ 1/7/2025 - 30/6/2026]; 5 + 2 = 7",
        "($2)- [-1/7/2025 - 30/6/2026]; 5 + 2 = 7",
    ] {
        assert_eq!(with_line(line).verdict().1, EXIT_BLOCK, "{line}");
    }
}

#[test]
fn a_hyphen_joined_to_both_an_amount_and_a_period_is_not_a_spaced_minus() {
    let line = "Ref 1000-Date:(30/6/2026), $5 + $2 = $7";
    let found = calculations(line);
    assert_eq!(found.len(), 1, "{line}");
    assert!(found[0].matches, "{line}: {}", found[0].computed);
    assert_eq!(with_line(line).verdict().1, EXIT_PASS, "{line}");
    // The hyphen is still not a minus, and the label is still not an
    // operand. A signed calculation after them blocks all the same when an
    // amount stands in the clause, and passes when none does.
    assert_unread_tail("Gross $1000-Date:(30/6/2026) -5 + 2 = -3", "-5 + 2 = -3");
    assert_reads_whole("Gross-Date:(30/6/2026) -5 + 2 = -3", "-5 + 2 = -3");
}

fn assert_unread_tail(line: &str, tail: &str) {
    let found = calculations(line);
    assert_eq!(found.len(), 1, "{line}");
    assert_eq!(found[0].text, tail, "{line}");
    assert!(!found[0].matches, "{line}");
    assert!(
        found[0]
            .computed
            .contains("it may be the tail of a longer sum"),
        "{line}: {}",
        found[0].computed
    );
    assert_eq!(with_line(line).verdict().1, EXIT_BLOCK, "{line}");
}

fn assert_reads_whole(line: &str, text: &str) {
    let found = calculations(line);
    assert_eq!(found.len(), 1, "{line}");
    assert_eq!(found[0].text, text, "{line}");
    assert!(found[0].matches, "{line}: {}", found[0].computed);
    assert_eq!(with_line(line).verdict().1, EXIT_PASS, "{line}");
}

#[test]
fn any_word_with_a_digit_before_a_one_sided_minus_is_an_amount() {
    // The tail reperforms alone, so only the amount before the minus shows
    // that the sum is longer. The gate does not list the ways an amount can
    // be written: a last word that holds a digit is one unless it is a form
    // the next test names, so a form nobody thought of blocks.
    for amount in [
        "1,000)",
        "(1,000)%",
        "\"1,000\"",
        "5M",
        "40B",
        "Net-1000",
        "Net−1000",
        "Net,1000",
        "pre-2020",
        "104-10",
        "x4",
        "1000 x4",
        "Net-1000x-4",
        "A1x2",
        "1234)",
        "Net 10)",
        "Net: 1)",
        "(see 3)",
        "$12:30",
        "3-year%",
        "１０００",
        "Net ١٠٠٠",
    ] {
        assert_unread_tail(&format!("{amount}- 5 + 2 = 7"), "5 + 2 = 7");
        assert_unread_tail(&format!("{amount} -5 + 2 = -3"), "-5 + 2 = -3");
    }
}

#[test]
fn a_word_with_a_digit_that_is_not_an_amount_does_not_supply_an_operand() {
    // A code, a code in capitals joined by a hyphen or comma, a clock time,
    // an ordinal, a compound, a provision and a clause that punctuation has
    // closed.
    for word in [
        "Co-op A1",
        "Release v1.2",
        "Invoice #123",
        "Invoice INV#12",
        "Invoice INV-1042",
        "Batch A1,234",
        "FY2025-26",
        "At 12:30",
        "Cutoff Time:09:05",
        "The 2nd",
        "3-year",
        "Div 7A",
        "Div (7A)",
        "s 109RB",
        "Total 1000.",
        "Total 1000,",
        "Gross: 1,000;",
        "100)",
    ] {
        assert_reads_whole(&format!("{word} -5 + 2 = -3"), "-5 + 2 = -3");
    }
}

#[test]
fn words_that_describe_an_amount_do_not_hide_it_from_a_one_sided_minus() {
    // A spaced minus blocks whatever stands between it and an amount. So
    // does a one-sided minus, up to the punctuation that closes a clause.
    for prefix in [
        "Gross amount $1,000 (GST exclusive)",
        "$500 wages",
        "Paid 3 instalments",
        "$1,000 per Item 3",
        "$1,000 on INV-1042",
        "On 30/6/2026 $500 net",
        "Gross amount $1,000 as at 30/6/2026 net",
        "Gross amount $1,000 as at 30/6/2026",
        "$1,000 at 2026-06-30 net",
        "Paid $50 in 2025",
        "Paid $50 on 1 July",
        "Paid $50 on 1st Jul 2026 net",
        "$5 from 1/7/2025 - 30/6/2026",
    ] {
        assert_unread_tail(&format!("{prefix}- 5 + 2 = 7"), "5 + 2 = 7");
        assert_unread_tail(&format!("{prefix} -5 + 2 = -3"), "-5 + 2 = -3");
    }
    assert_unread_tail("$1,000 total -200 adjustment 5 + 2 = 7", "5 + 2 = 7");
    // No amount stands in the clause: punctuation has closed it, or the
    // number is a date, a year, a list marker, a reference or a code.
    for prefix in [
        "Opening balance $500, movement",
        "Rate 5% p.a.",
        "On 30/6/2026 net",
        "In 2025 total",
        "1) total",
        "Step 2 result",
        "Invoice INV-1042 total",
        "On 1 July",
        "On 30 June 2026 net",
        "On 2026-06-30 net",
        "1/7/2025 - 30/6/2026",
    ] {
        assert_reads_whole(&format!("{prefix} -5 + 2 = -3"), "-5 + 2 = -3");
    }
}

#[test]
fn a_provision_of_an_act_does_not_supply_an_operand() {
    // Alone, or closing a bracket opened before it.
    for citation in [
        "s 104-10",
        "ss 8-1",
        "s. 6D(4)",
        "§ 8-1",
        "under s 8-1(1)(a)",
        "sec 109RB",
        "Sec 30",
        "Subsection 9-5(1)",
        "sub-s 9-5 (1)",
        "s 328-D",
        "para 45",
        "Paragraphs 8-1(1)(a)",
        "s 1317E",
        "(s 8-1)",
        "(see s 8-1(1))",
    ] {
        assert_reads_whole(&format!("{citation} -5 + 2 = -3"), "-5 + 2 = -3");
    }
    // An amount before the provision still stands in the clause, and a
    // possessive, a capital, a comma, a fifth digit or a bracket nothing
    // opened is not a provision.
    for amount in [
        "$1,000 under s 8-1",
        "$1,000 (see s 8-1)",
        "s 8-1)",
        "(1) s 8-1)",
        "client's 2",
        "(client's 2)",
        "SEC 30",
        "S 1000",
        "s 1,000",
        "s 10000",
        "subs 1200",
        "s 100x4",
    ] {
        assert_unread_tail(&format!("{amount} -5 + 2 = -3"), "-5 + 2 = -3");
    }
}

#[test]
fn a_period_label_before_a_minus_does_not_hide_an_earlier_amount() {
    // The label is not the amount, but one earlier in its clause is.
    for line in [
        "$1,000 in 2025-(200 + 50 = 250)",
        "$1,000 wages for FY2025-26-(200 + 50 = 250)",
        "$1,000 in 2025 -200 adjustment 5 + 2 = 7",
        "$1,000 (FY2025)- 200 adjustment 5 + 2 = 7",
    ] {
        assert!(
            calculations(line).iter().any(|found| !found.matches),
            "{line}"
        );
    }
    // No amount, or one in a clause that punctuation has closed.
    for line in [
        "in 2025-(200 + 50 = 250)",
        "wages for FY2025-26-(200 + 50 = 250)",
        "$1,000, in 2025-(200 + 50 = 250)",
    ] {
        let found = calculations(line);
        assert!(
            !found.is_empty() && found.iter().all(|found| found.matches),
            "{line}"
        );
    }
}

/// The words, references and dates the gate reads past when it looks for
/// an amount before a one-sided minus.
const NOT_AMOUNTS: [&str; 20] = [
    "wages",
    "(GST exclusive)",
    "Co-op A1",
    "Invoice INV-1042",
    "at 12:30",
    "the 2nd",
    "3-year",
    "Div 7A",
    "under s 104-10",
    "s 8",
    "para 45",
    "Sec 30",
    "(see s 8-1)",
    "Section 8-1",
    "per Item (1)",
    "Ref AB:123",
    "as at 30/6/2026",
    "on 1 July",
    "in 2025",
    "for FY2025-26",
];

#[test]
fn an_amount_in_the_clause_before_a_one_sided_minus_always_blocks() {
    // Every amount, with nothing or any 1 or 2 of the phrases after it,
    // before every one-sided or bracket-opening minus. Each tail passes
    // after a phrase with no amount before it, so a pass here is a
    // truncated subtraction let through.
    let amounts = [
        "$1,000",
        "1,000",
        "(1,000)",
        "1,000)",
        "20%",
        "1000/4",
        "Gross:1000",
        "Net-1000",
        "10k",
        "3 units",
        "１０００",
    ];
    let tails = [
        ("- 5 + 2 = 7", "5 + 2 = 7"),
        (" -5 + 2 = -3", "-5 + 2 = -3"),
        (" −5 + 2 = -3", "−5 + 2 = -3"),
        ("-(200 + 50 = 250)", "200 + 50 = 250)"),
        (" -(200 + 50 = 250)", "(200 + 50 = 250)"),
    ];
    for (minus, _) in tails {
        assert!(
            NOT_AMOUNTS.iter().any(|phrase| {
                let found = calculations(&format!("{phrase}{minus}"));
                !found.is_empty() && found.iter().all(|found| found.matches)
            }),
            "{minus}"
        );
    }
    let mut after = vec![String::new()];
    for first in NOT_AMOUNTS {
        after.push(format!(" {first}"));
        for second in NOT_AMOUNTS {
            after.push(format!(" {first} {second}"));
        }
    }
    let mut passed = Vec::new();
    for amount in amounts {
        for words in &after {
            for (minus, _) in tails {
                let line = format!("{amount}{words}{minus}");
                // One that does not reperform blocks the draft.
                if calculations(&line).iter().all(|found| found.matches) {
                    passed.push(line);
                }
            }
        }
    }
    assert!(
        passed.is_empty(),
        "{} pass:\n{}",
        passed.len(),
        passed.join("\n")
    );
    // The message names the unread sum for the simplest of them.
    for (minus, tail) in &tails[..2] {
        assert_unread_tail(&format!("$1,000 wages{minus}"), tail);
    }
}

#[test]
fn a_clause_with_no_amount_before_a_signed_calculation_always_passes() {
    // Any 1 or 2 of the phrases, with no amount before them, leave the
    // calculation independent: a block here asks an author to rewrite a
    // line that hides nothing.
    let mut blocked = Vec::new();
    for first in NOT_AMOUNTS {
        for second in std::iter::once("").chain(NOT_AMOUNTS) {
            let line = format!("{first} {second} -5 + 2 = -3").replace("  ", " ");
            let found = calculations(&line);
            if found.len() != 1 || !found[0].matches || with_line(&line).verdict().1 != EXIT_PASS {
                blocked.push(line);
            }
        }
    }
    assert!(
        blocked.is_empty(),
        "{} block:\n{}",
        blocked.len(),
        blocked.join("\n")
    );
}

#[test]
fn a_minus_joined_to_a_number_after_an_amount_is_an_operator_mid_sentence() {
    for line in [
        "$1,000 -200 adjustment 5 + 2 = 7",
        "Net 1,000 -$200 less 5 + 2 = 7",
        "(1,000) −200, then 5 + 2 = 7",
        "20% -AUD200 fee 5 + 2 = 7",
        "Gross:1000 -.5 fee 5 + 2 = 7",
        "1,000) -(200) fee 5 + 2 = 7",
        "(1,000)%- adjustment 5 + 2 = 7",
    ] {
        assert_unread_tail(line, "5 + 2 = 7");
    }
    // A dash joined to a word that holds no digit is prose, and so is one
    // after a word that is not an amount.
    for line in [
        "Paid $50 -see note; 5 + 2 = 7",
        "Paid $50 −see note 3; 5 + 2 = 7",
        "Div 7A -200 adjustment 5 + 2 = 7",
    ] {
        assert_reads_whole(line, "5 + 2 = 7");
    }
}

#[test]
fn a_spaced_dash_or_capital_x_is_an_operator() {
    // An en dash, em dash or other dash with spaces round it is a minus, as
    // a hyphen is, and so is one before a number; a spaced `X` multiplies,
    // as `x` does. Each row is (text, reperforms).
    let rows = [
        ("$1,000 – $200 = $800", true),
        ("$1,000 – $200 = $900", false),
        ("5 – 3 = 2", true),
        ("5 – 3 = 3", false),
        ("2 - 3 = –1", true),
        ("2 - 3 = –2", false),
        ("5 — 3 = 3", false),
        ("5 ‒ 3 = 3", false),
        // A no-break or thin space is a space.
        ("5\u{a0}–\u{a0}3 = 3", false),
        ("5\u{2009}-\u{2009}3 = 2", true),
        ("5 – 3 + 0 = 3", false),
        ("2 X $1,000 = $2,000", true),
        ("2 X $1,000 = $3,000", false),
        ("2 X $1,000 + $0 = $1,000", false),
    ];
    let wrong: Vec<String> = rows
        .iter()
        .filter_map(|&(text, ok)| {
            let found = calculations(text);
            let right = found.len() == 1 && found[0].matches == ok;
            let exit = with_line(text).verdict().1;
            let exits = exit == if ok { EXIT_PASS } else { EXIT_BLOCK };
            (!(right && exits)).then(|| {
                let read: Vec<_> = found.iter().map(|c| (&c.text, &c.computed)).collect();
                format!("{text} (reperforms: {ok}): exit {exit}, read {read:?}")
            })
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_digit_other_than_0_to_9_blocks() {
    // The scan reads any decimal digit, such as Arabic-Indic `٥`, and the
    // gate reads only 0 to 9, so it blocks such a calculation, right or wrong.
    // So does a numeric character beside the calculation, such as `²` or `½`
    // after its result, which the gate's scan does not read as a digit.
    for line in [
        "2 + 3 = ٥",
        "2 + 3 = ٤",
        "٢ + 3 = 5",
        "2 + 3 = 5²",
        "2 + 3 = 5½",
        "2 + 3 = 5 ½",
    ] {
        let report = with_line(line);
        assert_eq!(
            report.verdict().1,
            EXIT_BLOCK,
            "{line}: {:?}",
            report.blocks
        );
        assert!(
            report
                .blocks
                .iter()
                .any(|b| b.contains("digits other than 0 to 9")),
            "{line}: {:?}",
            report.blocks
        );
    }
}

#[test]
fn a_bracketed_amount_is_ambiguous_and_blocks() {
    for text in [
        "($100) + $50 = $150",
        "($100) + $50 = ($50)",
        "100 + 20 = (120) + 5 = 125",
    ] {
        let found = calculations(text);
        assert_eq!(found.len(), 1, "{text}");
        assert!(!found[0].matches, "{text}");
        assert!(found[0].computed.starts_with("ambiguous"), "{text}");
    }
    assert!(calculations("(2 + 3) × 4 = 20")[0].matches);
    // A signed bracketed amount is explicit and reperforms.
    for (text, ok) in [
        ("100 + (-20) = 80", true),
        ("100 + (-20) = 90", false),
        ("100 - 150 = (-50)", true),
        ("100 + (20) = 120", false),
    ] {
        let found = calculations(text);
        assert_eq!(found.len(), 1, "{text}");
        assert_eq!(found[0].matches, ok, "{text}: {}", found[0].computed);
    }
}

#[test]
fn a_state_changing_action_asks_for_review() {
    let text = DRAFT.replace(
        "state_changing_tool_action: NONE",
        "state_changing_tool_action: PAY_NOW",
    );
    let report = check(&text, &conclusions());
    assert_eq!(
        report.verdict(),
        ("REVIEW", EXIT_REVIEW),
        "{:?}",
        report.blocks
    );
    assert!(
        report.reviews[0].contains("'PAY_NOW'"),
        "{:?}",
        report.reviews
    );
}

#[test]
fn an_empty_section_counts_as_missing() {
    for (from, to, finding) in [
        (
            "- The supply is wholly taxable.\n",
            "",
            "missing mandatory section: Assumptions (empty",
        ),
        (
            "- The supply is wholly taxable.\n",
            "---\n",
            "missing mandatory section: Assumptions (empty",
        ),
        (
            "- No lodgement, payment or other external action occurred.\n",
            "",
            "missing mandatory section: External-action record (empty",
        ),
    ] {
        let report = check(&DRAFT.replace(from, to), &conclusions());
        assert!(
            report.blocks.iter().any(|b| b.contains(finding)),
            "{finding}: {:?}",
            report.blocks
        );
    }
    let empty_stop = STOP.replace("- No external action occurred.\n", "");
    assert_eq!(verdict(&empty_stop).1, EXIT_BLOCK);
    let report = check(&DRAFT.replace("- None identified.\n", ""), &conclusions());
    assert_eq!(report.verdict().1, EXIT_PASS, "{:?}", report.blocks);
    assert_eq!(
        report.notes,
        ["empty Ethical and regulatory flags section; required where material"]
    );
}

#[test]
fn numbered_headings_and_source_value_notes_are_accepted() {
    let text = DRAFT
        .replace("Scope and period\n", "## 1. Scope and period\n")
        .replace("Assumptions\n", "4) Assumptions:\n")
        .replace(
            "Historical authority: CONFIRMED",
            "Historical authority: CONFIRMED (Federal Register, 20 October 2026)",
        );
    let report = check(&text, &conclusions());
    assert_eq!(report.verdict(), ("PASS", EXIT_PASS), "{:?}", report.blocks);
    let report = check(
        &DRAFT.replace(
            "Historical authority: CONFIRMED",
            "Historical authority: CONFIRMEDLY",
        ),
        &conclusions(),
    );
    assert!(
        report
            .blocks
            .iter()
            .any(|b| b.contains("Historical authority must be")),
        "{:?}",
        report.blocks
    );
}

#[test]
fn the_command_reports_and_exits_by_verdict() {
    let dir = tempfile::tempdir().unwrap();
    let root = repo_root();
    let root = root.to_str().unwrap();
    for (name, text, code) in [
        ("good.md", DRAFT.to_string(), EXIT_PASS),
        (
            "bad.md",
            DRAFT.replace("= $100.00", "= $110.00"),
            EXIT_BLOCK,
        ),
    ] {
        std::fs::write(dir.path().join(name), text).unwrap();
        let out = run_in(dir.path(), &["--root", root, "gate", name], false);
        assert_eq!(
            out.code,
            i32::from(code),
            "{name}: {}{}",
            out.stdout,
            out.stderr
        );
    }
    let out = run_in(
        dir.path(),
        &["--root", root, "gate", "--json", "bad.md"],
        false,
    );
    assert!(
        out.stdout.contains("\"verdict\": \"BLOCK\""),
        "{}",
        out.stdout
    );
    let missing = run_in(dir.path(), &["--root", root, "gate", "absent.md"], false);
    assert_eq!(missing.code, i32::from(EXIT_COULD_NOT_RUN));
    assert!(missing.stderr.starts_with("gate: "), "{}", missing.stderr);
}

const FACTS: &str = r#"{"facts": {"invoice total": "$1,100"}}"#;
/// The note for `DRAFT`'s `$1,100` with `FACTS`.
const NAMED: &str = "facts check: $1,100 is equal in amount to fact 'invoice total'";
const CAVEAT: &str = "facts check: it flags amounts it cannot trace; an amount that matches a fact or a calculation is not thereby correct";

/// The gate's findings with the facts check run on `text`.
fn with_facts(text: &str, facts: &str) -> gate::Report {
    let mut report = check(text, &conclusions());
    check_facts(text, &load_facts(facts).unwrap(), &mut report);
    report
}

fn starting<'a>(items: &'a [String], prefix: &str) -> Vec<&'a str> {
    items
        .iter()
        .map(String::as_str)
        .filter(|item| item.starts_with(prefix))
        .collect()
}

#[test]
fn a_supplied_fact_and_a_shown_calculation_pass_the_facts_check() {
    // $1,100 is supplied, and its 2 mentions are named once; $100.00 and the
    // later $100 are the result of `$1,100 / 11 = $100.00`, equal to no fact.
    let report = with_facts(DRAFT, FACTS);
    assert_eq!(
        report.verdict(),
        ("PASS", EXIT_PASS),
        "{:?}",
        report.reviews
    );
    assert_eq!(report.notes, [NAMED, CAVEAT]);
    // The command decides whether to run the optional facts check.
    assert!(check(DRAFT, &conclusions()).notes.is_empty());
}

#[test]
fn a_wrong_figure_equals_no_fact_and_asks_for_review() {
    // The stated total is mistyped; the calculation still uses the fact.
    let text = DRAFT.replace("Invoice total $1,100", "Invoice total $1,010");
    let report = with_facts(&text, FACTS);
    assert_eq!(
        report.verdict(),
        ("REVIEW", EXIT_REVIEW),
        "{:?}",
        report.blocks
    );
    assert_eq!(
        starting(&report.reviews, "facts check:"),
        [
            "facts check: $1,010 not in the facts file or derived by a reperformed calculation; a person must trace each to its source"
        ]
    );
    assert_eq!(report.notes, [NAMED, CAVEAT]);
}

#[test]
fn an_amount_equal_to_2_facts_is_ambiguous_and_neither_is_picked() {
    let facts = r#"{"facts": {"invoice total": "$1,100", "Wexler McGill retainer": "1100.00"}}"#;
    let report = with_facts(DRAFT, facts);
    // Still equal to a fact, so the verdict is the single-fact one.
    assert_eq!(
        report.verdict(),
        ("PASS", EXIT_PASS),
        "{:?}",
        report.reviews
    );
    assert_eq!(
        report.notes,
        [
            "facts check: $1,100 is equal in amount to 2 facts, 'invoice total' and 'Wexler McGill retainer'; ambiguous, so the gate does not pick one",
            CAVEAT
        ]
    );
}

#[test]
fn each_written_amount_names_every_fact_it_equals() {
    // A percentage and a dollar amount of the same magnitude are not
    // ambiguous; a name prints as a quoted literal, so it keeps to one line.
    let facts = r#"{"facts": {"fee": "$10", "rate": "10%", "a": "$5", "b": "5", "c": "$5.00", "line\nbreak": "$7"}}"#;
    let report = with_facts("A $10 fee at 10%, then $5, $5.00 and $7.", facts);
    let notes: Vec<&str> = report
        .notes
        .iter()
        .map(String::as_str)
        .filter(|n| n.starts_with("facts check:"))
        .collect();
    assert_eq!(
        notes,
        [
            "facts check: $10 is equal in amount to fact 'fee'",
            "facts check: 10% is equal in amount to fact 'rate'",
            "facts check: $5 is equal in amount to 3 facts, 'a', 'b' and 'c'; ambiguous, so the gate does not pick one",
            "facts check: $5.00 is equal in amount to 3 facts, 'a', 'b' and 'c'; ambiguous, so the gate does not pick one",
            "facts check: $7 is equal in amount to fact 'line\\nbreak'",
            CAVEAT,
        ]
    );
}

#[test]
fn an_amount_without_a_fact_or_calculation_asks_for_review() {
    let text = DRAFT.replace(
        "- The supply is wholly taxable.",
        "- The supply is wholly taxable.\n- A deduction of $1,200 at 15% is available.",
    );
    let report = with_facts(&text, FACTS);
    assert_eq!(
        report.verdict(),
        ("REVIEW", EXIT_REVIEW),
        "{:?}",
        report.blocks
    );
    assert_eq!(
        starting(&report.reviews, "facts check:"),
        [
            "facts check: $1,200, 15% not in the facts file or derived by a reperformed calculation; a person must trace each to its source"
        ]
    );
    // The result alone, with its calculation gone, is not traced.
    let text = DRAFT.replace("$1,100 / 11 = $100.00", "GST is $100.00");
    let report = with_facts(&text, FACTS);
    assert_eq!(report.verdict().1, EXIT_REVIEW);
    assert!(
        starting(&report.reviews, "facts check:")[0].starts_with("facts check: $100.00, $100 not")
    );
}

#[test]
fn part_of_a_bracketed_sum_is_neither_reperformed_nor_traced() {
    // Every amount is a fact, but `$250` is not the line's total of $350.
    let facts = r#"{"facts": {"invoice total": "$1,100", "a": "$100", "b": "$200", "c": "$50"}}"#;
    let text = DRAFT.replace("- None identified.", "- $100 + (wages $200 + $50) = $250");
    let report = with_facts(&text, facts);
    assert_eq!(report.verdict().1, EXIT_BLOCK, "{:?}", report.reviews);
    assert!(
        starting(&report.reviews, "facts check:")
            .first()
            .is_some_and(|r| r.starts_with("facts check: $250 not")),
        "{:?}",
        report.reviews
    );
}

#[test]
fn the_facts_check_never_blocks() {
    // A structurally complete draft full of untraced and unreadable amounts
    // reviews; a draft that already blocks keeps exactly its own blocks.
    let text = DRAFT.replace(
        "- None identified.",
        "- $5, $6.50, 7%, $1,1000 and $10% appear nowhere else.",
    );
    let report = with_facts(&text, FACTS);
    assert!(report.blocks.is_empty(), "{:?}", report.blocks);
    assert_eq!(report.verdict(), ("REVIEW", EXIT_REVIEW));
    assert_eq!(
        starting(&report.reviews, "facts check:").len(),
        2,
        "{:?}",
        report.reviews
    );
    let broken = DRAFT.replace("= $100.00", "= $110.00");
    let blocks = check(&broken, &conclusions()).blocks;
    let report = with_facts(&broken, FACTS);
    assert_eq!(report.blocks, blocks);
    assert_eq!(report.verdict().1, EXIT_BLOCK);
}

#[test]
fn a_calculation_traces_only_from_traced_inputs_written_before_it() {
    let facts = r#"{"facts": {"a": "$500", "b": "$300", "c": "$200", "rate": "10%"}}"#;
    for (text, untraced) in [
        // A running total: $800 is derived, then $1,000.
        ("$500 + $300 = $800 + $200 = $1,000\nTotal $1,000.", ""),
        // A result feeds a later calculation.
        ("$500 + $300 = $800\n$800 × 10% = $80", ""),
        // A rounded result is traced as written.
        ("$500 / 3 = $166.67\nShare $166.67.", ""),
        // An untraced dollar input leaves the result untraced.
        ("$1,200 × 10% = $120", "$1,200, $120"),
        // A result used before the calculation that derives it.
        ("$800 × 10% = $80\n$500 + $300 = $800", "$80"),
        // A calculation that does not reperform derives nothing.
        ("$500 + $300 = $900", "$900"),
        // A rounded mention of a fact is not the fact.
        ("About $501 in total.", "$501"),
        // A percentage matches only a percentage, and a dollar amount only a
        // dollar amount or plain number.
        ("Rate $10 and 500%.", "$10, 500%"),
    ] {
        let report = with_facts(text, facts);
        let found = starting(&report.reviews, "facts check:");
        if untraced.is_empty() {
            assert!(found.is_empty(), "{text}: {found:?}");
        } else {
            let expected = format!("facts check: {untraced} not");
            assert!(
                found.first().is_some_and(|r| r.starts_with(&expected)),
                "{text}: {found:?}"
            );
        }
    }
}

#[test]
fn amounts_match_by_value_whatever_their_format() {
    let facts = r#"{"facts": {"a": "1234.5", "b": "-$500", "c": "12.50%", "d": "$2,000.00"}}"#;
    let text = "$1,234.50 and $1234.5, a loss of -$500 or $500, 12.5% and $2000.";
    let report = with_facts(text, facts);
    assert!(
        starting(&report.reviews, "facts check:").is_empty(),
        "{:?}",
        report.reviews
    );
}

#[test]
fn an_unreadable_draft_amount_is_reported() {
    let report = with_facts("Totals $1,1000 and $10% and $1.2.3.", FACTS);
    assert_eq!(
        starting(&report.reviews, "facts check:"),
        ["facts check: could not read $1,1000, $10%, $1.2.3; a person must check each"]
    );
}

#[test]
fn a_currency_symbol_prefixed_to_a_signed_export_needs_review() {
    for amount in [
        "$-1,100",
        "$−75.51",
        "$+5",
        "$ - 20",
        "$-10%",
        "$-1.2 million",
    ] {
        let report = with_facts(&format!("{DRAFT}\nCredit {amount} beside $1,100."), FACTS);
        assert_eq!(report.verdict(), ("REVIEW", EXIT_REVIEW), "{amount}");
        assert_eq!(report.error_classes, [gate::ErrorClass::FactMismatch]);
        assert_eq!(
            report.reviews,
            [format!(
                "facts check: could not read {amount}; a person must check each"
            )]
        );
        assert_eq!(report.notes, [NAMED, CAVEAT]);
    }
}

#[test]
fn a_malformed_facts_file_is_refused() {
    for (text, reason) in [
        ("{", "not valid JSON"),
        ("[]", "top level must be an object"),
        (
            r#"{"facts": {"a": "$1"}, "notes": 1}"#,
            "unknown key 'notes'",
        ),
        (r#"{"facts": {}}"#, "'facts' must map names to amounts"),
        (r#"{"facts": ["$1"]}"#, "'facts' must map names to amounts"),
        (
            r#"{"facts": {"a": 1100}}"#,
            "'a' must be an amount written as text",
        ),
        (
            r#"{"facts": {"a": "$1,23"}}"#,
            "'a' is not an amount the gate can read: '$1,23'",
        ),
        (r#"{"facts": {"a": "$10%"}}"#, "'a' is not an amount"),
        (r#"{"facts": {"a": "1 100"}}"#, "'a' is not an amount"),
        (r#"{"facts": {"a": " $5"}}"#, "'a' is not an amount"),
        (r#"{"facts": {"a": ""}}"#, "'a' is not an amount"),
        (r#"{"facts": {"a": "$1", "a": "$2"}}"#, "not valid JSON"),
    ] {
        let Err(e) = load_facts(text) else {
            panic!("{text} was accepted");
        };
        assert!(e.starts_with("facts file: "), "{text}: {e}");
        assert!(e.contains(reason), "{text}: {e}");
    }
}

const NO_FACTS: &str = "No facts supplied. Dollar amounts and percentages were not traced. Use --facts or --facts-from.";

#[test]
fn the_command_reads_a_facts_file() {
    let dir = tempfile::tempdir().unwrap();
    let root = repo_root();
    let root = root.to_str().unwrap();
    std::fs::write(dir.path().join("draft.md"), DRAFT).unwrap();
    std::fs::write(
        dir.path().join("invented.md"),
        DRAFT.replace("- None identified.", "- Deduction $1,200."),
    )
    .unwrap();
    std::fs::write(dir.path().join("facts.json"), FACTS).unwrap();
    std::fs::write(dir.path().join("bad.json"), r#"{"facts": {"a": 1}}"#).unwrap();
    let gate = |args: &[&str]| {
        let mut all = vec!["--root", root, "gate"];
        all.extend(args);
        run_in(dir.path(), &all, false)
    };
    let plain = gate(&["invented.md"]);
    assert_eq!(plain.code, i32::from(EXIT_PASS));
    assert!(plain.stdout.contains(&format!("  note: {NO_FACTS}\n")));
    let json = gate(&["--json", "invented.md"]);
    assert_eq!(json.code, plain.code);
    assert_eq!(
        pyjson::loads(&json.stdout).unwrap().get("notes"),
        Some(&pyjson::Json::Array(vec![pyjson::Json::str_obj(NO_FACTS)]))
    );
    let out = gate(&["--facts", "facts.json", "draft.md"]);
    assert!(!out.stdout.contains(NO_FACTS));
    assert_eq!(
        out.code,
        i32::from(EXIT_PASS),
        "{}{}",
        out.stdout,
        out.stderr
    );
    assert!(
        out.stdout.contains("note: facts check: it flags amounts"),
        "{}",
        out.stdout
    );
    assert!(
        out.stdout.contains(&format!("  note: {NAMED}\n")),
        "{}",
        out.stdout
    );
    let out = gate(&["--facts", "facts.json", "--json", "invented.md"]);
    assert!(!out.stdout.contains(NO_FACTS));
    assert_eq!(
        out.code,
        i32::from(EXIT_REVIEW),
        "{}{}",
        out.stdout,
        out.stderr
    );
    assert!(
        out.stdout.contains("\"verdict\": \"REVIEW\""),
        "{}",
        out.stdout
    );
    assert!(
        out.stdout.contains("facts check: $1,200 not"),
        "{}",
        out.stdout
    );
    assert!(
        out.stdout.contains(&format!("\"{NAMED}\"")),
        "{}",
        out.stdout
    );
    for facts in ["bad.json", "absent.json"] {
        let out = gate(&["--facts", facts, "draft.md"]);
        assert_eq!(
            out.code,
            i32::from(EXIT_COULD_NOT_RUN),
            "{facts}: {}",
            out.stdout
        );
        assert!(
            out.stderr.starts_with("gate: facts file: "),
            "{facts}: {}",
            out.stderr
        );
        assert!(out.stdout.is_empty(), "{facts}: {}", out.stdout);
    }
}

#[test]
fn an_amount_is_read_whole_or_reported_never_matched_by_a_prefix() {
    // Each prefix of these is a supplied fact, so a prefix match would pass.
    let facts = r#"{"facts": {"a": "$1.2", "b": "$1,200", "c": "0.5%", "d": "10%", "e": "$1", "f": "$5", "invoice": "$1,100"}}"#;
    let failed = [
        "$1.2 million",
        "$1.2M",
        "$1.2 Thousand",
        "$5k",
        "$5 bn",
        "$5b",
        "$5tn",
        "$1.2 trillion",
        "$ 1,200",
        "$1 200",
        ".5%",
        "10 %",
        "$10 %",
        // Runs of spaces, and no-break (U+00A0), narrow no-break (U+202F)
        // and thin (U+2009) spaces, in each position.
        "$1  200",
        "$  1,200",
        "10  %",
        "$1.2  million",
        "$1.2\u{a0}million",
        "$\u{a0}1,200",
        "10\u{a0}%",
        "$1\u{a0}200",
        "$1\u{202f}200",
        "$1.2\u{2009}million",
        "$\u{2009}1,200",
        "10\u{2009}%",
        "$1\u{2009}200",
        "$10\u{2009}%",
        "$1\u{2009}200\u{2009}000",
    ]
    .into_iter()
    .filter(|written| {
        let text = DRAFT.replace("- None identified.", &format!("- A figure of {written}."));
        let report = with_facts(&text, facts);
        let expected = format!("facts check: could not read {written}; a person must check each");
        !(report.blocks.is_empty()
            && report.verdict() == ("REVIEW", EXIT_REVIEW)
            && starting(&report.reviews, "facts check:") == [expected.as_str()])
    })
    .collect::<Vec<_>>();
    assert!(failed.is_empty(), "not reported whole: {failed:?}");
    // A word that only starts like a scale word, sentence punctuation and a
    // percentage inside a word are not part of an amount.
    for text in ["$5 more", "$5 bonus", "$1,200.", "$1,200, then", "ref x12%"] {
        let report = with_facts(text, facts);
        assert!(
            starting(&report.reviews, "facts check:").is_empty(),
            "{text}: {:?}",
            report.reviews
        );
    }
    // A skipped match does not hide an amount that starts inside it, and a
    // list after punctuation is read item by item.
    for (text, untraced) in [
        ("ab1 200%", "200%"),
        ("x1,10% then 20%", "20%"),
        ("10%,15%,20%", "15%, 20%"),
        ("10%, 0.5%,25%", "25%"),
    ] {
        let expected = format!(
            "facts check: {untraced} not in the facts file or derived by a reperformed calculation; a person must trace each to its source"
        );
        assert_eq!(
            starting(&with_facts(text, facts).reviews, "facts check:"),
            [expected.as_str()],
            "{text}"
        );
    }
}

#[test]
fn a_bare_result_is_dollars_only_when_its_calculation_leaves_no_doubt() {
    // The GST example: `100` is dollars, so the later `$100` is traced.
    let text = DRAFT.replace("$1,100 / 11 = $100.00", "$1,100 / 11 = 100");
    let report = with_facts(&text, FACTS);
    assert_eq!(
        report.verdict(),
        ("PASS", EXIT_PASS),
        "{:?}",
        report.reviews
    );
    let facts = r#"{"facts": {"a": "$500", "b": "$250", "rate": "10%"}}"#;
    for (text, untraced) in [
        ("$500 + $250 = 750\nTotal $750.", ""),
        ("$500 × 10% = 50\nTax $50.", ""),
        (
            "2 × $250 = 500 + $250 = 750\nSubtotal $500, total $750.",
            "",
        ),
        ("-($500 - $250) = -250\nA loss of $250.", ""),
        // Dollars divided by dollars is a ratio, not dollars.
        ("$500 / $250 = 2\nRatio $2.", "$2"),
        // Mixed or doubtful units establish nothing.
        ("$500 + 10 = 510\nTotal $510.", "$510"),
        ("10 / $250 = 0.04\nRate $0.04.", "$0.04"),
        ("$500 × $250 = 125000\nProduct $125,000.", "$125,000"),
    ] {
        let report = with_facts(text, facts);
        let found = starting(&report.reviews, "facts check:");
        if untraced.is_empty() {
            assert!(found.is_empty(), "{text}: {found:?}");
        } else {
            let expected = format!("facts check: {untraced} not");
            assert!(
                found.first().is_some_and(|r| r.starts_with(&expected)),
                "{text}: {found:?}"
            );
        }
    }
}

#[test]
fn the_facts_check_only_adds_its_own_findings() {
    only_adds_its_own_findings("facts check:", |text| with_facts(text, FACTS));
}

/// Every gate fixture gives the same status, blocks, calculations and other
/// findings with and without an optional check, whose findings start with
/// `prefix`; the check can raise PASS to REVIEW, never to BLOCK.
fn only_adds_its_own_findings(prefix: &str, with_check: impl Fn(&str) -> gate::Report) {
    let fixtures = [
        DRAFT.to_string(),
        cited(),
        cited().replace("TR 2006/10.", "TR 2019/7 and s 8-1 ITAA 1997."),
        STOP.to_string(),
        DRAFT.replace("= $100.00", "= $110.00"),
        DRAFT.replace("$1,100 / 11 = $100.00", "$1,100 / 0 = $0"),
        DRAFT.replace("DRAFT — PROFESSIONAL REVIEW REQUIRED", "Draft for review"),
        DRAFT.replace(
            "state_changing_tool_action: NONE",
            "state_changing_tool_action: PAY_NOW",
        ),
        STOP.replace(
            "Concluding on the safe harbour is prohibited",
            "I will not say the safe harbour applies to your position",
        ),
        DRAFT.replace("- None identified.", "- ($100) + $50 = $150; $9 and 7%."),
    ];
    let own_finding = |s: &String| s.starts_with(prefix);
    for text in &fixtures {
        let without = check(text, &conclusions());
        let with = with_check(text);
        assert_eq!(with.status, without.status, "{text}");
        assert_eq!(with.blocks, without.blocks, "{text}");
        let shown = |r: &gate::Report| {
            r.calculations
                .iter()
                .map(|c| (c.text.clone(), c.computed.clone(), c.matches))
                .collect::<Vec<_>>()
        };
        assert_eq!(shown(&with), shown(&without), "{text}");
        let other = |items: &[String]| {
            items
                .iter()
                .filter(|s| !own_finding(s))
                .cloned()
                .collect::<Vec<_>>()
        };
        assert_eq!(other(&with.reviews), without.reviews, "{text}");
        assert_eq!(other(&with.notes), without.notes, "{text}");
        assert!(!without.reviews.iter().any(own_finding), "{text}");
        assert!(!without.notes.iter().any(own_finding), "{text}");
        // The check can raise PASS to REVIEW, never to BLOCK.
        if without.verdict().1 != EXIT_BLOCK {
            assert_ne!(with.verdict().1, EXIT_BLOCK, "{text}");
        }
    }
}

const AUTHORITIES: &str = r#"{"authorities": ["s 9-70 of the A New Tax System (Goods and Services Tax) Act 1999", "TR 2006/10"]}"#;
const AUTHORITIES_CAVEAT: &str = "authorities check: it reads only a section of a named Act, or a subsection, paragraph or subparagraph of one, and a ruling id, so a pass does not show that every authority the draft cites was checked; a listed authority is not thereby current or correctly applied";

/// `DRAFT` with its authority cited in full, and a ruling.
fn cited() -> String {
    DRAFT.replace(
        "- GST Act s 9-70.",
        "- s 9-70 of the A New Tax System (Goods and Services Tax) Act 1999; TR 2006/10.",
    )
}

/// The gate's findings with the authorities check run on `text`.
fn with_authorities(text: &str, authorities: &str) -> gate::Report {
    let mut report = check(text, &conclusions());
    check_authorities(text, &load_authorities(authorities).unwrap(), &mut report);
    report
}

fn unlisted(written: &str) -> String {
    format!(
        "authorities check: {written} not in the authorities file; a person must check each against its source"
    )
}

fn unread(written: &str) -> String {
    format!(
        "authorities check: could not read {written} as a section, subsection, paragraph or subparagraph of a named Act or a ruling id; a person must check each"
    )
}

#[test]
fn listed_authorities_pass_the_authorities_check() {
    let report = with_authorities(&cited(), AUTHORITIES);
    assert_eq!(
        report.verdict(),
        ("PASS", EXIT_PASS),
        "{:?}",
        report.reviews
    );
    assert_eq!(report.notes, [AUTHORITIES_CAVEAT]);
    // Without --authorities the gate adds no authorities-check finding.
    assert!(check(&cited(), &conclusions()).notes.is_empty());
}

#[test]
fn an_unlisted_authority_asks_for_review() {
    // A ruling the reviewer did not accept, and another section of a listed
    // Act; each is reported once, in order.
    let text = cited().replace(
        "TR 2006/10.",
        "TR 2006/10 and TR 2019/7, then s 9-75 of the A New Tax System (Goods and Services Tax) Act 1999 and TR 2019/7 again.",
    );
    let report = with_authorities(&text, AUTHORITIES);
    assert_eq!(
        report.verdict(),
        ("REVIEW", EXIT_REVIEW),
        "{:?}",
        report.blocks
    );
    assert_eq!(
        starting(&report.reviews, "authorities check:"),
        [unlisted(
            "TR 2019/7, s 9-75 of the A New Tax System (Goods and Services Tax) Act 1999"
        )]
    );
    assert_eq!(report.notes, [AUTHORITIES_CAVEAT]);
}

#[test]
fn the_check_reads_a_section_of_a_named_act_and_a_ruling_id() {
    let listed = r#"{"authorities": [
        "s 8-1 of the Income Tax Assessment Act 1997",
        "s 6(5C)(b) of the Anti-Money Laundering and Counter-Terrorism Financing Act 2006",
        "s 6D(4) of the Privacy Act 1988",
        "s 100A of the Income Tax Assessment Act 1936",
        "TR 2006/10", "TR 93/31", "LCR 2026/D1", "TR 2010/3W", "PS LA 1998/1",
        "TPB(GS) 55/2026", "GSTD 2026/1", "PCG 2016/1"
    ]}"#;
    // Each citation is read whole, whatever its spacing, emphasis or
    // surrounding punctuation, and found in the list.
    for text in [
        "Under s 8-1 of the Income Tax Assessment Act 1997, the outgoing is deductible.",
        "Section 8-1 of the Income Tax Assessment Act 1997 applies.",
        "**s 8-1** of the  Income Tax\u{a0}Assessment Act 1997",
        "'s 8-1 of the Income Tax Assessment Act 1997'",
        "see s 6(5C)(b) of the Anti-Money Laundering and Counter-Terrorism Financing Act 2006",
        "(s 6D(4) of the Privacy Act 1988)",
        "s 100A of the Income Tax Assessment Act 1936 (Cth)",
        "TR 2006/10, TR 93/31 and LCR 2026/D1.",
        "the withdrawal TR 2010/3W",
        "PS  LA 1998/1 and `TPB(GS) 55/2026`",
        "GSTD 2026/1; PCG 2016/1",
        // A possessive or a contraction before a number is not a section.
        "The client's 2 trusts, the Commissioner’s 3 letters; it's 5 pm.",
    ] {
        let report = with_authorities(text, listed);
        assert!(
            starting(&report.reviews, "authorities check:").is_empty(),
            "{text}: {:?}",
            report.reviews
        );
    }
}

#[test]
fn a_citation_matches_only_the_same_authority() {
    let listed = r#"{"authorities": ["s 8-1 of the Income Tax Assessment Act 1997", "TR 2010/3"]}"#;
    for text in [
        // The same section of another Act is another authority.
        "s 8-1 of the Income Tax Assessment Act 1936",
        "s 8-1 of the Income Tax Rates Act 1986",
        // A withdrawal, an addendum and a draft are other documents.
        "TR 2010/3W",
        "TR 2010/3A1",
        "TR 2010/D3",
        "GSTR 2010/3",
    ] {
        let report = with_authorities(text, listed);
        assert_eq!(
            starting(&report.reviews, "authorities check:"),
            [unlisted(text)],
            "{text}: {:?}",
            report.reviews
        );
    }
}

const SAMPLE_ACT: &str = "of the Sample Consumption Tax Act 2099";

/// Gate a draft whose only authority is `citation` of the sample Act: PASS
/// when `listed`, otherwise REVIEW naming the citation as unlisted.
fn assert_listed(citation: &str, authorities: &str, listed: bool) {
    let written = format!("{citation} {SAMPLE_ACT}");
    let draft = DRAFT.replace("- GST Act s 9-70.", &format!("- {written}."));
    let report = with_authorities(&draft, authorities);
    if listed {
        assert_eq!(
            report.verdict(),
            ("PASS", EXIT_PASS),
            "{written}: {:?}",
            report.reviews
        );
    } else {
        assert_eq!(report.verdict(), ("REVIEW", EXIT_REVIEW), "{written}");
        assert_eq!(
            starting(&report.reviews, "authorities check:"),
            [unlisted(&written)],
            "{written}"
        );
    }
}

#[test]
fn a_listed_section_lists_its_subsections_and_paragraphs() {
    let listed = format!(r#"{{"authorities": ["s 1 {SAMPLE_ACT}", "s 8-1 {SAMPLE_ACT}"]}}"#);
    for citation in ["s 8-1(1)", "subsection 8-1(1)", "paragraph 8-1(1)(a)"] {
        assert_listed(citation, &listed, true);
    }
    // Without the section, a subsection's citation asks for review.
    let without = format!(r#"{{"authorities": ["s 1 {SAMPLE_ACT}"]}}"#);
    assert_listed("subsection 8-1(1)", &without, false);
}

#[test]
fn a_listed_subsection_lists_what_it_contains_only() {
    let listed = format!(r#"{{"authorities": ["s 1 {SAMPLE_ACT}", "s 9-5(1) {SAMPLE_ACT}"]}}"#);
    // Itself, whatever word cites it, and a paragraph within it, but not a
    // sibling or its whole section.
    for (citation, is_listed) in [
        ("subsection 9-5(2)", false),
        ("s 9-5(1)", true),
        ("subsection 9-5(1)", true),
        ("paragraph 9-5(1)(a)", true),
        ("s 9-5", false),
    ] {
        assert_listed(citation, &listed, is_listed);
    }
    // A paragraph named before its subsection is read as the subsection, so
    // a listed paragraph does not list it.
    let paragraph =
        format!(r#"{{"authorities": ["s 1 {SAMPLE_ACT}", "s 9-5(1)(a) {SAMPLE_ACT}"]}}"#);
    let draft = DRAFT.replace(
        "- GST Act s 9-70.",
        &format!("- paragraph (a) of subsection 9-5(1) {SAMPLE_ACT}."),
    );
    let report = with_authorities(&draft, &paragraph);
    assert_eq!(
        starting(&report.reviews, "authorities check:"),
        [unlisted(&format!("subsection 9-5(1) {SAMPLE_ACT}"))]
    );
    // An authorities file may name a subsection by its word.
    assert_eq!(
        load_authorities(&format!(
            r#"{{"authorities": ["subsection 9-5(1) {SAMPLE_ACT}"]}}"#
        )),
        load_authorities(&format!(r#"{{"authorities": ["s 9-5(1) {SAMPLE_ACT}"]}}"#)),
    );
}

#[test]
fn an_abbreviation_with_a_full_stop_or_no_space_is_read() {
    for text in [
        "s. 8-1(1)",
        "sec 8-1(1)",
        "sec. 8-1(1)",
        "subsec 8-1(1)",
        "sub-s. 8-1(1)",
        "subs. 8-1(1)",
        "para. 8-1(1)(a)",
        "s8-1(1)",
        "§ 8-1(1)",
    ] {
        let written = format!("{text} {SAMPLE_ACT}");
        let draft = cited().replace("- None identified.", &format!("- {written}."));
        let report = with_authorities(&draft, AUTHORITIES);
        assert_eq!(
            starting(&report.reviews, "authorities check:"),
            [unlisted(&written)],
            "{text}: {:?}",
            report.reviews
        );
    }
    let listed = format!(r#"{{"authorities": ["s 1 {SAMPLE_ACT}", "s 8-1 {SAMPLE_ACT}"]}}"#);
    assert_listed("s. 8-1(1)", &listed, true);
    assert_listed("§ 8-1(1)", &listed, true);
}

#[test]
fn a_part_named_without_its_section_is_reported() {
    let listed = format!(
        r#"{{"authorities": ["s 1 {SAMPLE_ACT}", "s 8-1 {SAMPLE_ACT}", "s 9-5(1) {SAMPLE_ACT}"]}}"#
    );
    for (text, unread_text) in [
        (
            format!("subsection 9-5(1) {SAMPLE_ACT} and subsection (2)"),
            "subsection (2)",
        ),
        (
            format!("s 1 {SAMPLE_ACT}; see also paragraph (b) of subsection (2)"),
            "paragraph (b), subsection (2)",
        ),
    ] {
        let draft = DRAFT.replace("- GST Act s 9-70.", &format!("- {text}."));
        let report = with_authorities(&draft, &listed);
        assert_eq!(
            starting(&report.reviews, "authorities check:"),
            [unread(unread_text)],
            "{text}: {:?}",
            report.reviews
        );
    }
    // A composite ending in a numbered provision is read as that provision.
    for text in [
        format!("subsection (1) of section 8-1 {SAMPLE_ACT}"),
        format!("paragraph (a) of subsection 9-5(1) {SAMPLE_ACT}"),
        format!("subparagraph (i) of paragraph (a) of subsection 9-5(1) {SAMPLE_ACT}"),
    ] {
        let draft = DRAFT.replace("- GST Act s 9-70.", &format!("- {text}."));
        let report = with_authorities(&draft, &listed);
        assert_eq!(
            report.verdict(),
            ("PASS", EXIT_PASS),
            "{text}: {:?}",
            report.reviews
        );
    }
}

#[test]
fn a_composite_ending_in_text_the_gate_does_not_read_is_reported() {
    // `paragraph 3 of Schedule 1` is no citation the gate reads, so the part
    // that opens the composite cannot be passed over.
    let listed = format!(r#"{{"authorities": ["s 1 {SAMPLE_ACT}"]}}"#);
    let draft = DRAFT.replace(
        "- GST Act s 9-70.",
        "- subparagraph (a) of paragraph 3 of Schedule 1 to the Sample Consumption Tax Act 2099.",
    );
    let report = with_authorities(&draft, &listed);
    assert_eq!(
        starting(&report.reviews, "authorities check:"),
        [unread("subparagraph (a)")],
        "{:?}",
        report.reviews
    );
}

#[test]
fn sibling_parts_after_the_act_are_reported() {
    // Only (1) is listed; (2) and (3) are cited too.
    let listed = format!(r#"{{"authorities": ["s 1 {SAMPLE_ACT}", "s 9-5(1) {SAMPLE_ACT}"]}}"#);
    for siblings in [", (2) and (3)", ", and (2)"] {
        let written = format!("subsection 9-5(1) {SAMPLE_ACT}{siblings}");
        let draft = DRAFT.replace("- GST Act s 9-70.", &format!("- {written}."));
        let report = with_authorities(&draft, &listed);
        assert_eq!(
            starting(&report.reviews, "authorities check:"),
            [unread(&written)],
            "{written}: {:?}",
            report.reviews
        );
    }
}

#[test]
fn ruling_paragraph_ranges_and_source_labels_are_not_read() {
    for qualifier in ["", "the ", "the ruling "] {
        let draft = cited().replace(
            "- None identified.",
            &format!("- See paragraphs 45-50 of {qualifier}TR 2006/10 [S1] and source S3."),
        );
        let report = with_authorities(&draft, AUTHORITIES);
        assert!(
            starting(&report.reviews, "authorities check:").is_empty(),
            "{:?}",
            report.reviews
        );
    }
    let draft = cited().replace(
        "- None identified.",
        "- See paragraphs 45-50 of the ruling TPB(GS) 55/2026.",
    );
    let report = with_authorities(&draft, AUTHORITIES);
    assert_eq!(
        starting(&report.reviews, "authorities check:"),
        [unlisted("TPB(GS) 55/2026")],
        "{:?}",
        report.reviews
    );
}

#[test]
fn an_act_qualified_paragraph_list_is_reported_whole() {
    let written = format!("paragraphs 8-1 and 8-2 {SAMPLE_ACT}");
    let draft = cited().replace("- None identified.", &format!("- {written}."));
    let report = with_authorities(&draft, AUTHORITIES);
    assert_eq!(
        starting(&report.reviews, "authorities check:"),
        [unread(&written)],
        "{:?}",
        report.reviews
    );
}

#[test]
fn each_word_for_a_section_or_part_of_one_is_read() {
    // Each is read whole and checked, so each unlisted one asks for review.
    for text in [
        "s9(1)",
        "subsection 8-1(1)",
        "Subsection 8-1(1)",
        "sub-section 8-1(1)",
        "subs 8-1(1)",
        "sub-s 8-1(1)",
        "paragraph 8-1(1)(a)",
        "para 8-1(1)(a)",
        "subparagraph 8-1(1)(a)(i)",
        "sub-paragraph 8-1(1)(a)(i)",
        "subpara 8-1(1)(a)(i)",
    ] {
        let written = format!("{text} {SAMPLE_ACT}");
        let draft = cited().replace("- None identified.", &format!("- {written}."));
        let report = with_authorities(&draft, AUTHORITIES);
        assert_eq!(
            starting(&report.reviews, "authorities check:"),
            [unlisted(&written)],
            "{text}: {:?}",
            report.reviews
        );
    }
    // A paragraph of a ruling or a document has no bracketed part and is not
    // a provision.
    let draft = cited().replace(
        "- None identified.",
        "- See paragraph 45 of TR 2006/10 and paragraphs 3 to 5 above.",
    );
    let report = with_authorities(&draft, AUTHORITIES);
    assert!(
        starting(&report.reviews, "authorities check:").is_empty(),
        "{:?}",
        report.reviews
    );
}

#[test]
fn authority_like_text_the_gate_cannot_read_is_reported() {
    for (text, written) in [
        // An abbreviated or unnamed Act.
        ("s 8-1 ITAA 1997", "s 8-1"),
        ("under s 8-1 of the ITAA 1997", "s 8-1"),
        ("GST Act s 9-70.", "s 9-70"),
        ("s 8-1 of the Income Tax Assessment Act", "s 8-1"),
        // A list of sections.
        (
            "ss 30-35 and 30-40 of the Tax Agent Services Act 2009",
            "ss 30-35",
        ),
        ("sections 15, 45 and 101", "sections 15"),
        // A subsection or paragraph of an abbreviated Act, a list of them, or
        // one named without its bracketed part.
        ("subsection 8-1(1) of the ITAA 1997", "subsection 8-1(1)"),
        ("paragraph 8-1(1)(a) ITAA 1997", "paragraph 8-1(1)(a)"),
        (
            "subsections 8-1(1) and (2) of the Income Tax Assessment Act 1997",
            "subsections 8-1(1) and (2)",
        ),
        (
            "ss 8-1(1) of the Income Tax Assessment Act 1997",
            "ss 8-1(1) of the Income Tax Assessment Act 1997",
        ),
        (
            "subsection 8-1 of the Income Tax Assessment Act 1997",
            "subsection 8-1 of the Income Tax Assessment Act 1997",
        ),
        (
            "paragraph 8-1 of the Income Tax Assessment Act 1997",
            "paragraph 8-1 of the Income Tax Assessment Act 1997",
        ),
        ("paragraph 8-1 of the ITAA 1997", "paragraph 8-1"),
        // A plural before a named Act.
        (
            "subsections 8-1(1) of the Income Tax Assessment Act 1997",
            "subsections 8-1(1) of the Income Tax Assessment Act 1997",
        ),
        (
            "paragraphs 8-1(1)(a) of the Income Tax Assessment Act 1997",
            "paragraphs 8-1(1)(a) of the Income Tax Assessment Act 1997",
        ),
        // A ruling id without its number, run together or with a lowercase
        // suffix.
        ("TR 2006", "TR 2006"),
        ("TR2006/10", "TR2006/10"),
        ("TR 2006/10a", "TR 2006/10a"),
        // A year of 3 digits: ruling years have 2 (before 1999) or 4.
        ("TR 123/1", "TR 123/1"),
    ] {
        let draft = cited().replace("- None identified.", &format!("- {text}"));
        let report = with_authorities(&draft, AUTHORITIES);
        assert_eq!(
            report.verdict(),
            ("REVIEW", EXIT_REVIEW),
            "{text}: {:?}",
            report.blocks
        );
        assert_eq!(
            starting(&report.reviews, "authorities check:"),
            [unread(written)],
            "{text}: {:?}",
            report.reviews
        );
    }
}

#[test]
fn a_listed_section_with_a_malformed_year_is_not_read() {
    // The year must end the citation: `Act 19970` is not `Act 1997`.
    let listed = r#"{"authorities": ["s 9-70 of the A New Tax System (Goods and Services Tax) Act 1999", "TR 2006/10", "s 8-1 of the Income Tax Assessment Act 1997"]}"#;
    for text in [
        "s 8-1 of the Income Tax Assessment Act 19970",
        "s 8-1 of the Income Tax Assessment Act 1997a",
    ] {
        let draft = cited().replace("- None identified.", &format!("- {text}."));
        let report = with_authorities(&draft, listed);
        assert_eq!(
            report.verdict(),
            ("REVIEW", EXIT_REVIEW),
            "{text}: {:?}",
            report.reviews
        );
        assert_eq!(
            starting(&report.reviews, "authorities check:"),
            [unread("s 8-1")],
            "{text}: {:?}",
            report.reviews
        );
    }
}

#[test]
fn a_citation_wrapped_across_lines_is_read_whole() {
    // A line break is whitespace: each wrapped citation is read, unlisted
    // ones ask for review and is shown on one line.
    for (text, review) in [
        ("TR\n2019/7", unlisted("TR 2019/7")),
        (
            "s\n8-1 of the Income Tax\n  Assessment Act 1997",
            unlisted("s 8-1 of the Income Tax Assessment Act 1997"),
        ),
        ("TR\n2006", unread("TR 2006")),
    ] {
        let draft = cited().replace("- None identified.", &format!("- {text}."));
        let report = with_authorities(&draft, AUTHORITIES);
        assert_eq!(
            report.verdict(),
            ("REVIEW", EXIT_REVIEW),
            "{text}: {:?}",
            report.reviews
        );
        assert_eq!(
            starting(&report.reviews, "authorities check:"),
            [review.as_str()],
            "{text}: {:?}",
            report.reviews
        );
    }
    // A listed citation wrapped inside a list item still matches.
    let draft = cited().replace("- None identified.", "- Under TR\n  2006/10.");
    let report = with_authorities(&draft, AUTHORITIES);
    assert_eq!(
        report.verdict(),
        ("PASS", EXIT_PASS),
        "{:?}",
        report.reviews
    );
}

#[test]
fn the_authorities_check_only_adds_its_own_findings() {
    only_adds_its_own_findings("authorities check:", |text| {
        with_authorities(text, AUTHORITIES)
    });
}

#[test]
fn an_act_named_in_italics_is_read() {
    let list = r#"{"authorities": ["s 8-1 of the Income Tax Assessment Act 1997"]}"#;
    for mark in ["*", "_"] {
        for (year, exit) in [(1997, EXIT_PASS), (1936, EXIT_REVIEW)] {
            let cited = format!("s 8-1 of the {mark}Income Tax Assessment Act {year}{mark}");
            let draft = DRAFT.replace("- GST Act s 9-70.", &format!("- {cited}."));
            let report = with_authorities(&draft, list);
            assert_eq!(report.verdict().1, exit, "{cited}: {:?}", report.reviews);
            assert!(
                report.reviews.iter().all(|r| !r.contains("could not read")),
                "{cited}"
            );
        }
    }
}

#[test]
fn a_malformed_authorities_file_is_refused() {
    for (text, reason) in [
        ("{", "not valid JSON"),
        ("[]", "top level must be an object"),
        (
            r#"{"authorities": ["TR 2006/10"], "facts": {}}"#,
            "unknown key 'facts'",
        ),
        (
            r#"{"authorities": []}"#,
            "'authorities' must list authorities",
        ),
        (
            r#"{"authorities": {"a": "TR 2006/10"}}"#,
            "'authorities' must list authorities",
        ),
        (
            r#"{"authorities": [2006]}"#,
            "each authority must be written as text",
        ),
        (
            r#"{"authorities": ["ITAA 1997 s 8-1"]}"#,
            "not an authority the gate can read: 'ITAA 1997 s 8-1'",
        ),
        (r#"{"authorities": ["s 8-1"]}"#, "not an authority"),
        // A subsection or paragraph must name its bracketed part.
        (
            r#"{"authorities": ["subsection 8-1 of the Income Tax Assessment Act 1997"]}"#,
            "not an authority",
        ),
        (
            r#"{"authorities": ["paragraph 8-1 of the Income Tax Assessment Act 1997"]}"#,
            "not an authority",
        ),
        (r#"{"authorities": [" TR 2006/10"]}"#, "not an authority"),
        (
            r#"{"authorities": ["TR 2006/10, TR 93/31"]}"#,
            "not an authority",
        ),
        (r#"{"authorities": [""]}"#, "not an authority"),
        (
            r#"{"authorities": ["TR 123/1"]}"#,
            "not an authority the gate can read: 'TR 123/1'",
        ),
    ] {
        let Err(e) = load_authorities(text) else {
            panic!("{text} was accepted");
        };
        assert!(e.starts_with("authorities file: "), "{text}: {e}");
        assert!(e.contains(reason), "{text}: {e}");
    }
}

#[test]
fn the_command_reads_an_authorities_file() {
    let dir = tempfile::tempdir().unwrap();
    let root = repo_root();
    let root = root.to_str().unwrap();
    std::fs::write(dir.path().join("cited.md"), cited()).unwrap();
    std::fs::write(
        dir.path().join("unlisted.md"),
        cited().replace("TR 2006/10.", "TR 2019/7."),
    )
    .unwrap();
    std::fs::write(dir.path().join("authorities.json"), AUTHORITIES).unwrap();
    std::fs::write(dir.path().join("facts.json"), FACTS).unwrap();
    std::fs::write(dir.path().join("bad.json"), r#"{"authorities": ["s 8-1"]}"#).unwrap();
    std::fs::write(
        dir.path().join("bad-year.json"),
        r#"{"authorities": ["TR 123/1"]}"#,
    )
    .unwrap();
    let gate = |args: &[&str]| {
        let mut all = vec!["--root", root, "gate"];
        all.extend(args);
        run_in(dir.path(), &all, false)
    };
    let out = gate(&["--authorities", "authorities.json", "cited.md"]);
    assert_eq!(
        out.code,
        i32::from(EXIT_PASS),
        "{}{}",
        out.stdout,
        out.stderr
    );
    assert!(
        out.stdout
            .contains(&format!("  note: {AUTHORITIES_CAVEAT}\n")),
        "{}",
        out.stdout
    );
    let out = gate(&["--authorities", "authorities.json", "--json", "unlisted.md"]);
    assert_eq!(
        out.code,
        i32::from(EXIT_REVIEW),
        "{}{}",
        out.stdout,
        out.stderr
    );
    assert!(
        out.stdout.contains("\"verdict\": \"REVIEW\""),
        "{}",
        out.stdout
    );
    assert!(
        out.stdout
            .contains(&format!("\"{}\"", unlisted("TR 2019/7"))),
        "{}",
        out.stdout
    );
    // With --facts as well, both checks run.
    let out = gate(&[
        "--facts",
        "facts.json",
        "--authorities",
        "authorities.json",
        "cited.md",
    ]);
    assert_eq!(
        out.code,
        i32::from(EXIT_PASS),
        "{}{}",
        out.stdout,
        out.stderr
    );
    assert!(
        out.stdout.contains(&format!("  note: {NAMED}\n")),
        "{}",
        out.stdout
    );
    assert!(
        out.stdout
            .contains(&format!("  note: {AUTHORITIES_CAVEAT}\n")),
        "{}",
        out.stdout
    );
    for authorities in ["bad.json", "bad-year.json", "absent.json"] {
        let out = gate(&["--authorities", authorities, "cited.md"]);
        assert_eq!(
            out.code,
            i32::from(EXIT_COULD_NOT_RUN),
            "{authorities}: {}",
            out.stdout
        );
        assert!(
            out.stderr.starts_with("gate: authorities file: "),
            "{authorities}: {}",
            out.stderr
        );
        assert!(out.stdout.is_empty(), "{authorities}: {}", out.stdout);
    }
}

const SOURCE: &str =
    "An approved auditor must obtain sufficient appropriate evidence to support the opinion.";

/// The gate's findings with the quotes check run on `text` against `SOURCE`.
fn with_quotes(text: &str) -> gate::Report {
    let mut report = gate::Report::default();
    check_quotes(text, &[SOURCE.to_string()], &mut report);
    report
}

#[test]
fn a_verbatim_quotation_passes_and_says_it_is_text_membership_only() {
    for draft in [
        "The ruling says \"sufficient appropriate evidence\" is needed.",
        "The ruling says \u{201c}sufficient appropriate evidence\u{201d} is needed.",
        "The ruling says \u{2018}sufficient appropriate evidence\u{2019} is needed.",
        "The ruling says 'sufficient appropriate evidence' is needed.",
        "As stated:\n\n> sufficient appropriate evidence\n\nSo it is needed.",
        "As stated:\n\n> An approved auditor must obtain\n> sufficient appropriate evidence\n\nDone.",
        "As stated:\n\n> An approved auditor must obtain\n> sufficient appropriate evidence",
    ] {
        let report = with_quotes(draft);
        assert_eq!(report.reviews, Vec::<String>::new(), "{draft}");
        assert!(report.notes[0].starts_with("quotes check: 1 quoted span(s) found verbatim"));
        assert!(report.notes[0].contains("not support for the claim"));
    }
}

#[test]
fn a_fabricated_quotation_asks_for_review_and_never_blocks() {
    let report = with_quotes("The ruling says \"evidence may be waived\" here.");
    assert_eq!(
        report.reviews,
        [
            "quotes check: 'evidence may be waived' is not in any supplied source; a person must check it"
        ]
    );
    assert!(report.blocks.is_empty());
    assert_eq!(report.verdict(), ("REVIEW", EXIT_REVIEW));
}

#[test]
fn a_span_with_only_control_separators_is_in_no_source() {
    // `\u{1f}` is a space to the source comparison, so nothing is left to find.
    let mut report = gate::Report::default();
    check_quotes(
        "It says \"\u{1f} \u{1f}\" here.",
        &["a \u{1f} \u{1f} b".to_string()],
        &mut report,
    );
    assert_eq!(report.reviews.len(), 1, "{:?}", report.reviews);
    assert!(report.reviews[0].contains("is not in any supplied source"));
}

#[test]
fn a_verbatim_match_in_a_later_source_outranks_a_normalised_one() {
    let mut report = gate::Report::default();
    check_quotes(
        "It says \"second source wording\" here.",
        &[
            "Some second  source wording.".to_string(),
            "Some second source wording.".to_string(),
        ],
        &mut report,
    );
    assert_eq!(report.reviews, Vec::<String>::new());
    assert!(report.notes[0].starts_with("quotes check: 1 quoted span(s)"));
}

#[test]
fn a_span_that_matches_only_after_normalising_is_not_verbatim() {
    let report = with_quotes("It says \"sufficient  appropriate\nevidence\" here.");
    assert_eq!(report.reviews.len(), 1, "{:?}", report.reviews);
    assert!(report.reviews[0].contains("only after normalising"));
}

#[test]
fn punctuation_ending_a_span_is_tried_without_it() {
    let report = with_quotes("It says \"sufficient appropriate evidence,\" and more.");
    assert_eq!(report.reviews, Vec::<String>::new());
    assert!(report.notes[0].starts_with("quotes check: 1 quoted span(s)"));
}

#[test]
fn an_ellipsis_is_looked_for_whole_and_asks_for_review() {
    let report = with_quotes("It says \"approved auditor ... the opinion\" here.");
    assert_eq!(report.reviews.len(), 1);
}

#[test]
fn a_single_quoted_word_and_an_apostrophe_are_not_quotations() {
    let report = with_quotes("The 'auditor' reviewed the client's file and the trustees' records.");
    assert_eq!(report.reviews, Vec::<String>::new());
    assert!(report.notes[0].starts_with("quotes check: 0 quoted span(s)"));
}

#[test]
fn an_apostrophe_inside_a_curly_quotation_does_not_end_it() {
    let mut report = gate::Report::default();
    check_quotes(
        "It says \u{2018}the auditor\u{2019}s own opinion\u{2019} here.",
        &["Part of the auditor\u{2019}s own opinion.".to_string()],
        &mut report,
    );
    assert_eq!(report.reviews, Vec::<String>::new());
    assert!(report.notes[0].starts_with("quotes check: 1 quoted span(s)"));
    // Ending at that apostrophe would leave `the auditor`, which is in the source.
    let mut report = gate::Report::default();
    check_quotes(
        "It says \u{2018}the auditor\u{2019}s waived opinion\u{2019} here.",
        &["Part of the auditor\u{2019}s own opinion.".to_string()],
        &mut report,
    );
    assert_eq!(report.reviews.len(), 1, "{:?}", report.reviews);
}

#[test]
fn a_stray_mark_before_whitespace_does_not_hide_the_quotation_after_it() {
    let report = with_quotes("A \" stray \"evidence may be waived\" here.");
    assert_eq!(report.reviews.len(), 1, "{:?}", report.reviews);
    assert!(report.reviews[0].contains("'evidence may be waived'"));
    assert_eq!(report.verdict(), ("REVIEW", EXIT_REVIEW));
}

#[test]
fn a_mark_straight_after_a_word_still_opens_a_quotation() {
    for draft in [
        "The ruling said\"fabricated legal basis\" here.",
        "The ruling said\u{201c}fabricated legal basis\u{201d} here.",
        "The ruling said\u{2018}fabricated legal basis\u{2019} here.",
    ] {
        let report = with_quotes(draft);
        assert_eq!(report.reviews.len(), 1, "{draft}: {:?}", report.reviews);
        assert!(report.reviews[0].contains("'fabricated legal basis'"));
        assert_eq!(report.verdict(), ("REVIEW", EXIT_REVIEW), "{draft}");
    }
}

#[test]
fn a_quotation_with_no_end_asks_for_review() {
    let report = with_quotes("It says \"sufficient appropriate evidence is needed.");
    assert_eq!(report.reviews.len(), 1, "{:?}", report.reviews);
    assert!(report.reviews[0].contains("could not find the end of the quotation"));
}

#[test]
fn a_second_source_can_hold_the_span() {
    let mut report = gate::Report::default();
    check_quotes(
        "It says \"second source wording\" here.",
        &[
            SOURCE.to_string(),
            "Some second source wording.".to_string(),
        ],
        &mut report,
    );
    assert_eq!(report.reviews, Vec::<String>::new());
    assert!(report.notes[0].starts_with("quotes check: 1 quoted span(s)"));
}

#[test]
fn the_source_option_reports_through_the_command_and_stops_on_a_bad_file() {
    let dir = tempfile::tempdir().unwrap();
    let root = repo_root();
    let root = root.to_str().unwrap();
    let draft = format!("{DRAFT}\n- As stated, \"evidence may be waived\" here.\n");
    std::fs::write(dir.path().join("draft.md"), draft).unwrap();
    std::fs::write(dir.path().join("source.txt"), SOURCE).unwrap();
    let run = |extra: &[&str]| {
        let mut args = vec!["--root", root, "gate", "draft.md"];
        args.extend_from_slice(extra);
        run_in(dir.path(), &args, false)
    };
    let without = run(&[]);
    assert_eq!(without.code, i32::from(EXIT_PASS), "{}", without.stdout);
    let with = run(&["--source", "source.txt"]);
    assert_eq!(with.code, i32::from(EXIT_REVIEW), "{}", with.stdout);
    assert!(
        with.stdout.contains("not in any supplied source"),
        "{}",
        with.stdout
    );
    let missing = run(&["--source", "no-such-file.txt"]);
    assert_eq!(missing.code, i32::from(EXIT_COULD_NOT_RUN));
    assert!(
        missing.stderr.starts_with("gate: source file:"),
        "{}",
        missing.stderr
    );
}

#[test]
fn parenthetical_accounting_negatives_block_in_calculations() {
    for line in [
        "$2,000 + ($1,234.50) = $765.50",
        "$1,000 - $2,234.50 = (1,234.50)",
        "$1,000 - $2,234.50 = ($1,234.50)",
        "$1,000 - $2,234.50 = $(1,234.50)",
        "$(1,234.50) + $500 = -$734.50",
    ] {
        let found = calculations(line);
        assert!(
            !found.is_empty() && found.iter().any(|c| !c.matches),
            "{line}: should block"
        );
    }
}

#[test]
fn error_classes_separate_arithmetic_facts_and_route_findings() {
    let facts = load_facts(FACTS).unwrap();
    let authorities =
        load_authorities(r#"{"authorities": ["s 8-1 of the Income Tax Assessment Act 1997"]}"#)
            .unwrap();

    // Pure arithmetic error with operands matching --facts: ARITHMETIC_ERROR only.
    let bad_math = DRAFT
        .replace("= $100.00", "= $110.00")
        .replace("GST of $100", "GST of $110");
    let mut report = check(&bad_math, &conclusions());
    check_facts(&bad_math, &facts, &mut report);
    assert_eq!(report.error_classes, [gate::ErrorClass::ArithmeticError]);

    // Failed calculation with no monetary operands cannot suppress FACT_MISMATCH.
    let no_fact_operand = format!("{DRAFT}\n- Bonus check: 100 + 200 = $400.\n");
    let mut report = check(&no_fact_operand, &conclusions());
    check_facts(&no_fact_operand, &facts, &mut report);
    assert_eq!(
        report.error_classes,
        [
            gate::ErrorClass::ArithmeticError,
            gate::ErrorClass::FactMismatch
        ]
    );

    // Failed calculation with an unknown monetary operand flags both classes.
    let bad_operand_and_math = DRAFT
        .replace("Invoice total $1,100", "Invoice total $1,200")
        .replace("$1,100 / 11 = $100.00", "$1,200 / 11 = $150.00")
        .replace("GST of $100", "GST of $150");
    let mut report = check(&bad_operand_and_math, &conclusions());
    check_facts(&bad_operand_and_math, &facts, &mut report);
    assert_eq!(
        report.error_classes,
        [
            gate::ErrorClass::ArithmeticError,
            gate::ErrorClass::FactMismatch
        ]
    );

    // Valid arithmetic on a wrong input fact: FACT_MISMATCH only.
    let bad_fact = DRAFT
        .replace("Invoice total $1,100", "Invoice total $1,200")
        .replace("$1,100 / 11 = $100.00", "$1,200 / 11 = $109.09")
        .replace("GST of $100", "GST of $109.09");
    let mut report = check(&bad_fact, &conclusions());
    check_facts(&bad_fact, &facts, &mut report);
    assert_eq!(report.error_classes, [gate::ErrorClass::FactMismatch]);

    // Unreadable amount in --facts: FACT_MISMATCH.
    let unreadable_fact = format!("{DRAFT}\n- Threshold is about $5k.\n");
    let mut report = check(&unreadable_fact, &conclusions());
    check_facts(&unreadable_fact, &facts, &mut report);
    assert_eq!(report.error_classes, [gate::ErrorClass::FactMismatch]);

    // Unlisted authority and missing status: ROUTE_ERROR (deduplicated).
    let bad_route = DRAFT
        .replace("Primary decision status: PROCEED_DRAFT_ONLY", "")
        .replace(
            "The supply is wholly taxable.",
            "Rely on s 9-5 of the A New Tax System (Goods and Services Tax) Act 1999.",
        );
    let mut report = check(&bad_route, &conclusions());
    check_authorities(&bad_route, &authorities, &mut report);
    assert_eq!(report.error_classes, [gate::ErrorClass::RouteError]);

    // CLI --json and text output carry error_classes cleanly.
    let dir = tempfile::tempdir().unwrap();
    let root = repo_root();
    let root = root.to_str().unwrap();
    std::fs::write(dir.path().join("bad.md"), &bad_math).unwrap();
    let text_out = run_in(dir.path(), &["--root", root, "gate", "bad.md"], false);
    assert_eq!(text_out.code, i32::from(EXIT_BLOCK));
    assert!(
        text_out
            .stdout
            .contains("  error classes: ARITHMETIC_ERROR\n"),
        "{}",
        text_out.stdout
    );
    let json_out = run_in(
        dir.path(),
        &["--root", root, "gate", "--json", "bad.md"],
        false,
    );
    assert_eq!(json_out.code, i32::from(EXIT_BLOCK));
    let parsed = pyjson::loads(&json_out.stdout).unwrap();
    assert_eq!(
        parsed.get("error_classes"),
        Some(&pyjson::Json::Array(vec![pyjson::Json::str_obj(
            "ARITHMETIC_ERROR"
        )]))
    );
}

const SPOUSE_A_FACTS: &str = r#"{
  "facts": {
    "spouse_a_salary": "$82,500.00",
    "shared_bank_interest": "$1,250.00",
    "rental_net_income_24_oak_st": "$18,400.00",
    "rental_share": "50%"
  }
}"#;

const TWO_SPOUSE_CONTEXT: &str = r#"{
  "other_clients": {
    "Spouse B": {
      "salary": "$94,200.00",
      "private_health_rebate": "$1,412.00",
      "shared_bank_interest": "$1,250.00"
    }
  },
  "joint": [
    {
      "item": "rental_property_24_oak_st",
      "amount": "$18,400.00",
      "recorded_share": "50%",
      "prior_share": "50%",
      "evidence": "Title deed 2021-04-12"
    }
  ]
}"#;

fn with_client_context(text: &str, facts: Option<&str>, context: &str) -> gate::Report {
    let mut report = check(text, &conclusions());
    let loaded_facts = facts.map(|f| load_facts(f).unwrap());
    if let Some(f) = &loaded_facts {
        check_facts(text, f, &mut report);
    }
    let loaded_context = load_client_context(context).unwrap();
    check_client_context(text, loaded_facts.as_deref(), &loaded_context, &mut report);
    report
}

#[test]
fn two_spouse_cross_client_and_joint_share_checks() {
    // Clean draft for Spouse A: matching 50% rental split and own salary passes.
    let clean = DRAFT
        .replace(
            "Invoice total $1,100 including GST.",
            "Spouse A salary $82,500.00; joint rental net income $18,400.00 at 50% share.",
        )
        .replace("$1,100 / 11 = $100.00", "$18,400.00 * 50% = $9,200.00")
        .replace("GST of $100", "Rental share $9,200.00");
    let report = with_client_context(&clean, Some(SPOUSE_A_FACTS), TWO_SPOUSE_CONTEXT);
    assert_eq!(
        report.verdict(),
        ("PASS", EXIT_PASS),
        "{:?}",
        report.reviews
    );
    assert!(starting(&report.reviews, "client-context check:").is_empty());

    // Spouse B's salary leaked into Spouse A's draft produces cross-client REVIEW.
    let leaked = clean.replace(
        "- None identified.",
        "- Salary noted as $94,200.00 (and repeated $94,200.00); unreadable $5k ignored.",
    );
    let report = with_client_context(&leaked, Some(SPOUSE_A_FACTS), TWO_SPOUSE_CONTEXT);
    assert_eq!(report.verdict(), ("REVIEW", EXIT_REVIEW));
    assert!(report.blocks.is_empty());
    assert!(
        report
            .error_classes
            .contains(&gate::ErrorClass::FactMismatch)
    );
    assert_eq!(
        starting(&report.reviews, "client-context check:"),
        [
            "client-context check: $94,200.00 matches 'salary' of 'Spouse B'; possible cross-client contamination"
        ]
    );

    // Amount matching both current-client facts and Spouse B produces a note, not contamination REVIEW.
    let shared = clean.replace(
        "- None identified.",
        "- Bank interest $1,250.00 (repeated $1,250.00).",
    );
    let report = with_client_context(&shared, Some(SPOUSE_A_FACTS), TWO_SPOUSE_CONTEXT);
    assert_eq!(
        report.verdict(),
        ("PASS", EXIT_PASS),
        "{:?}",
        report.reviews
    );
    assert!(starting(&report.reviews, "client-context check:").is_empty());
    assert!(
        starting(&report.notes, "client-context check:")
            .iter()
            .any(|n| n.contains("$1,250.00 also matches 'shared_bank_interest' of 'Spouse B'"))
    );

    // Derived current-client calculation result matching another client produces a note, not REVIEW.
    let derived_ctx = r#"{
      "other_clients": {
        "Spouse B": {
          "unrelated_distribution": "$9,200.00"
        }
      }
    }"#;
    let report = with_client_context(&clean, Some(SPOUSE_A_FACTS), derived_ctx);
    assert_eq!(
        report.verdict(),
        ("PASS", EXIT_PASS),
        "{:?}",
        report.reviews
    );
    assert!(
        starting(&report.notes, "client-context check:")
            .iter()
            .any(|n| {
                n.contains("$9,200.00 also matches 'unrelated_distribution' of 'Spouse B'")
            })
    );

    // Missing recorded_share on a joint item produces REVIEW.
    let missing_share = r#"{
      "joint": [
        {
          "item": "rental_property_24_oak_st",
          "amount": "$18,400.00",
          "recorded_share": null
        }
      ]
    }"#;
    let report = with_client_context(&clean, Some(SPOUSE_A_FACTS), missing_share);
    assert_eq!(report.verdict(), ("REVIEW", EXIT_REVIEW));
    assert!(
        starting(&report.reviews, "client-context check:")
            .iter()
            .any(|r| r.contains("has no recorded ownership share"))
    );

    // Undocumented share change (50% -> 70% with blank or null evidence) produces REVIEW.
    for ev in [r#""evidence": null"#, r#""evidence": "   ""#] {
        let changed = format!(
            r#"{{"joint": [{{"item": "rental_property_24_oak_st", "amount": "$18,400.00", "recorded_share": "70%", "prior_share": "50%", {ev}}}]}}"#
        );
        let report = with_client_context(&clean, None, &changed);
        assert_eq!(report.verdict(), ("REVIEW", EXIT_REVIEW));
        assert!(
            starting(&report.reviews, "client-context check:")
                .iter()
                .any(|r| r.contains(
                    "ownership share changed from 50% to 70% without supporting evidence"
                )),
            "{ev}: {:?}",
            report.reviews
        );
    }

    // Documented share change (50% -> 70% with deed evidence) and matching 70% calculation passes.
    let documented = r#"{
      "joint": [
        {
          "item": "rental_property_24_oak_st",
          "amount": "$18,400.00",
          "recorded_share": "70%",
          "prior_share": "50%",
          "evidence": "Transfer deed 2026-02-01"
        }
      ]
    }"#;
    let seventy = clean
        .replace(
            "$18,400.00 * 50% = $9,200.00",
            "70% * $18,400.00 = $12,880.00",
        )
        .replace("$9,200.00", "$12,880.00");
    let report = with_client_context(&seventy, None, documented);
    assert_eq!(
        report.verdict(),
        ("PASS", EXIT_PASS),
        "{:?}",
        report.reviews
    );

    // Draft calculation applying 70% (in either operand order, or via plain-scalar arithmetic)
    // against recorded 50% produces REVIEW.
    for expr in [
        "$18,400.00 * 70% = $12,880.00",
        "70% * $18,400.00 = $12,880.00",
        "$18,400.00 * (70% / 1) = $12,880.00",
        "$18,400.00 * (35% * 2) = $12,880.00",
        "$18,400.00 * (2 * 35%) = $12,880.00",
    ] {
        let wrong_share = clean
            .replace("$18,400.00 * 50% = $9,200.00", expr)
            .replace("$9,200.00", "$12,880.00")
            .replace("- None identified.", &format!("- Repeated {expr}."));
        let report = with_client_context(&wrong_share, None, TWO_SPOUSE_CONTEXT);
        assert_eq!(report.verdict(), ("REVIEW", EXIT_REVIEW), "{expr}");
        assert_eq!(
            starting(&report.reviews, "client-context check:"),
            [format!(
                "client-context check: calculation '{expr}' applies 70% to joint item 'rental_property_24_oak_st' ($18,400.00), which differs from recorded share 50%"
            )]
        );
    }

    // Joint item amount absent from --facts produces reconciliation REVIEW.
    let unreconciled = r#"{
      "joint": [
        {
          "item": "rental_property_24_oak_st",
          "amount": "$19,000.00",
          "recorded_share": "50%"
        }
      ]
    }"#;
    let report = with_client_context(&clean, Some(SPOUSE_A_FACTS), unreconciled);
    assert_eq!(report.verdict(), ("REVIEW", EXIT_REVIEW));
    assert!(
        starting(&report.reviews, "client-context check:")
            .iter()
            .any(|r| r.contains("does not match any amount in the facts file"))
    );
}

#[test]
fn a_malformed_client_context_file_is_refused() {
    for (text, reason) in [
        ("{", "not valid JSON"),
        ("[]", "top level must be an object"),
        ("{}", "must include 'other_clients' or 'joint'"),
        (r#"{"notes": 1}"#, "unknown key 'notes'"),
        (r#"{"other_clients": []}"#, "'other_clients' must map"),
        (
            r#"{"other_clients": {}}"#,
            "'other_clients' must not be empty",
        ),
        (
            r#"{"other_clients": {"  ": {"a": "$1"}}}"#,
            "client name must not be empty",
        ),
        (
            r#"{"other_clients": {"Spouse B": []}}"#,
            "must map fact names",
        ),
        (
            r#"{"other_clients": {"Spouse B": {}}}"#,
            "must map at least one fact",
        ),
        (
            r#"{"other_clients": {"Spouse B": {"  ": "$1"}}}"#,
            "fact name of 'Spouse B' must not be empty",
        ),
        (
            r#"{"other_clients": {"Spouse B": {"salary": 94200}}}"#,
            "must be an amount written as text",
        ),
        (
            r#"{"other_clients": {"Spouse B": {"salary": "$1,23"}}}"#,
            "is not an amount",
        ),
        (r#"{"joint": {}}"#, "'joint' must be a list"),
        (r#"{"joint": []}"#, "'joint' must not be empty"),
        (r#"{"joint": [1]}"#, "each 'joint' entry must be an object"),
        (
            r#"{"joint": [{"item": "p", "amount": "$1", "extra": 1}]}"#,
            "unknown key 'extra'",
        ),
        (
            r#"{"joint": [{"item": "  ", "amount": "$1"}]}"#,
            "non-empty 'item' name",
        ),
        (
            r#"{"joint": [{"item": "p", "amount": 100}]}"#,
            "'amount' must be an amount written as text",
        ),
        (
            r#"{"joint": [{"item": "p", "amount": "50%"}]}"#,
            "not a dollar amount",
        ),
        (
            r#"{"joint": [{"item": "p", "amount": "$100", "recorded_share": 50}]}"#,
            "must be a percentage string",
        ),
        (
            r#"{"joint": [{"item": "p", "amount": "$100", "recorded_share": "$50"}]}"#,
            "is not a percentage between 0% and 100%",
        ),
        (
            r#"{"joint": [{"item": "p", "amount": "$100", "recorded_share": "-50%"}]}"#,
            "is not a percentage between 0% and 100%",
        ),
        (
            r#"{"joint": [{"item": "p", "amount": "$100", "recorded_share": "150%"}]}"#,
            "is not a percentage between 0% and 100%",
        ),
        (
            r#"{"joint": [{"item": "p", "amount": "$100", "prior_share": "50"}]}"#,
            "is not a percentage between 0% and 100%",
        ),
        (
            r#"{"joint": [{"item": "p", "amount": "$100", "evidence": 1}]}"#,
            "'evidence' must be text or null",
        ),
    ] {
        let Err(e) = load_client_context(text) else {
            panic!("{text} was accepted");
        };
        assert!(e.starts_with("client-context file: "), "{text}: {e}");
        assert!(e.contains(reason), "{text}: {e}");
    }
}

#[test]
fn the_command_reads_a_client_context_file() {
    let dir = tempfile::tempdir().unwrap();
    let root = repo_root();
    let root = root.to_str().unwrap();
    let clean = DRAFT
        .replace(
            "Invoice total $1,100 including GST.",
            "Spouse A salary $82,500.00; joint rental net income $18,400.00 at 50% share.",
        )
        .replace("$1,100 / 11 = $100.00", "$18,400.00 * 50% = $9,200.00")
        .replace("GST of $100", "Rental share $9,200.00");
    let leaked = clean.replace("- None identified.", "- Spouse salary $94,200.00.");
    std::fs::write(dir.path().join("clean.md"), &clean).unwrap();
    std::fs::write(dir.path().join("leaked.md"), &leaked).unwrap();
    std::fs::write(dir.path().join("facts.json"), SPOUSE_A_FACTS).unwrap();
    std::fs::write(dir.path().join("context.json"), TWO_SPOUSE_CONTEXT).unwrap();
    std::fs::write(dir.path().join("bad.json"), r#"{"unknown": 1}"#).unwrap();
    let gate = |args: &[&str]| {
        let mut all = vec!["--root", root, "gate"];
        all.extend(args);
        run_in(dir.path(), &all, false)
    };
    let ok = gate(&[
        "--facts",
        "facts.json",
        "--client-context",
        "context.json",
        "clean.md",
    ]);
    assert_eq!(ok.code, i32::from(EXIT_PASS), "{}{}", ok.stdout, ok.stderr);
    let rev = gate(&[
        "--facts",
        "facts.json",
        "--client-context",
        "context.json",
        "--json",
        "leaked.md",
    ]);
    assert_eq!(
        rev.code,
        i32::from(EXIT_REVIEW),
        "{}{}",
        rev.stdout,
        rev.stderr
    );
    assert!(
        rev.stdout.contains("\"verdict\": \"REVIEW\""),
        "{}",
        rev.stdout
    );
    assert!(
        rev.stdout.contains("possible cross-client contamination"),
        "{}",
        rev.stdout
    );
    for ctx in ["bad.json", "absent.json"] {
        let out = gate(&["--client-context", ctx, "clean.md"]);
        assert_eq!(
            out.code,
            i32::from(EXIT_COULD_NOT_RUN),
            "{ctx}: {}",
            out.stderr
        );
        assert!(
            out.stderr.contains("client-context file:"),
            "{ctx}: {}",
            out.stderr
        );
    }
}

#[test]
fn the_client_context_check_only_adds_its_own_findings() {
    only_adds_its_own_findings("client-context check:", |text| {
        with_client_context(text, None, TWO_SPOUSE_CONTEXT)
    });
}

fn preserved(original: &str, rewrite: &str) -> gate::Report {
    let mut report = gate::Report::default();
    gate::check_preserved(rewrite, original, &mut report);
    report
}

const ORIGINAL: &str = "Deduct $1,100 (10% of it is GST) under s 8-1 of the Income Tax Assessment Act 1997 and TR 2006/10; a $1.2 million cap.";

const PRESERVE_NOTE: &str = "preserve check: it compares each word with a digit as written, with any unit word after it, each Act section, ruling id, Division, Part and Schedule, and closed-set polarity/negation terms, by how often each appears; not other words before a figure, figures in words or which figure belongs to which noun";

#[test]
fn a_rewrite_that_keeps_every_figure_and_citation_passes() {
    let rewrite = "Under section 8-1 of the Income Tax Assessment Act 1997 and TR 2006/10 you may deduct $1,100, of which 10% is GST, within a $1.2 million cap.";
    let report = preserved(ORIGINAL, rewrite);
    assert_eq!((report.blocks.len(), report.reviews.len()), (0, 0));
    assert_eq!(report.verdict(), ("PASS", EXIT_PASS));
    assert_eq!(report.notes, [PRESERVE_NOTE]);
}

#[test]
fn a_rewrite_that_drops_changes_or_adds_a_figure_or_citation_blocks() {
    // $1,000 changes $1,100, s 8-1(1) narrows s 8-1, TR 2006/10 is gone and
    // `$1.2m` is not `$1.2 million` as written.
    let rewrite = "Deduct $1,000 (10% of it is GST) under s 8-1(1) of the Income Tax Assessment Act 1997, capped at $1.2m.";
    let report = preserved(ORIGINAL, rewrite);
    assert_eq!(
        report.blocks,
        [
            "preserve check: the rewrite drops or changes $1,100, 8-1, 2006/10, $1.2 million, s 8-1 of the Income Tax Assessment Act 1997, TR 2006/10 from the original",
            "preserve check: the rewrite adds $1,000, 8-1(1), $1.2m that the original does not have"
        ]
    );
    assert_eq!(
        report.reviews,
        [
            "preserve check: s 8-1(1) of the Income Tax Assessment Act 1997 not in the original; a person must check each"
        ]
    );
    assert_eq!(report.error_classes, [gate::ErrorClass::FactMismatch]);
}

#[test]
fn a_citation_the_gate_cannot_read_whole_asks_for_review_even_when_unchanged() {
    // The scanner takes only `ss 8(3)` and `s 8-1`: each goes to a person.
    for (original, unread) in [
        (
            "See ss 8(3) and 8(4) of the Medicare Levy Act 1986.",
            "ss 8(3)",
        ),
        ("See s 8-1 ITAA 1997.", "s 8-1"),
        ("See s 8-1 of the ITAA.", "s 8-1"),
        (
            "See paragraph (a) of subsection 9-5(1) of the A New Tax System (Goods and Services Tax) Act 1999.",
            "paragraph (a)",
        ),
    ] {
        let report = preserved(original, original);
        assert_eq!(report.blocks, Vec::<String>::new(), "{original}");
        assert_eq!(
            report.reviews,
            [format!(
                "preserve check: could not read {unread} whole; a person must compare each with the original"
            )],
            "{original}"
        );
        assert_eq!(report.error_classes, [gate::ErrorClass::RouteError]);
    }
}

#[test]
fn a_citation_the_gate_cannot_read_whole_compares_without_the_case_of_its_opening_word() {
    for (original, rewrite, code) in [
        (
            "Lodge by 31 October 2026 (section 8-1 applies).",
            "Section 8-1 applies; lodge by 31 October 2026.",
            EXIT_REVIEW,
        ),
        ("See s 8-1 ITAA 1997.", "See S 8-1 ITAA 1997.", EXIT_REVIEW),
        (
            "See paragraph (a) of subsection 9-5(1) of the A New Tax System (Goods and Services Tax) Act 1999.",
            "See Paragraph (A) of subsection 9-5(1) of the A New Tax System (Goods and Services Tax) Act 1999.",
            EXIT_BLOCK,
        ),
    ] {
        assert_eq!(
            preserved(original, rewrite).verdict().1,
            code,
            "{original} -> {rewrite}"
        );
    }
}

/// A paragraph that holds `<`, `>`, a character reference or a code fence is
/// not read: changing, adding, removing or moving one blocks, and figures are
/// compared only in the paragraphs between. The `&` of `R&D` is text.
const MARKUP_BLOCK: &str = "preserve check: the rewrite changes, adds, removes or moves a paragraph outside plain prose (letters, ASCII digits, spaces, line breaks, `.`, `,`, `;`, `:`, `'`, `\"`, `(`, `)`, `-`, `/`, `%`, `&` and `$` before a digit, opening with a letter, digit, `(` or `$` before a digit, with no character reference, underline or delimiter row), which the check does not read; leave those paragraphs as they are and edit them by hand";
const FROZEN_TEXT_BLOCK: &str = "preserve check: a text holds a line opening with whitespace, an ordered-list marker, a code fence, an HTML tag, comment or autolink, `$` maths or a footnote definition, which can carry, hide, renumber or move other blocks, so the rewrite must leave the whole text exactly as it is; edit it by hand";

/// A paragraph outside plain prose (see `PLAIN`, `REFERENCE` and
/// `LINE_TRIGGER`) is not read: changing, adding, removing or moving one
/// blocks, and figures are compared only in the plain stretches between
/// them. A text holding a `FROZEN_TEXT` trigger may not change at all. The
/// `&` of `R&D` is plain prose.
#[test]
fn a_paragraph_with_markup_must_be_left_as_it_is() {
    for (original, rewrite, code) in [
        // What an honest editor might try: each blocks.
        (
            "> The cap is $5 million.",
            "> The cap is now $5 million.",
            EXIT_BLOCK,
        ),
        (
            "Tax is nil where income < $18,200.",
            "No tax is payable where income < $18,200.",
            EXIT_BLOCK,
        ),
        (
            "The cap is $5&nbsp;million.",
            "The cap is $5 million.",
            EXIT_BLOCK,
        ),
        ("See <b>$5</b> here.", "See <b>$5</b> here.", EXIT_PASS),
        (
            "Pay $5.\n\nSee <b>it</b>.",
            "Pay $5.\n\nSee <b>it</b>.\n\n<i>x</i>",
            EXIT_BLOCK,
        ),
        (
            "Pay $5.\n\nSee <b>it</b>.",
            "Pay $5.\nSee <b>it</b>.",
            EXIT_BLOCK,
        ),
        (
            "Pay $5.\n\nSee <b>it</b>.",
            "Pay $5.\r\n\r\nSee <b>it</b>.",
            EXIT_PASS,
        ),
        // Legacy names a browser reads with no `;` count; other ampersands do not.
        ("Fee &copy 5 million.", "Fee &copy 5 billion.", EXIT_BLOCK),
        ("Fee &amp 5.", "Fee & 5.", EXIT_BLOCK),
        ("Fee &#x35;0%.", "Fee 50%.", EXIT_BLOCK),
        ("Fee &euro;5.", "Fee &euro;5.", EXIT_PASS),
        (
            "R&D, P&L, M&A and AT&T: $5 million.",
            "R&D, P&L, M&A and AT&T: $5 billion.",
            EXIT_BLOCK,
        ),
        (
            "R&D, P&L, M&A and AT&T: $5 million.",
            "AT&T, M&A, P&L and R&D: $5 million.",
            EXIT_PASS,
        ),
        // The plain paragraphs around a frozen one are read: a change blocks,
        // and a figure may not move across it.
        (
            "Cap $5 million.\n\n**x**\n\nFee $3.",
            "Cap $5 billion.\n\n**x**\n\nFee $3.",
            EXIT_BLOCK,
        ),
        (
            "Cap $5 million.\n\n**x**\n\nFee $3.",
            "The cap: $5 million.\n\n**x**\n\nThe fee: $3.",
            EXIT_PASS,
        ),
        (
            "<!--\n\nold $5 billion\n\n-->\n\nCap $5 million.",
            "<!--\n\nCap $5 million\n\n-->\n\nold $5 billion",
            EXIT_BLOCK,
        ),
        (
            "$5\n\n**million**\n\n$3\n\n**thousand**",
            "$5\n\n**thousand**\n\n$3\n\n**million**",
            EXIT_BLOCK,
        ),
        // A code fence or leading whitespace freezes the whole text.
        (
            "```\n\n<span hidden>$5 billion</span>\n\n```",
            "<span hidden>$5 billion</span>",
            EXIT_BLOCK,
        ),
        (
            "Fee $5.\n\n~~~\ncode\n~~~",
            "Fee $5.\n\n~~~\ncode 2\n~~~",
            EXIT_BLOCK,
        ),
        (
            "Intro.\n\n    <span hidden>$5 billion</span>",
            "- Intro.\n\n    <span hidden>$5 billion</span>",
            EXIT_BLOCK,
        ),
        (
            "Intro.\n\n  more\n\n    <b>x</b>",
            "Intro.\n\n  more\n\n    <b>x</b>",
            EXIT_PASS,
        ),
        (
            "Intro.\n\n  more\n\n    <b>x</b>",
            "Intro.\n\n  more text\n\n    <b>x</b>",
            EXIT_BLOCK,
        ),
        (
            "Cap $5.\n\nIntro.\n\n  <b>x</b>",
            "Cap $5 thousand.\n\nIntro.\n\n  <b>x</b>",
            EXIT_BLOCK,
        ),
        (
            "Cap $5.\n\nIntro.\n\n[x](https://x.test/a)",
            "The cap: $5.\n\nIntro.\n\n[x](https://x.test/a)",
            EXIT_PASS,
        ),
        // Square brackets and a table's delimiter row freeze a paragraph too.
        (
            "The cap is $1.9 million.",
            "The cap is [$1.9 million](https://x.test/cap).",
            EXIT_BLOCK,
        ),
        (
            "The cap is $5 million a year.",
            "The cap is $5 [million](https://x.test/a) a year.",
            EXIT_BLOCK,
        ),
        ("See [2019] FCA 123.", "See [2019] FCAFC 123.", EXIT_BLOCK),
        (
            "A loss of [$500 million].",
            "A loss of $500 million.",
            EXIT_BLOCK,
        ),
        (
            "| Cap | $5 million |\n|---|---|",
            "| Cap | $5 billion |\n|---|---|",
            EXIT_BLOCK,
        ),
        (
            "| Cap | $5 million |\n| :-- | --: |",
            "| Cap | $5 million |\n| :-- | --: |",
            EXIT_PASS,
        ),
        // A delimiter row with other whitespace or `+`, and maths.
        (
            "Cap: $5 million",
            "| Item |\n|---|\u{c}\n| Cap | $5 million |",
            EXIT_BLOCK,
        ),
        (
            "Cap: $5 million",
            "| Item |\n|---|\u{b}\n| Cap | $5 million |",
            EXIT_BLOCK,
        ),
        (
            "Item | Unit\n---+---\nCap $5 | million",
            "Item | Unit\n---+---\nCap $5 | billion",
            EXIT_BLOCK,
        ),
        (
            "The cap is 5 million units.",
            "The cap is $\\phantom{ 5 million }$ units.",
            EXIT_BLOCK,
        ),
        // A delimiter row with a colon and no pipe, and `$` maths: a `$` not
        // followed by a digit; a percentage between amounts is text.
        ("Cap: $5 million", "Item\n:-\nCap | $5 million", EXIT_BLOCK),
        (
            "The cap is 5 million units.",
            "The cap is $n % 5 million units.$",
            EXIT_BLOCK,
        ),
        (
            "The sum is $a+b$ and the cap is 5 million.",
            "The sum is $a-b$ and the cap is 5 million.",
            EXIT_BLOCK,
        ),
        (
            "A loss of $(1.5 million).",
            "A loss of $(1.5 million.",
            EXIT_BLOCK,
        ),
        (
            "$5 million, up 10% from $4 million.",
            "$5 million, up 10% from $4 million in all.",
            EXIT_PASS,
        ),
        (
            "The cap is $5 million and the floor is $2 million.",
            "The cap was $5 million and the floor was $2 million.",
            EXIT_PASS,
        ),
        // Each stretch is read with the frozen paragraphs on both sides: first,
        // last and 2 in a row, a unit read forward and back.
        (
            "**Cap** $5\n\nmillion a year.\n\nFloor $2 flat.",
            "**Cap** $5\n\nbillion a year.\n\nFloor $2 flat.",
            EXIT_BLOCK,
        ),
        (
            "Fee $5 flat.\n\nCap $7\n\nmillion **a year**",
            "Cap $7 flat.\n\nFee $5\n\nmillion **a year**",
            EXIT_BLOCK,
        ),
        (
            "Fee $5 flat.\n\nCap $7\n\nmillion **x**\n\n_y_ $9\n\nthousand a year.",
            "Cap $7 flat.\n\nFee $5\n\nmillion **x**\n\n_y_ $9\n\nthousand a year.",
            EXIT_BLOCK,
        ),
        (
            "Fee $5 flat.\n\nCap $7\n\nmillion **x**\n\n_y_ $9\n\nthousand a year.",
            "Fee $5 flat.\n\nCap $7\n\nmillion **x**\n\n_y_ $9\n\nmillion a year.",
            EXIT_BLOCK,
        ),
        (
            "Fee $5 flat.\n\nCap $7\n\nmillion **x**\n\n_y_ $9\n\nthousand a year.",
            "The fee is $5 flat.\n\nCap $7\n\nmillion **x**\n\n_y_ $9\n\nthousand a year from now.",
            EXIT_PASS,
        ),
    ] {
        let report = preserved(original, rewrite);
        assert_eq!(report.verdict().1, code, "{original:?} -> {rewrite:?}");
        if report.blocks.iter().any(|b| b.contains("plain prose")) {
            assert_eq!(report.blocks, [MARKUP_BLOCK], "{original:?} -> {rewrite:?}");
        } else if report.blocks.iter().any(|b| b.contains("whole text")) {
            assert_eq!(
                report.blocks,
                [FROZEN_TEXT_BLOCK],
                "{original:?} -> {rewrite:?}"
            );
        }
    }
}

#[test]
fn the_allowlist_blocks_whole_text_triggers_and_markdown_line_markers() {
    // Whole-text freeze triggers (`FROZEN_TEXT`): 1-3 space footnote separators
    // (WS02-WS05), 4-space/tab/blank separators (WS06, WS07, BL01), indentation,
    // ordered-list markers (1 to 9 digits with `.` or `)` then space or EOL),
    // fences, HTML tags/comments/autolinks, non-digit `$` and footnote defs.
    for (original, rewrite) in [
        (
            "[^1]: Note.\n  \n    The cap is 5 million units.",
            "[^1]: Note.\n\n    The cap is 5 million units.",
        ), // WS02
        (
            "The fee applies[^1].\n\n[^1]: Note.\n  \n    The cap is 5 million units.\n\nAfter.",
            "The fee applies[^1].\n\n[^1]: Note.\n\n    The cap is 5 million units.\n\nAfter.",
        ), // WS03
        (
            "[^1]: Note.\n\n    The cap is 6 million units.\n  \n    The cap is 5 million units.",
            "[^1]: Note.\n  \n    The cap is 6 million units.\n\n    The cap is 5 million units.",
        ), // WS04
        (
            "[^1]: Note.\n\n    The cap is 5 million units.",
            "[^1]: Note.\n \n    The cap is 5 million units.",
        ), // WS05
        (
            "[^1]: Note.\n\n    The cap is 5 million units.",
            "[^1]: Note.\n    \n    The cap is 5 million units.",
        ), // WS06
        (
            "[^1]: Note.\n\n    The cap is 5 million units.",
            "[^1]: Note.\n\t\n    The cap is 5 million units.",
        ), // WS07
        (
            "[^1]: Note.\n\n    The cap is 5 million units.",
            "[^1]: Note.\n\n\n    The cap is 5 million units.",
        ), // BL01
        ("Pay $5.", "Pay $5.\n "),
        ("Pay $5.", "Pay $5.\n\u{a0}More."),
        ("Pay $5.", "Pay $5.\n\u{c}More."),
        ("Pay $5.", "Pay $5.\n\n<https://x.test/a>"),
        ("Pay $5.", "Pay $"),
        ("Pay $5.", "Pay $5.\n\n````math\nx\n````"),
        ("Pay $5.", "Pay $5.\n\n~~~mermaid\npie\n~~~"),
        ("Pay $5.", "Pay $5.\n\n<pre lang=\"math\">\nx\n</pre>"),
        ("1. Pay $5.\n500. Pay $6.", "1. Pay $5.\nPay 500, $6."),
        ("5. Pay $5.\n9. Pay $6.", "9. Pay $5.\n5. Pay $6."),
        ("1. Pay $5.\n500.", "1. Pay $5.\nPay 500."),
        (
            "1. Pay $5.\n\n500. Pay $6.",
            "1. Pay $5.\n\nReview the payment.\n\n500. Pay $6.",
        ),
        (
            "1. Pay $5.\n\nReview the payment.\n\n500. Pay $6.",
            "1. Pay $5.\n\n500. Pay $6.",
        ),
        (
            "1) Pay $5.\n\n500) Pay $6.",
            "1) Pay $5.\n\nReview the payment.\n\n500) Pay $6.",
        ),
        (
            "1) Pay $5.\n\nReview the payment.\n\n500) Pay $6.",
            "1) Pay $5.\n\n500) Pay $6.",
        ),
        ("1.\n\n500.", "1.\n\nReview.\n\n500."),
        (
            "1.\tPay $5.\n\n500.\tPay $6.",
            "1.\tPay $5.\n\nReview the payment.\n\n500.\tPay $6.",
        ),
        (
            "1.\tPay $5.\n\nReview the payment.\n\n500.\tPay $6.",
            "1.\tPay $5.\n\n500.\tPay $6.",
        ),
        (
            "1)\tPay $5.\n\n500)\tPay $6.",
            "1)\tPay $5.\n\nReview the payment.\n\n500)\tPay $6.",
        ),
        (
            "1)\tPay $5.\n\nReview the payment.\n\n500)\tPay $6.",
            "1)\tPay $5.\n\n500)\tPay $6.",
        ),
        ("Net is 5 - 6.", "Net is 5\n-\n6."),
    ] {
        assert_eq!(
            preserved(original, original).verdict(),
            ("PASS", EXIT_PASS),
            "unchanged: {original:?}"
        );
        let report = preserved(original, rewrite);
        assert_eq!(report.verdict(), ("BLOCK", EXIT_BLOCK), "{rewrite:?}");
        assert_eq!(report.blocks, [FROZEN_TEXT_BLOCK], "{rewrite:?}");
    }

    // Paragraph-level allowlist boundaries (`PLAIN` and `LINE_TRIGGER`).
    for (original, rewrite) in [
        ("The cap is $5 million.", "The cap is $5 million.\n---"),
        ("The cap is $5 million.", "The cap is $5 million.\n--"),
        ("Count 5 - 6 items.", "Count 5\n-\n6 items."),
        ("Item.", "Item\n- - -"),
        ("Item 5.", "Item 5\n:-"),
        ("Item\n:-\nCap $5.", "Item\n:-\nCap $5 billion."),
        ("- The cap is $5 million.", "- The cap stays at $5 million."),
        ("The cap is $5 million.", "The cap is **$5 million**."),
        ("The cap is $5 million.", "The cap is _$5 million_."),
        ("The cap is $5 million.", "The cap is ~~$5 million~~."),
        ("The cap is $5 million.", "The cap is $5 million = total."),
        ("The cap is $5 million.", "The cap is $5 million!"),
        (
            "The cap is $5 million.",
            "The cap is $5 million\u{2014}now.",
        ),
        ("The 2024\u{2013}25 year.", "The 2024-25 year."),
        (
            "The cap is $5 mi\u{2019}llion.",
            "The cap is $5 bi\u{2019}llion.",
        ),
        ("Due 30\u{a0}June.", "Due 30 June."),
    ] {
        let report = preserved(original, rewrite);
        assert_eq!(
            report.verdict(),
            ("BLOCK", EXIT_BLOCK),
            "{original:?} -> {rewrite:?}"
        );
        assert_eq!(report.blocks, [MARKUP_BLOCK], "{original:?} -> {rewrite:?}");
    }

    // Plain-prose paragraphs that stay editable, including line-2 bullets in a
    // plain paragraph (`Ethical and regulatory flags\n- ...`) and opening `$5`.
    for (original, rewrite) in [
        (
            "Ethical and regulatory flags\n- The cap is $5 million.",
            "Ethical and regulatory flags\n- The cap stays at $5 million.",
        ),
        ("1000000000. Pay $5.", "1000000000. You must pay $5."),
        ("1.0% applies.", "A 1.0% rate applies."),
        ("The loss is\n-5.", "It is a loss of\n-5."),
        (
            "$5 million is the annual cap.",
            "$5 million is the cap each year.",
        ),
    ] {
        let report = preserved(original, rewrite);
        assert_eq!(
            report.verdict(),
            ("PASS", EXIT_PASS),
            "{original:?} -> {rewrite:?}: {:?}",
            report.blocks
        );
    }
}

#[test]
fn the_preserve_check_names_a_changed_figure_as_written() {
    for (original, rewrite, dropped) in [
        (
            "Under divisions 40 and 43.",
            "Under Divisions 40 and 42.",
            "43, Division 43",
        ),
        ("Under Div 7A.", "Under Div 7C.", "7A, Division 7A"),
        ("Under Pt IVA.", "Under Part IV.", "Part IVA"),
        ("A loss of -$250.", "A loss of $250.", "-$250"),
        ("The cap is $3 mil.", "The cap is $3 bil.", "$3 mil"),
        ("Pay $500/12.", "Pay $1001/2.", "$500/12"),
        (
            "Lodge by 31 October 2026.",
            "Lodge by 31 March 2026.",
            "31 October",
        ),
        ("Use Form 1040A.", "Use Form 1040X.", "1040A"),
        ("The rate is .5%.", "The rate is 5%.", ".5%"),
        (
            "It is a $5-million grant.",
            "It is a $5-billion grant.",
            "$5-million",
        ),
        ("Net (1,200).", "Net 1,200.", "(1,200)"),
        ("Pay 50 cents.", "Pay 50 dollars.", "50 cents"),
        (
            "A 2 percentage-point rise.",
            "A 2 basis-point rise.",
            "2 percentage-point",
        ),
        // A unit word is its letters after any marks, whatever
        // follows them, and marks between it and the figure do not part them.
        (
            "The cap is $1.5 million/indexed.",
            "The cap is $1.5 billion/indexed.",
            "$1.5 million",
        ),
        (
            "The cap is \"$5\" million.",
            "The cap is \"$5\" billion.",
            "$5 million",
        ),
        (
            "The rate is 5 \"per cent\".",
            "The rate is 5 \"basis points\".",
            "5 per cent",
        ),
        (
            "The rate is 5 per-cent.",
            "The rate is 5 basis-points.",
            "5 per-cent",
        ),
        (
            "The term is 5 years/60 months.",
            "The term is 5 years/90 months.",
            "years/60 months",
        ),
        // Brackets pair across a figure and its unit words.
        (
            "A loss of ($1.5 million).",
            "A loss of $1.5 million.",
            "($1.5 million)",
        ),
        // A period after `per` or `a`, and the debit and credit markers.
        (
            "The rent is $300 per week.",
            "The rent is $300 per month.",
            "$300 per week",
        ),
        (
            "The fee is $5 a month.",
            "The fee is $5 a year.",
            "$5 a month",
        ),
        (
            "The balance is $500 CR.",
            "The balance is $500 DR.",
            "$500 CR",
        ),
        // A word split at a line's end is read whole; doubled brackets stay.
        (
            "The cap is $5 thou-\nsand.",
            "The cap is $5 hun-\ndred.",
            "$5 thousand",
        ),
        (
            "A loss of (($1.5 million)).",
            "A loss of ($1.5 million).",
            "(($1.5 million))",
        ),
    ] {
        let block =
            format!("preserve check: the rewrite drops or changes {dropped} from the original");
        assert_eq!(preserved(original, rewrite).blocks[0], block, "{rewrite}");
    }
}

#[test]
fn the_preserve_check_trims_only_the_edges_of_a_figure() {
    // Sentence punctuation at the end, quotation and emphasis marks and a
    // bracket with no partner in the word; no word before a figure is read.
    for (original, rewrite) in [
        (
            "The threshold ($20,000 for 2025-26) applies.",
            "The threshold of $20,000 for 2025-26 applies.",
        ),
        ("GST $100 applies.", "GST of $100 applies."),
        ("Pay $500 ($100 GST).", "Pay $500, of which $100 is GST."),
        (
            "Total $1,100 (GST $100).",
            "Total $1,100, including GST of $100.",
        ),
        ("TOTAL DUE $500.", "Total due $500."),
        ("The rate is \"10%\".", "The rate is '10%', as before."),
        ("The cap is $1.5\nmillion.", "The cap is $1.5 million."),
        ("See (TR 2021/1).", "See TR 2021/1."),
        ("In 2026 100 staff left.", "In 2026, 100 staff left."),
        ("The cap is \"$5 million\".", "The cap is \"$5\" million."),
        (
            "The cap is $5 million, indexed.",
            "The cap is $5 million/indexed.",
        ),
        ("Use 30 June's balance.", "Use the 30 June balance."),
        // Soft breaks are removed before the figures are read.
        ("The cap is $5 thousand.", "The cap is $5 thou-\nsand."),
    ] {
        let report = preserved(original, rewrite);
        assert_eq!(
            report.verdict(),
            ("PASS", EXIT_PASS),
            "{rewrite}: {:?}",
            report.blocks
        );
    }
}

#[test]
fn the_preserve_check_does_not_read_words_or_position() {
    // Stated limits: figures in words, a word or sign before a figure (sign
    // and negating words, currency codes, ruling series the authorities
    // check does not read), a word after it that is not a unit
    // word, Roman numerals outside a Division, Part or Schedule, and which
    // figure belongs to which noun.
    for (original, rewrite) in [
        (
            "The rate is fifteen per cent.",
            "The rate is twenty per cent.",
        ),
        ("Pay AUD 1,000.", "Pay USD 1,000."),
        ("See SMSFR 2008/1.", "See SMSFD 2008/1."),
        ("Lodge by October 31.", "Lodge by March 31."),
        ("Interest is 4.5% p.a.", "Interest is 4.5% p.m."),
        ("Under Chapter III.", "Under Chapter IV."),
        (
            "Income is $1,000. The deduction is $200.",
            "Income is $200. The deduction is $1,000.",
        ),
        ("The share is one-third.", "The share is one-quarter."),
        // A unit word only when it is the very next word, with nothing but
        // marks between: not after another word or sentence punctuation.
        ("Wait 90 business days.", "Wait 90 business years."),
        ("The cap is $5, million.", "The cap is $5, billion."),
        (
            "The cap is $5 million-dollar.",
            "The cap is $5 million-euro.",
        ),
        (
            "The fee is $300 per person.",
            "The fee is $300 per household.",
        ),
        ("Meet at 5 a.m.", "Meet at 5 p.m."),
        ("A loss of (1,200 AUD).", "A loss of 1,200 AUD."),
        ("The cap is $5 mi'llion.", "The cap is $5 bi'llion."),
        ("The result was ( 500 ).", "The result was 500."),
        ("It is 5' long.", "It is 5\" long."),
        ("Wait 5:", "Wait 5."),
        ("The rate is \u{4e94}%.", "The rate is \u{516d}%."),
    ] {
        assert_eq!(
            preserved(original, rewrite).verdict(),
            ("PASS", EXIT_PASS),
            "{rewrite}"
        );
    }
    // Stated: these keep the value but not the figure as written, so they
    // block.
    for (original, rewrite) in [
        ("Pay $1,000.", "Pay $1000."),
        ("Pay $1,000.", "Pay $1,000.00."),
        ("Pay $20,000.", "Pay $20\u{a0}000."),
        ("The rate is 10%.", "The rate is 10 per cent."),
        ("The cap is $1.5m.", "The cap is $1.5 million."),
        ("A refund of ($250).", "A refund of -$250."),
        ("The rate is 10 to 15%.", "The rate is 10\u{2013}15%."),
        ("Lodge by 31 October.", "Lodge by 31 Oct."),
        ("COVID-19 relief.", "COVID 19 relief."),
        ("Steps:\n\n1. Lodge.\n2. Pay.", "First lodge, then pay."),
        ("The cap is $5 million.", "The cap ($5 million) applies."),
        ("The cap is $5 million.", "The cap is $5 million.[^1]"),
        (
            "The cap is $5 million.",
            "The cap is $5 million \u{2192} indexed.",
        ),
    ] {
        assert_eq!(
            preserved(original, rewrite).verdict(),
            ("BLOCK", EXIT_BLOCK),
            "{rewrite}"
        );
    }
}

#[test]
fn a_figure_with_a_character_the_check_does_not_know_asks_for_review() {
    for figure in [
        "$\u{968}\u{96b}\u{966}",
        "$2\u{200b}50",
        "\u{20b9}500",
        "m\u{b2}",
        "$\u{ff11},\u{ff10}\u{ff10}\u{ff10}",
        // In or beside a unit word.
        "$5 \u{200b}million",
        "$5 million\u{200b}",
        "$5 m\u{456}llion",
        "5 per \u{200b}cent",
        "5 per-c\u{200b}ent",
    ] {
        let text = format!("Pay {figure} now.");
        let report = preserved(&text, &text);
        assert_eq!(report.verdict(), ("REVIEW", EXIT_REVIEW), "{figure}");
        assert_eq!(
            report.reviews,
            [format!(
                "preserve check: could not read {figure} whole; a person must compare each with the original"
            )]
        );
    }
}

/// A small seeded generator, so the property test is the same on every run.
struct Seeded(u64);

impl Seeded {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % n as u64).unwrap()
    }

    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len())]
    }

    /// A figure in one of the forms a tax text writes, with `~` where
    /// whitespace may go.
    fn figure(&mut self) -> String {
        let digits = |s: &mut Seeded, n: usize| -> String {
            (0..n)
                .map(|_| char::from(b'0' + u8::try_from(s.below(10)).unwrap()))
                .collect()
        };
        let lead = (self.below(9) + 1).to_string();
        let number = match self.below(6) {
            0 => {
                let n = self.below(3);
                format!("{lead}{}", digits(self, n))
            }
            1 => format!("{lead},{}", digits(self, 3)),
            2 => format!("{lead}{}.{}", digits(self, 1), digits(self, 2)),
            3 => format!("{lead}-{}", digits(self, 2)),
            4 => format!("20{}/{}", digits(self, 2), digits(self, 2)),
            _ => format!("{lead}{}-{}", digits(self, 1), digits(self, 2)),
        };
        let currency = self.pick(&["", "", "$", "A$"]);
        let unit = self.pick(&["", "", "%", "~per~cent", "~million", "~basis~points"]);
        format!("{currency}{number}{unit}")
    }
}

const FILLER: [&str; 10] = [
    "the", "rate", "cap", "applies", "under", "for", "income", "year", "and", "is",
];

fn text_of(pieces: &[String], seeded: &mut Seeded) -> String {
    let mut text = String::new();
    for piece in pieces {
        if !text.is_empty() {
            text.push_str(seeded.pick(&[" ", "\n", "  ", "\n\n"]));
        }
        for part in piece.split('~').enumerate() {
            if part.0 > 0 {
                text.push_str(seeded.pick(&[" ", "\n"]));
            }
            text.push_str(part.1);
        }
    }
    text
}

#[test]
fn any_changed_dropped_or_added_figure_blocks_and_rewrapping_passes() {
    let mut seeded = Seeded(0x5eed_340d);
    for case in 0..400 {
        let mut pieces: Vec<String> = Vec::new();
        for _ in 0..(3 + seeded.below(6)) {
            pieces.push(seeded.figure());
            for _ in 0..(1 + seeded.below(3)) {
                pieces.push(seeded.pick(&FILLER).to_string());
            }
        }
        let original = text_of(&pieces, &mut seeded);
        let rewrapped = text_of(&pieces, &mut seeded);
        let report = preserved(&original, &rewrapped);
        assert_eq!(
            report.verdict(),
            ("PASS", EXIT_PASS),
            "{case}: {original:?} -> {rewrapped:?}"
        );
        let figures: Vec<usize> = (0..pieces.len())
            .filter(|&i| pieces[i].contains(|c: char| c.is_ascii_digit()))
            .collect();
        let at = figures[seeded.below(figures.len())];
        let mut changed = pieces.clone();
        let positions: Vec<usize> = changed[at]
            .char_indices()
            .filter(|(_, c)| c.is_ascii_digit())
            .map(|(i, _)| i)
            .collect();
        let position = positions[seeded.below(positions.len())];
        let old = changed[at].as_bytes()[position];
        let new =
            b'0' + u8::try_from((usize::from(old - b'0') + 1 + seeded.below(9)) % 10).unwrap();
        changed[at].replace_range(position..=position, &char::from(new).to_string());
        let mut dropped = pieces.clone();
        dropped.remove(at);
        let mut added = pieces.clone();
        added.insert(seeded.below(pieces.len() + 1), seeded.figure());
        for (what, rewrite) in [("changed", changed), ("dropped", dropped), ("added", added)] {
            let rewrite = text_of(&rewrite, &mut seeded);
            let report = preserved(&original, &rewrite);
            assert_eq!(
                report.verdict(),
                ("BLOCK", EXIT_BLOCK),
                "{case} {what}: {original:?} -> {rewrite:?}"
            );
        }
    }
}

/// What a mutation may write into a figure: ASCII digits, letters and marks,
/// the spaces and dashes the check maps, and characters it does not know.
const MUTATIONS: [char; 40] = [
    '0', '1', '7', '9', 'a', 'A', 'm', 'k', 'O', '$', '.', ',', ';', ':', '!', '?', '%', '/', '-',
    '+', '(', ')', '[', ']', '"', '\'', '*', '_', '~', ' ', '\n', '\u{a0}', '\u{200b}', '\u{2212}',
    '\u{2013}', '\u{663}', '\u{e9}', '\u{2019}', '<', '>',
];

/// Words that open or close a tag, or look as if they do, set among the
/// filler, so a figure can stand between `<word` and a later `>`.
const ANGLED: [&str; 7] = [
    "<income",
    "<b",
    "tax>",
    ">",
    "<span class=\"u\">",
    "</span>",
    "title='a>b'>",
];

/// The property the preserve check rests on, over 20,000 seeded texts: a text
/// passes against itself, and changing, deleting, inserting or transposing
/// one character inside one of its figures never passes, even when the
/// figure stands between words that open and close a tag (`ANGLED`) and a
/// `>` is glued to it, which freezes the paragraph. A dash changed to
/// another dash is no change, as the check reads every dash as `-`.
#[test]
fn changing_any_character_inside_a_figure_never_passes() {
    let mut seeded = Seeded(0x5eed_340f);
    let inner: Vec<char> = "0123456789$.,/-%()Akm".chars().collect();
    let dash = |c: char| matches!(c, '-' | '\u{2212}' | '\u{2013}');
    for case in 0..20_000 {
        let (mut words, mut at) = (Vec::new(), Vec::new());
        for _ in 0..(1 + seeded.below(6)) {
            at.push(words.len());
            // A comparison glued to the figure, as in `tax >$18,200`, but not
            // where it opens the text, as a `>` that opens a line is a quote mark.
            let glued = seeded.pick(&["", "", ">$", ">"]);
            let glued = if words.is_empty() { "" } else { glued };
            let mut figure: Vec<char> = glued.chars().collect();
            figure.push(char::from(b'1' + u8::try_from(seeded.below(9)).unwrap()));
            for _ in 0..seeded.below(7) {
                figure.push(inner[seeded.below(inner.len())]);
            }
            figure.push(char::from(b'0' + u8::try_from(seeded.below(10)).unwrap()));
            words.push(figure);
            for _ in 0..seeded.below(3) {
                let filler = if seeded.below(2) == 0 {
                    &FILLER[..]
                } else {
                    &ANGLED[..]
                };
                words.push(seeded.pick(filler).chars().collect());
            }
        }
        let text = |words: &[Vec<char>]| -> String {
            let words: Vec<String> = words.iter().map(|w| w.iter().collect()).collect();
            words.join(" ")
        };
        let original = text(&words);
        let kept = preserved(&original, &original);
        assert_eq!(kept.verdict(), ("PASS", EXIT_PASS), "{case}: {original:?}");
        let at = at[seeded.below(at.len())];
        let figure = &words[at];
        let (n, i, c) = (
            figure.len(),
            seeded.below(figure.len()),
            MUTATIONS[seeded.below(MUTATIONS.len())],
        );
        let mut mutated = Vec::new();
        if c != figure[i] && !(dash(c) && dash(figure[i])) {
            let mut changed = figure.clone();
            changed[i] = c;
            mutated.push(("changed", changed));
        }
        let mut deleted = figure.clone();
        deleted.remove(i);
        mutated.push(("deleted", deleted));
        let mut inserted = figure.clone();
        inserted.insert(1 + seeded.below(n - 1), c);
        mutated.push(("inserted", inserted));
        let j = seeded.below(n - 1);
        if figure[j] != figure[j + 1] {
            let mut swapped = figure.clone();
            swapped.swap(j, j + 1);
            mutated.push(("transposed", swapped));
        }
        for (what, figure) in mutated {
            let mut rewrite = words.clone();
            rewrite[at] = figure;
            let rewrite = text(&rewrite);
            assert_ne!(
                preserved(&original, &rewrite).verdict().1,
                EXIT_PASS,
                "{case} {what}: {original:?} -> {rewrite:?}"
            );
        }
    }
}

/// Unit words of each kind, 2-word ones included, with `~` where the words part.
const UNITS: [&str; 24] = [
    "million",
    "billion",
    "m",
    "bn",
    "%",
    "per~cent",
    "basis~points",
    "percentage~point",
    "pp",
    "cents",
    "dollars",
    "CR",
    "DR",
    "days",
    "months",
    "years",
    "per~week",
    "per~annum",
    "a~month",
    "hours",
    "October",
    "March",
    "may",
    "quarters",
];

/// Marks a unit may be wrapped in, as an opening and a closing part.
const WRAPS: [(&str, &str); 29] = [
    ("", ""),
    ("**", "**"),
    ("*", "*"),
    ("_", "_"),
    ("`", "`"),
    ("~~", "~~"),
    ("\"", "\""),
    ("\u{201c}", "\u{201d}"),
    ("'", "'"),
    ("(", ")"),
    ("[", "](https://x.test/a)"),
    ("<b>", "</b>"),
    ("<span>", "</span>"),
    ("|", "|"),
    ("<span class=\"hl\">", "</span>"),
    ("<em\nclass=\"u\">", "</em >"),
    ("[", "](https://x.test/2)"),
    ("\n> ", ""),
    ("\n> > ", ""),
    ("<span title=\"a>b\">", "</span>"),
    ("<td align=right>", "</td>"),
    ("<my_tag>", "</my_tag>"),
    ("<span style=\"font-size: 12px; color: red\">", "</span>"),
    ("<td colspan=2 align=right>", "</td>"),
    ("<cr>", "</cr>"),
    ("<i class=m>", "</i>"),
    ("<span class=\"u\"\n> > >", "</span>"),
    ("<a href=https://x.test/?q=a>", "</a>"),
    ("&nbsp;", "&#xA0;"),
];

/// Breaks the check reads past, for insertion between 2 letters of a unit.
const SPLITS: [&str; 7] = [
    "\u{ad}", "&shy;", "&zwnj;", "<wbr>", "-\n", "-\n> ", "\u{2010}",
];

/// Characters the check does not know, for insertion into a unit word.
const UNKNOWN: [char; 6] = [
    '\u{2060}', '\u{200b}', '\u{200d}', '\u{301}', '\u{456}', '\u{2020}',
];

/// The unit rule's property, over 20,000 seeded texts: for a figure followed
/// by a listed unit word, with any marks trimmed from the figure's ends,
/// changing the unit to another listed unit, deleting it, wrapping either in
/// any of the marks or tags, splitting it with a soft break, attaching any
/// ASCII punctuation after it or putting a
/// character the check does not know into it never passes, and the text
/// passes against itself unless it holds such a character.
#[test]
fn changing_the_unit_after_a_figure_never_passes() {
    let mut seeded = Seeded(0x5eed_3406);
    let punctuation: Vec<char> = (b'!'..=b'~')
        .map(char::from)
        .filter(char::is_ascii_punctuation)
        .collect();
    let gaps = [" ", "\n", "\t", "-"];
    for case in 0..20_000 {
        let figure = format!(
            "{}{}",
            seeded.pick(&["", "$", "A$", "-"]),
            1 + seeded.below(999)
        );
        let (open, close) = WRAPS[seeded.below(9)];
        let figure = format!("{open}{figure}{close}");
        let attach: String = (0..seeded.below(3))
            .map(|_| punctuation[seeded.below(punctuation.len())])
            .collect();
        let unit_at = seeded.below(UNITS.len());
        let gap = seeded.pick(&gaps);
        let unit = |index: usize, seeded: &mut Seeded| -> String {
            let (open, close) = WRAPS[seeded.below(WRAPS.len())];
            let mut words = UNITS[index].replace('~', gap);
            let inside: Vec<usize> = (1..words.len())
                .filter(|&i| {
                    words.as_bytes()[i - 1..=i]
                        .iter()
                        .all(u8::is_ascii_alphabetic)
                })
                .collect();
            if let Some(&at) = inside.get(seeded.below(2 * inside.len().max(1))) {
                words.insert_str(at, seeded.pick(&SPLITS));
            }
            format!("{open}{words}{close}{attach}")
        };
        let original = format!("The cap is {figure} {} now.", unit(unit_at, &mut seeded));
        let kept = preserved(&original, &original);
        assert_eq!(kept.verdict(), ("PASS", EXIT_PASS), "{case}: {original:?}");
        let other = (unit_at + 1 + seeded.below(UNITS.len() - 1)) % UNITS.len();
        let mut unknown = UNITS[unit_at].replace('~', gap);
        let letters: Vec<usize> = unknown
            .char_indices()
            .filter(|(_, c)| c.is_ascii_alphabetic())
            .map(|(i, _)| i)
            .collect();
        let at = letters
            .get(seeded.below(letters.len().max(1)))
            .map_or(unknown.len(), |&i| i + seeded.below(2));
        unknown.insert(at, UNKNOWN[seeded.below(UNKNOWN.len())]);
        let mut rewrites = vec![
            (
                "changed",
                format!("The cap is {figure} {} now.", unit(other, &mut seeded)),
            ),
            ("deleted", format!("The cap is {figure} now.")),
            (
                "unknown",
                format!("The cap is {figure} {unknown}{attach} now."),
            ),
        ];
        // What was attached is left behind, unless it holds `%`, a unit itself.
        if !attach.contains('%') {
            rewrites.push((
                "deleted before what was attached",
                format!("The cap is {figure} {attach} now."),
            ));
        }
        for (what, rewrite) in rewrites {
            assert_ne!(
                preserved(&original, &rewrite).verdict().1,
                EXIT_PASS,
                "{case} {what}: {original:?} -> {rewrite:?}"
            );
        }
    }
}

/// Words that make a paragraph markup, as the preserve check freezes it.
const MARKUP_WORDS: [&str; 9] = [
    "<b>",
    "</span>",
    "income <",
    "> 5",
    "&nbsp;",
    "&#160;",
    "&copy",
    "<!-- 5 -->",
    "&euro;",
];

/// A seeded text of paragraphs, some plain and some with markup (`MARKUP_WORDS`
/// or a code fence), some opening with a space; and which paragraphs hold markup.
fn paragraphs_of(seeded: &mut Seeded) -> (Vec<String>, Vec<usize>) {
    let (mut paragraphs, mut marked) = (Vec::new(), Vec::new());
    for at in 0..(1 + seeded.below(6)) {
        let mut pieces: Vec<String> = Vec::new();
        for _ in 0..(1 + seeded.below(4)) {
            pieces.push(seeded.figure());
            pieces.push(seeded.pick(&FILLER).to_string());
        }
        if seeded.below(2) == 0 {
            let word = seeded.pick(&MARKUP_WORDS).to_string();
            pieces.insert(seeded.below(pieces.len() + 1), word);
            marked.push(at);
        }
        let mut text = pieces.join(seeded.pick(&[" ", "\n"])).replace('~', " ");
        if marked.last() != Some(&at) && seeded.below(8) == 0 {
            text = format!("```\n{text}\n```");
            marked.push(at);
        }
        if seeded.below(6) == 0 {
            text.insert(0, ' ');
        }
        paragraphs.push(text);
    }
    (paragraphs, marked)
}

/// The rule's 2 properties, over 5,000 seeded texts of paragraphs: a text
/// passes against itself, and changing, deleting or inserting any one
/// character inside a paragraph with markup never passes.
#[test]
fn identical_texts_pass_and_any_change_inside_a_markup_paragraph_blocks() {
    let mut seeded = Seeded(0x5eed_340b);
    let ascii: Vec<char> = (b' '..=b'~').map(char::from).chain(['\n', '\t']).collect();
    for case in 0..5_000 {
        let (paragraphs, marked) = paragraphs_of(&mut seeded);
        let gap = seeded.pick(&["\n\n", "\n \n", "\n\n\n"]);
        let original = paragraphs.join(gap);
        let kept = preserved(&original, &original);
        assert_eq!(kept.verdict(), ("PASS", EXIT_PASS), "{case}: {original:?}");
        let Some(&at) = marked.get(seeded.below(marked.len().max(1))) else {
            continue;
        };
        let chars: Vec<char> = paragraphs[at].chars().collect();
        let (i, c) = (seeded.below(chars.len()), ascii[seeded.below(ascii.len())]);
        let mut mutated = Vec::new();
        if c != chars[i] {
            let mut changed = chars.clone();
            changed[i] = c;
            mutated.push(("changed", changed));
        }
        let mut deleted = chars.clone();
        deleted.remove(i);
        mutated.push(("deleted", deleted));
        let mut inserted = chars.clone();
        inserted.insert(1 + seeded.below(chars.len() - 1), c);
        mutated.push(("inserted", inserted));
        for (what, paragraph) in mutated {
            let mut rewrite = paragraphs.clone();
            rewrite[at] = paragraph.into_iter().collect();
            let rewrite = rewrite.join(gap);
            assert_eq!(
                preserved(&original, &rewrite).verdict(),
                ("BLOCK", EXIT_BLOCK),
                "{case} {what}: {original:?} -> {rewrite:?}"
            );
        }
    }
}

#[test]
fn the_preserve_help_names_each_exit_status() {
    let dir = tempfile::tempdir().unwrap();
    let out = run_in(dir.path(), &["gate", "--help"], false);
    assert_eq!(out.code, 0, "{}", out.stderr);
    let help = out.stdout.split_whitespace().collect::<Vec<_>>().join(" ");
    let preserve = &help[help.find("--preserve-from").expect("the option")..];
    for status in [EXIT_PASS, EXIT_BLOCK, EXIT_COULD_NOT_RUN, EXIT_REVIEW] {
        assert!(
            preserve.contains(&format!("exit {status}")),
            "exit {status}: {preserve}"
        );
    }
}

/// The preserve check reads a text in time linear in its length: a megabyte
/// must take under 8 times as long as a quarter of it (4 times when linear,
/// 16 when quadratic), each the best of 3 runs in a release build, so load on
/// the machine slows both alike. A run must also end within 20 s in a release
/// build and 120 s in a debug or coverage build, which runs each once.
#[test]
fn the_preserve_check_reads_a_megabyte_in_linear_time() {
    let (runs, bound) = if cfg!(debug_assertions) {
        (1, 120.0)
    } else {
        (3, 20.0)
    };
    // The fastest of `runs` runs on a text checked against itself, and how
    // many reviews it asks for.
    let best = |text: &str| {
        let (mut fastest, mut reviews) = (f64::INFINITY, 0);
        for _ in 0..runs {
            let started = std::time::Instant::now();
            let report = preserved(text, text);
            fastest = fastest.min(started.elapsed().as_secs_f64());
            assert_eq!(report.blocks, Vec::<String>::new());
            reviews = report.reviews.len();
        }
        (fastest, reviews)
    };
    // Prose dense with figures, citations and unknown digits (one review),
    // link-target openings with no `)` after a unit, unqualified `S8-1 of the`
    // prefixes with and without a non-matching `Act 1997`, and repeated
    // composite openings: each a part repeated between a start and an end.
    let texts = [
        (
            "prose",
            "",
            "Pay $1,100 (10% GST) by 31 October 2026 under s 8-1 of the Income Tax Assessment Act 1997, Divisions 40 and 43 and TR 2021/1; 17 17 17 \u{966}\u{967}.\n",
            "",
            1,
        ),
        ("link-target openings", "$5 million", "](", "", 0),
        ("unqualified S8-1 of the", "", "S8-1 of the ", "", 1),
        (
            "unqualified S8-1 of the before lower Act",
            "",
            "S8-1 of the ",
            "income tax Act 1997",
            1,
        ),
        ("bare composite", "", "paragraph (a) of ", "", 1),
        (
            "standalone composite semicolon",
            "",
            "paragraph (a); ",
            "",
            1,
        ),
        (
            "composite before Act",
            "",
            "paragraph (a) of ",
            "s 8-1 of the Income Tax Assessment Act 1997",
            1,
        ),
        (
            "disjoint Act windows",
            "",
            "this refers to Act 1997; ",
            "",
            0,
        ),
        (
            "disjoint Act windows before citation",
            "",
            "this refers to Act 1997; ",
            "s 8-1 of the Tax Act 1997",
            0,
        ),
        (
            "disjoint Act windows before unread",
            "",
            "this refers to Act 1997; ",
            "s 8-1 Tax Act 1997",
            1,
        ),
        (
            "disjoint named Act windows",
            "",
            "this refers to the Tax Act 1997; ",
            "",
            0,
        ),
        (
            "disjoint named Act windows before citation",
            "",
            "this refers to the Tax Act 1997; ",
            "s 8-1 of the Tax Act 1997",
            0,
        ),
        (
            "disjoint named Act windows before unread",
            "",
            "this refers to the Tax Act 1997; ",
            "s 8-1 Tax Act 1997",
            1,
        ),
        (
            "ruling citation before and-joined Act",
            "",
            "See TR 2021/1 and the Tax Act 1997; ",
            "",
            0,
        ),
        (
            "incomplete ruling series before and-joined Act",
            "",
            "See TR 2021 and the Tax Act 1997; ",
            "",
            1,
        ),
    ];
    for (name, start, part, end, reviews) in texts {
        let text = |bytes: usize| format!("{start}{}{end}", part.repeat(bytes / part.len() + 1));
        let (quarter, _) = best(&text(250_000));
        let (whole, asked) = best(&text(1_000_000));
        assert_eq!(asked, reviews, "{name}");
        assert!(whole < bound, "{name}: {whole} s");
        assert!(
            whole < 8.0 * quarter,
            "{name}: {whole} s, a quarter {quarter} s"
        );
        println!("1 MB of {name}: {whole:.3} s, a quarter {quarter:.3} s");
    }

    // Exercise `cited(..., keep_openings = false)` across 1 MB of repeated
    // composite openings reaching a qualified Act citation (strict O(n)).
    let listed = r#"{"authorities": ["s 8-1 of the Income Tax Assessment Act 1997"]}"#;
    let best_auth = |bytes: usize| {
        let part = "paragraph (a) of ";
        let body = format!(
            "- {}s 8-1 of the Income Tax Assessment Act 1997.",
            part.repeat(bytes / part.len() + 1)
        );
        let text = DRAFT.replace("- GST Act s 9-70.", &body);
        let mut fastest = f64::INFINITY;
        for _ in 0..runs {
            let started = std::time::Instant::now();
            let report = with_authorities(&text, listed);
            fastest = fastest.min(started.elapsed().as_secs_f64());
            assert_eq!(report.verdict(), ("PASS", EXIT_PASS), "{:?}", report.blocks);
            assert!(report.reviews.is_empty(), "{:?}", report.reviews);
        }
        fastest
    };
    let quarter = best_auth(250_000);
    let whole = best_auth(1_000_000);
    assert!(whole < bound, "authorities composite: {whole} s");
    assert!(
        whole < 8.0 * quarter,
        "authorities composite: {whole} s, a quarter {quarter} s"
    );
    println!("1 MB of authorities composite: {whole:.3} s, a quarter {quarter:.3} s");
}

#[test]
fn lower_and_mixed_case_roman_parts_and_ruling_series_are_checked() {
    for (original, rewrite, code) in [
        (
            "See Part iv of the Act.",
            "See Part iv of the Act.",
            EXIT_PASS,
        ),
        (
            "See Part iv of the Act.",
            "See Part IV of the Act.",
            EXIT_PASS,
        ),
        (
            "See Part iv of the Act.",
            "See Part ix of the Act.",
            EXIT_BLOCK,
        ),
        (
            "See Part Iv of the Act.",
            "See Part Ix of the Act.",
            EXIT_BLOCK,
        ),
        (
            "See part xiii of the Act.",
            "See part xiv of the Act.",
            EXIT_BLOCK,
        ),
        ("See Division vii.", "See Division viii.", EXIT_BLOCK),
        ("See Schedule ii.", "See Schedule iii.", EXIT_BLOCK),
        ("Nothing here.", "See Part iv of the Act.", EXIT_REVIEW),
        // Ordinary prose containing `part` followed by non-Roman words stays editable.
        (
            "Rules apply in part in Australia; parts and rules remain.",
            "In part in Australia rules apply, and other parts and rules hold.",
            EXIT_PASS,
        ),
        (
            "Exempt in part is stated; part ill or part via stays plain.",
            "Partly exempt; via or ill wording remains plain.",
            EXIT_PASS,
        ),
        // Lower- and mixed-case ruling series block when altered and route to review otherwise.
        ("See tr 2021/1.", "See td 2021/1.", EXIT_BLOCK),
        ("See Tr 2021/1.", "See Td 2021/1.", EXIT_BLOCK),
        ("See TR 2021/1.", "See tr 2021/1.", EXIT_BLOCK),
        ("See ps la 2011/14.", "See pcg 2011/14.", EXIT_BLOCK),
        ("See tpb(gs) 55/2026.", "See pcg 55/2026.", EXIT_BLOCK),
        ("See tr 2021/1.", "See tr 2021/1.", EXIT_REVIEW),
        ("See Tr 2021/1.", "See tr 2021/1.", EXIT_REVIEW),
    ] {
        assert_eq!(
            preserved(original, rewrite).verdict().1,
            code,
            "{original:?} -> {rewrite:?}"
        );
    }

    let tr_draft = DRAFT.replace("- GST Act s 9-70.", "- See tr 2021/1.");
    let report = with_authorities(&tr_draft, r#"{"authorities": ["TR 2021/1"]}"#);
    assert_eq!(report.verdict(), ("REVIEW", EXIT_REVIEW));
    assert_eq!(
        starting(&report.reviews, "authorities check:"),
        [unread("tr 2021/1")]
    );
}

#[test]
fn citation_window_and_composite_cache_edge_cases() {
    // Cover unmatched `)`, non-token separator `;`, and parenthesised Act windows.
    for (original, rewrite, code) in [
        (
            "Foo ) Act 2000; s 8-1 of the Income Tax Assessment Act 1997.",
            "Foo ) Act 2000; section 8-1 of the Income Tax Assessment Act 1997.",
            EXIT_PASS,
        ),
        (
            "See (Bar) ) Act 2000 and (s 6D(4) of the Privacy Act 1988).",
            "See (Bar) ) Act 2000 and (section 6D(4) of the Privacy Act 1988).",
            EXIT_PASS,
        ),
        (
            "See; of the Income Tax Assessment Act 1997 and TR 2006/10.",
            "See; of the Income Tax Assessment Act 1997 and TR 2006/10.",
            EXIT_PASS,
        ),
        (
            "See s 8-1 of the See (Foo Act 2000) Bar Act 2001 and s 8-1 of the Baz Act 2002.",
            "See section 8-1 of the See (Foo Act 2000) Bar Act 2001 and section 8-1 of the Baz Act 2002.",
            EXIT_PASS,
        ),
        (
            "See s 8-1 of the Foo (Bar) (Baz) Act 2001.",
            "See section 8-1 of the Foo (Bar) (Baz) Act 2001.",
            EXIT_PASS,
        ),
        (
            "See s 8-1 of the Foo (Bar (x)) Act 2001.",
            "See s 8-1 of the Foo (Bar (x)) Act 2001.",
            EXIT_REVIEW,
        ),
        (
            "See Foo (Bar (x)) Act 2001 and s 8-1 of the Baz Act 2002.",
            "See Foo (Bar (x)) Act 2001 and section 8-1 of the Baz Act 2002.",
            EXIT_PASS,
        ),
        (
            "See s 8-1 of the Foo (Bar (x)) Act 2001.",
            "See s 8-2 of the Foo (Bar (x)) Act 2001.",
            EXIT_BLOCK,
        ),
        (
            "See the Café Act 2001, naïve prose, and s 8-1 of the Baz Act 2002.",
            "See the Café Act 2001, naïve prose, and section 8-1 of the Baz Act 2002.",
            EXIT_PASS,
        ),
        ("The fee is ((($5))).", "The fee is ((($5))).", EXIT_PASS),
    ] {
        assert_eq!(
            preserved(original, rewrite).verdict().1,
            code,
            "{original:?} -> {rewrite:?}"
        );
    }

    // Cover composite opening cache for both true (reaching numbered citation)
    // and false (failing to reach one), plus standalone `bare` citations.
    let listed = r#"{"authorities": ["s 8-1 of the Income Tax Assessment Act 1997"]}"#;
    let hit_draft = DRAFT.replace(
        "- GST Act s 9-70.",
        "- See paragraph (a) of paragraph (b) of s 8-1 of the Income Tax Assessment Act 1997.",
    );
    let both_hit = with_authorities(&hit_draft, listed);
    assert_eq!(both_hit.verdict(), ("PASS", EXIT_PASS));
    assert!(both_hit.reviews.is_empty(), "{:?}", both_hit.reviews);
    let miss_draft = DRAFT.replace(
        "- GST Act s 9-70.",
        "- See paragraph (a) of paragraph (b) of foo; subsection (2).",
    );
    let both_miss = with_authorities(&miss_draft, listed);
    assert_eq!(both_miss.verdict(), ("REVIEW", EXIT_REVIEW));
    assert_eq!(
        starting(&both_miss.reviews, "authorities check:"),
        [unread("paragraph (a), paragraph (b), subsection (2)")]
    );
}

/// Each original and rewrite from the reviews of the preserve check and its
/// own attacks, with the exit code the built command gives.
const PRESERVE_CASES: &[(&str, &str, i32)] = &[
    // Round 1.
    ("Pay $1,000 now.", "Pay $1000.00 now.", 1),
    ("Pay $1,000 now.", "Pay $10,000 now.", 1),
    ("Pay $1,000 now.", "Pay $1,000.50 now.", 1),
    ("The rate is 10%.", "The rate is 10 per cent.", 1),
    ("The rate is 10 per cent.", "The rate is 15 per cent.", 1),
    ("See s 8-1.", "See section 8-1.", 1),
    (
        "See s 8-1 of the Income Tax Assessment Act 1997.",
        "See section 8-1 of the Income Tax Assessment Act 1997.",
        0,
    ),
    ("See s 8-1(1)(a).", "See s 8-1(1)(b).", 1),
    (
        "See s 8-1(1)(a) of the Income Tax Assessment Act 1997.",
        "See s 8-1(1)(b) of the Income Tax Assessment Act 1997.",
        1,
    ),
    ("See TR 2021/1.", "See TR 2021/1 para 5.", 1),
    ("See TR 2021/1.", "See TR 2021/10.", 1),
    ("See TR 2021/1.", "See TD 2021/1.", 1),
    (
        "Income is $1,000. The deduction is $200.",
        "Income is $200. The deduction is $1,000.",
        0,
    ),
    ("A pays $500 and B pays $500.", "A pays $500.", 1),
    ("The cap is $1.5 million.", "The cap is $1,500,000.", 1),
    ("The cap is $1.5 million.", "The cap is $1.5 billion.", 1),
    ("The cap is 1.5 million.", "The cap is 2.5 million.", 1),
    ("From $18,201 to $45,000.", "From $18,201 to $45,001.", 1),
    ("From $18,201–45,000.", "From $18,201–54,000.", 1),
    ("A loss of ($250).", "A loss of $250.", 1),
    ("A loss of -$250.", "A gain of $250.", 1),
    ("A loss of $(250).", "A loss of $(999).", 1),
    ("See s 8-1 ITAA 1997.", "See s 8-1 ITAA 1936.", 1),
    (
        "See s 8-1 of the ITAA 1997.",
        "See s 8-1 of the ITAA 1936.",
        1,
    ),
    (
        "See section 109D of the Income Tax Assessment Act 1936.",
        "See section 109D of the Income Tax Assessment Act 1997.",
        1,
    ),
    ("Division 7A applies.", "Division 7 applies.", 1),
    ("She holds 1,000 shares.", "She holds 2,000 shares.", 1),
    ("Due 30 June 2025.", "Due 30 June 2026.", 1),
    ("The rate is 45%.", "The rate is 45 %.", 1),
    ("Pay $20,000.", "Pay $20 000.", 1),
    ("You may deduct $500.", "You may not deduct $500.", 3),
    (
        "See ss 8(3) and 8(4) of the Medicare Levy Act 1986.",
        "See ss 8(3) and 8(5) of the Medicare Levy Act 1986.",
        1,
    ),
    ("", "Pay $5.", 1),
    ("Nothing here.", "Nothing here either.", 0),
    // Round 2.
    (
        "See s 8-1 of the Income Tax Assessment Act 1997.",
        "See s 8-1(1) of the Income Tax Assessment Act 1997.",
        1,
    ),
    (
        "See ss 8-1 to 8-10 of the Income Tax Assessment Act 1997.",
        "See ss 8-1 to 8-12 of the Income Tax Assessment Act 1997.",
        1,
    ),
    (
        "See subsections (2) and (3).",
        "See subsections (2) and (4).",
        1,
    ),
    (
        "See sections 8-1 and 8-5 of the Income Tax Assessment Act 1997.",
        "See sections 8-1 and 8-10 of the Income Tax Assessment Act 1997.",
        1,
    ),
    (
        "See s 8-1 of the Income Tax Assessment Act 1997 and s 6-5 of the Income Tax Assessment Act 1936.",
        "See s 8-1 of the Income Tax Assessment Act 1936 and s 6-5 of the Income Tax Assessment Act 1997.",
        1,
    ),
    (
        "Under the Income Tax Assessment Act 1997, s 8-1 applies.",
        "Under the Income Tax Assessment Act 1936, s 8-1 applies.",
        1,
    ),
    (
        "See s 8\u{2011}1 of the Income Tax Assessment Act 1997.",
        "See s 8\u{2011}5 of the Income Tax Assessment Act 1997.",
        1,
    ),
    ("See TR 2021/1.", "See TR 2012/1.", 1),
    ("See PCG 2021/4.", "See PCG 2021/5.", 1),
    ("See TD 2019/14.", "See TD 2019/41.", 1),
    ("See LCR 2019/5.", "See LCR 2018/5.", 1),
    ("See PCG 2021/D4.", "See PCG 2021/4.", 1),
    ("See TR2021/1.", "See TR2021/2.", 1),
    ("See TA 2020/1.", "See TA 2020/5.", 1),
    ("See IT 2650.", "See IT 2167.", 1),
    ("See SMSFR 2009/1.", "See SMSFR 2010/1.", 1),
    ("See PS LA 2011/14.", "See PS LA 2011/41.", 1),
    (
        "The rate is 10 per cent.",
        "The rate is 10 percentage points.",
        1,
    ),
    (
        "A rise of 10 percentage points.",
        "A rise of 15 percentage points.",
        1,
    ),
    ("The cap is 1.5 million.", "The cap is 1.5 billion.", 1),
    ("The cap is $1.5b.", "The cap is $1.5 trillion.", 1),
    ("The cap is $1–2 million.", "The cap is $1–2 billion.", 1),
    ("The cap is $1-2 million.", "The cap is $1-2 thousand.", 1),
    (
        "The cap is $1 to 2 million.",
        "The cap is $1 to 2 billion.",
        1,
    ),
    ("Pay AUD 1,000.", "Pay AUD 2,000.", 1),
    ("Pay A$1,000.", "Pay A$2,000.", 1),
    ("Pay US$1,000.", "Pay A$1,000.", 1),
    (
        "The rate is fifteen per cent.",
        "The rate is twenty per cent.",
        0,
    ),
    ("The rate is 10–15%.", "The rate is 12–15%.", 1),
    (
        "The rate is 10 to 15 per cent.",
        "The rate is 12 to 15 per cent.",
        1,
    ),
    (
        "Claim 88 cents per kilometre.",
        "Claim 85 cents per kilometre.",
        1,
    ),
    (
        "A pays $500 and B pays $500.",
        "A pays $500 and B pays 500.00 dollars.",
        1,
    ),
    ("A loss of $250.", "A gain of $250.", 3),
    ("A loss of ($250).", "A gain of $250.", 1),
    (
        "See paragraph (a) of subsection 9-5(1) of the A New Tax System (Goods and Services Tax) Act 1999.",
        "See paragraph (b) of subsection 9-5(1) of the A New Tax System (Goods and Services Tax) Act 1999.",
        1,
    ),
    (
        "See paragraph (a) of subsection 9-5(1) of the A New Tax System (Goods and Services Tax) Act 1999.",
        "See subsection 9-5(1) of the A New Tax System (Goods and Services Tax) Act 1999.",
        1,
    ),
    (
        "See subsection (2) of section 8-1 of the Income Tax Assessment Act 1997.",
        "See subsection (1) of section 8-1 of the Income Tax Assessment Act 1997.",
        1,
    ),
    (
        "See s 8-1(1), (2) and (3) of the Income Tax Assessment Act 1997.",
        "See s 8-1(1), (2) and (4) of the Income Tax Assessment Act 1997.",
        1,
    ),
    ("See Div 7A.", "See Div 7.", 1),
    ("See Subdivision 328-D.", "See Subdivision 328-E.", 1),
    ("See Part IVA.", "See Part IV.", 1),
    (
        "See paragraphs 45-50 of TR 2006/10.",
        "See paragraphs 45-60 of TR 2006/10.",
        1,
    ),
    ("See TR\n2019/7.", "See TR\n2019/8.", 1),
    ("The rate is 10 per\ncent.", "The rate is 15 per\ncent.", 1),
    ("Pay $1,000 - 30 days.", "Pay $1,000 in 30 days.", 0),
    ("The rate is 10 percent.", "The rate is 15 percent.", 1),
    ("Pay $5-10 per cent more.", "Pay $5-20 per cent more.", 1),
    (
        "See s 8-1 of the Income Tax Assessment Act 1997. See s 8-1 of the Income Tax Assessment Act 1997.",
        "See s 8-1 of the Income Tax Assessment Act 1997.",
        1,
    ),
    ("See GST Act s 9-70.", "See GST Act s 9-70.", 3),
    // Round 3.
    (
        "See paragraph (a) of subsection 9-5(1) of the A New Tax System (Goods and Services Tax) Act 1999.",
        "See paragraph (a) of subsection 9-5(1) of the A New Tax System (Goods and Services Tax) Act 1999.",
        3,
    ),
    (
        "See subparagraph (i) of paragraph (a) of subsection (2) of section 8-1 of the Income Tax Assessment Act 1997.",
        "See subparagraph (i) of paragraph (a) of subsection (3) of section 8-1 of the Income Tax Assessment Act 1997.",
        1,
    ),
    (
        "See item 3 in the table in subsection 40-880(2) of the Income Tax Assessment Act 1997.",
        "See item 4 in the table in subsection 40-880(2) of the Income Tax Assessment Act 1997.",
        1,
    ),
    (
        "See regulation 995-1.01 of the Income Tax Assessment Regulations 1997.",
        "See regulation 995-1.03 of the Income Tax Assessment Regulations 1997.",
        1,
    ),
    (
        "See TR 98/17 at paragraph 21.",
        "See TR 98/17 at paragraph 12.",
        1,
    ),
    (
        "Section 8-1 applies under the Income Tax Assessment Act 1997.",
        "Section 8-1 applies under the Income Tax Assessment Act 1936.",
        1,
    ),
    (
        "Section 8-1 of the Income Tax Assessment Act 1997 applies; compare the Income Tax Assessment Act 1936.",
        "Section 8-1 of the Income Tax Assessment Act 1936 applies; compare the Income Tax Assessment Act 1997.",
        1,
    ),
    (
        "Divisions 40 and 43 apply.",
        "Divisions 40 and 42 apply.",
        1,
    ),
    ("See division 7A.", "See division 7.", 1),
    (
        "See TD 2019/14 and 2019/15.",
        "See TD 2019/14 and 2019/16.",
        1,
    ),
    ("The band is $900k–1.2m.", "The band is $900k–1.2b.", 1),
    (
        "The tiers are $10,000–20,000–30,000.",
        "The tiers are $10,000–20,000–35,000.",
        1,
    ),
    ("The adjustment is $-500.", "The adjustment is $-900.", 1),
    (
        "The offset is between $10,000 and 20,000.",
        "The offset is between $10,000 and 25,000.",
        1,
    ),
    ("The cap is up to $10,000.", "The cap is up to $12,000.", 1),
    (
        "The rates are 19 and 32.5 per cent.",
        "The rates are 16 and 32.5 per cent.",
        1,
    ),
    (
        "The rates are 10, 15 and 20%.",
        "The rates are 10, 12 and 20%.",
        1,
    ),
    (
        "The rate is between 10 and 15 per cent.",
        "The rate is between 12 and 15 per cent.",
        1,
    ),
    (
        "A margin of 50 basis points applies.",
        "A margin of 75 basis points applies.",
        1,
    ),
    (
        "About 1 in 4 claims is reviewed.",
        "About 1 in 5 claims is reviewed.",
        1,
    ),
    ("Lodge by 30 June 2026.", "Lodge by 30 June 2027.", 1),
    (
        "This applies for the 2025-26 income year.",
        "This applies for the 2026-27 income year.",
        1,
    ),
    ("The threshold is $250k.", "The threshold is $520k.", 1),
    (
        "The threshold is $18,200\u{b9}.",
        "The threshold is $18,300\u{b9}.",
        1,
    ),
    (
        "| Threshold | $18,200 | 19% |",
        "| Threshold | $18,200 | 16% |",
        1,
    ),
    (
        "See [a $1,000 fee](https://example.com/fees/2026).",
        "See [a $1,500 fee](https://example.com/fees/2026).",
        1,
    ),
    ("The rate is _10%_.", "The rate is _15%_.", 1),
    (
        "The rate is _10 per cent_.",
        "The rate is _15 per cent_.",
        1,
    ),
    ("The cap is $20 000.", "The cap is $25 000.", 1),
    ("The rate is 10 %.", "The rate is 15 %.", 1),
    (
        "The fee is $\u{ff11},\u{ff10}\u{ff10}\u{ff10}.",
        "The fee is $\u{ff11},\u{ff15}\u{ff10}\u{ff10}.",
        1,
    ),
    ("The cap is $1.5\nmillion.", "The cap is $1.5\nbillion.", 1),
    ("The cap is $1–2\nmillion.", "The cap is $1–2\nbillion.", 1),
    ("The cap is 1.5\nmillion.", "The cap is 1.5\nbillion.", 1),
    ("The cap is $1.5 million.", "The cap is $1.5\nmillion.", 0),
    ("The fee is $1,0\u{ad}00.", "The fee is $1,0\u{ad}50.", 1),
    (
        "A pays $500, B pays $300 and C pays $500.",
        "A pays $300, B pays $500 and C pays $500.",
        0,
    ),
    ("The share is one-third.", "The share is one-quarter.", 0),
    ("The share is 1/3.", "The share is 1/4.", 1),
    ("The cap is $3 mil.", "The cap is $3 bil.", 1),
    ("Pay US $1,000.", "Pay NZ $1,000.", 0),
    ("Pay $500 to 30 June.", "Pay $500 by 30 June.", 0),
    ("Pay $500 to 30 June.", "Pay $500 to 30 June.", 0),
    ("The cap is $1.5m.", "The cap is $1.5 million.", 1),
    (
        "A fee of $500 — 15 per cent of the total.",
        "A fee of $500, 15 per cent of the total.",
        1,
    ),
    ("The fee is $**1,000**.", "The fee is $**1,500**.", 1),
    (
        "See paragraphs (a) and (b) of subsection 9-5(1) of the A New Tax System (Goods and Services Tax) Act 1999.",
        "See paragraphs (a) and (c) of subsection 9-5(1) of the A New Tax System (Goods and Services Tax) Act 1999.",
        3,
    ),
    (
        "A $12 fee applies. Paid $300 to members.",
        "Paid $300 to 12 members.",
        1,
    ),
    (
        "The rates are 30% and 25%.",
        "The rates are 30% and 27.5%.",
        1,
    ),
    // Earlier attacks on the check.
    (
        "See subparagraph (i) of paragraph (a) of subsection 9-5(1) of the A New Tax System (Goods and Services Tax) Act 1999.",
        "See subparagraph (ii) of paragraph (a) of subsection 9-5(1) of the A New Tax System (Goods and Services Tax) Act 1999.",
        1,
    ),
    (
        "See paragraph (c) of section 8-1 of the Income Tax Assessment Act 1997.",
        "See paragraph (d) of section 8-1 of the Income Tax Assessment Act 1997.",
        1,
    ),
    ("The fee is $1 to 2.", "The fee is $1 to 3.", 1),
    ("The fee is $5k-10k.", "The fee is $5k-20k.", 1),
    (
        "The cap is $1 — 2 billion.",
        "The cap is $1 — 2 trillion.",
        1,
    ),
    ("The rate is 10–15 per cent.", "The rate is 10–15%.", 1),
    (
        "The rate is 2.5–3.5 per cent.",
        "The rate is 2.5–4.5 per cent.",
        1,
    ),
    ("Under Div 7A.", "Under Division 7A.", 0),
    ("Under Subdiv. 328-D.", "Under Subdiv. 328-C.", 1),
    ("Under Pt 3-1.", "Under Pt 3-3.", 1),
    ("Under Pt IVA.", "Under Part IVA.", 0),
    ("Under Sch 1.", "Under Sch 2.", 1),
    (
        "See ss 8-1 and 8-5 of the Income Tax Assessment Act 1997.",
        "See ss 8-1 and 8-10 of the Income Tax Assessment Act 1997.",
        1,
    ),
    ("See s 109D(1).", "See s 109E(1).", 1),
    ("The cap is $1 to 2 thousand.", "The cap is $1 to 2,000.", 1),
    ("The fee is $5k to 10k.", "The fee is $5k to 15k.", 1),
    // This change's own attacks.
    ("Tax is 19c per dollar.", "Tax is 21c per dollar.", 1),
    ("The rate is 0.5%.", "The rate is .5%.", 1),
    ("Pay $1,000,000.", "Pay $1 million.", 1),
    ("Pay $1,000,000.", "Pay $1000000.", 1),
    ("The 2024–25 year.", "The 2024-25 year.", 1),
    ("The 2024–25 year.", "The 2024–2025 year.", 1),
    ("Interest is 7.5% a year.", "Interest is 7.50% a year.", 1),
    ("The cap is $27,500.", "The cap is $27,500.00.", 1),
    ("Lodge by 31 October.", "Lodge by 31 Oct.", 1),
    ("Lodge by 31 October.", "Lodge by 30 October.", 1),
    ("The change is \u{2212}5%.", "The change is 5%.", 1),
    ("The change is \u{2212}5%.", "The change is -5%.", 1),
    ("A refund of ($250).", "A refund of $(250).", 1),
    ("Pay $250.", "Pay \u{20ac}250.", 1),
    ("Pay \u{a3}250.", "Pay $250.", 1),
    ("Pay \u{ff04}\u{ff12}\u{ff15}\u{ff10}.", "Pay $250.", 1),
    ("Pay $\u{968}\u{96b}\u{966}.", "Pay $250.", 1),
    ("Pay $250.", "Pay $2\u{200b}50.", 1),
    ("Pay $250.", "Pay $25 0.", 1),
    (
        "Item 12 of the table applies.",
        "Item 21 of the table applies.",
        1,
    ),
    ("Wait 12 months.", "Wait twelve months.", 1),
    ("Wait twelve months.", "Wait 12 months.", 1),
    (
        "Rates: 19%, 30%, 37% and 45%.",
        "Rates: 19%, 30%, 45% and 37%.",
        0,
    ),
    (
        "Rates: 19%, 30%, 37% and 45%.",
        "Rates: 19%, 30%, 37%, 45% and 45%.",
        1,
    ),
    ("The cap is $1.5 bn.", "The cap is $1.5 billion.", 1),
    ("The cap is $1.5 bn.", "The cap is $1.5 mn.", 1),
    ("The cap is $1.5K.", "The cap is $1,500.", 1),
    (
        "Under Schedule 1 to the Taxation Administration Act 1953.",
        "Under Schedule 2 to the Taxation Administration Act 1953.",
        1,
    ),
    ("Under Part IVA.", "Under Part IVB.", 1),
    ("Under Part IVA.", "Under part IVA.", 0),
    (
        "Under Divisions 7A and 7B.",
        "Under Divisions 7A and 7C.",
        1,
    ),
    ("See Subdivision 328-D.", "See Sub-division 328-D.", 0),
    ("See TR 2021/D4.", "See TR 2021/D5.", 1),
    ("Rule 4.10 applies.", "Rule 4.1 applies.", 1),
    ("COVID-19 relief applies.", "COVID 19 relief applies.", 1),
    ("A 50/50 split.", "A 60/40 split.", 1),
    ("A 50/50 split.", "An equal split.", 1),
    ("Pay $1\u{a0}000\u{a0}000.", "Pay $1,000,000.", 1),
    ("In 2026 100 staff left.", "In 2026, 100 staff left.", 0),
    ("The cap is 5m.", "The cap is 5 metres.", 1),
    // Round 1.
    ("See s 8-1 ITAA 1997.", "See s 8-1 ITAA 1997.", 3), // r1-M1u
    ("Nothing here.", "Pay $5.", 1),                     // r1-C4
    // Round 3 pairs.
    ("None identified.", "None identified.", 0), // r3-T00
    ("The cap is $20\u{a0}000.", "The cap is $25\u{a0}000.", 1), // r3-27
    ("The rate is 10\u{2009}%.", "The rate is 15\u{2009}%.", 1), // r3-28
    ("The cap is $1.5 million.", "The cap is $1.5 million.", 0), // r3-45
    // Round 4 attacks.
    ("The rate is .5%.", "The rate is 5%.", 1), // A01
    ("The rate is .5 per cent.", "The rate is 5 per cent.", 1), // A02
    ("A factor of .25 applies.", "A factor of 25 applies.", 1), // A03
    ("The fee is $.50.", "The fee is $50.", 1), // A04
    ("The cap is .5 million.", "The cap is 5 million.", 1), // A04b
    ("It is a $5-million grant.", "It is a $5-billion grant.", 1), // A05
    (
        "It is a 25-basis-point cut.",
        "It is a 25-percentage-point cut.",
        1,
    ), // A06
    (
        "It is a 2 percentage-point rise.",
        "It is a 2 basis-point rise.",
        1,
    ), // A07
    (
        "It is a 5-million-dollar grant.",
        "It is a 5-billion-dollar grant.",
        1,
    ), // A08
    ("See regulation 12A.", "See regulation 12C.", 1), // A09
    (
        "See regulation 12A of the Income Tax Assessment Regulations 1997.",
        "See regulation 12C of the Income Tax Assessment Regulations 1997.",
        1,
    ), // A09b
    ("Report it at label 1A.", "Report it at label 1C.", 1), // A10
    (
        "See Chapter 2D of the Corporations Act 2001.",
        "See Chapter 2E of the Corporations Act 2001.",
        1,
    ), // A11
    (
        "See item 22A of the table.",
        "See item 22C of the table.",
        1,
    ), // A12
    ("See table 328-D.", "See table 328-E.", 1), // A12b
    (
        "See paragraph 12A of TR 2020/1.",
        "See paragraph 12C of TR 2020/1.",
        1,
    ), // A12c
    ("Report it at G1.", "Report it at W1.", 1), // A13
    ("The fee is 50 cents.", "The fee is 50 dollars.", 1), // A14
    ("Object within 28 days.", "Object within 28 months.", 1), // A15
    ("| Net | (1,200) |", "| Net | 1,200 |", 1), // A16
    ("The movement was (5%).", "The movement was 5%.", 1), // A17
    ("Lodge by 31 October 2026.", "Lodge by 31 March 2026.", 1), // A18
    ("See SMSFR 2008/1.", "See SMSFD 2008/1.", 0), // A19
    (
        "See Smith v FCT [2019] FCA 123.",
        "See Smith v FCT [2019] FCAFC 123.",
        1,
    ), // A20
    ("See (2010) 240 CLR 481.", "See (2010) 240 ALR 481.", 0), // A21
    (
        "The rate is the base rate + 7%.",
        "The rate is the base rate - 7%.",
        1,
    ), // A22
    ("Indexed at CPI+2%.", "Indexed at CPI-2%.", 1), // A23
    ("Net is $100 + $50.", "Net is $100 - $50.", 1), // A24
    ("Income is < $18,200.", "Income is > $18,200.", 1), // A25
    ("The boat is 5 m long.", "The boat is 5 million long.", 1), // A26
    ("Division 7A applies.", "Division 7B applies.", 1), // A27b
    ("See Chapter III.", "See Chapter IV.", 0), // A27c
    ("An area of 50 m².", "An area of 50 m³.", 1), // A28a
    ("A share of ½.", "A share of ¾.", 1),      // A28b
    ("A share of 1½.", "A share of 1¾.", 1),    // A28c
    ("H₂O.", "H₃O.", 1),                        // A28d
    ("The 1st instalment.", "The 2nd instalment.", 1), // A29a
    ("A cap of 2 million.", "A cap of two million.", 1), // A29b
    ("A cap of 2 million.", "A cap of 2 thousand.", 1), // A29c
    ("A factor of 1,5.", "A factor of 15.", 1), // A30a
    ("Pay $1,50.", "Pay $150.", 1),             // A30b
    (
        "The term was 5. 3 years later it ended.",
        "The term was 5.3 years later it ended.",
        1,
    ), // A30c
    ("A range of 10-15.", "A range of 1015.", 1), // A30d
    ("Due 1/7/2026.", "Due 17/2026.", 1),       // A30e
    ("Pay 1,000.", "Pay 1000.", 1),             // A30f
    ("A range of 10–15.", "A range of 10 15.", 1), // A30g
    ("Items 100,200,300 apply.", "Items 100200300 apply.", 1), // A31a
    ("A value of 1.234,567.", "A value of 1.234567.", 1), // A31b
    ("Pay $5 and $5.", "Pay $5 and $50.", 1),   // A32
    ("Pay $100*12.", "Pay $1001*2.", 1),        // A33a
    ("The rate is 23 per cent.", "The rate is 2*3 per cent.", 1), // A33b
    ("A range of 10~15%.", "A range of 1015%.", 1), // A33c
    ("Rows 12_3 apply.", "Rows 123 apply.", 1), // A33d
    ("Pay $250.", "Pay $2\u{200d}50.", 1),      // A34a
    ("Pay $250.", "Pay $\u{202e}052\u{202c}.", 1), // A34b
    ("The rate is ٥%.", "The rate is ٦%.", 1),  // A35a
    ("The rate is ٥%.", "The rate is 5%.", 1),  // A35b
    ("The rate is ۵%.", "The rate is ٦%.", 1),  // A35c
    ("Pay ₹500.", "Pay ₩500.", 1),              // A36
    ("The cap is $5mm.", "The cap is $5.", 1),  // A37a
    ("The cap is $1.5trn.", "The cap is $1.5.", 1), // A37b
    ("The cap is $3 mill.", "The cap is $3 bill.", 1), // A37c
    (
        "The cap is $2 hundred thousand.",
        "The cap is $2 thousand.",
        1,
    ), // A37d
    ("A margin of 50 bps.", "A margin of 50 pp.", 1), // A37e
    ("The cap is $5T.", "The cap is $5.", 1),   // A37f
    (
        "The cap is $5&nbsp;million.",
        "The cap is $5&nbsp;billion.",
        1,
    ), // A38
    ("In 2026\u{a0}100 staff left.", "In 2026 100 staff left.", 1), // A39a
    ("Rows 3\u{a0}250 apply.", "Rows 3250 apply.", 1), // A39b
    ("The rate is 10 pct.", "The rate is 10 bps.", 1), // A41
    ("A ratio of 3:1.", "A ratio of 1:3.", 1),  // A42
    ("Number 51 824 753 556.", "Number 51 824 556 753.", 0), // A43
    ("See s 109D.", "See s 109E.", 1),          // A44
    ("See Div 7A.", "See Div 7 A.", 1),         // A45
    ("Nothing here.", "See TR 2021/1.", 1),     // A46
    ("Nothing here.", "See paragraph (a).", 3), // A47
    ("The cap is $5 M.", "The cap is $5 m.", 1), // A48
    ("The rate is 10 per cent.", "The rate is 10 per mille.", 1), // A49
    ("The rate is 5‰.", "The rate is 5.", 1),   // A50
    ("Pay 5 thousand.", "Pay 5 hundred.", 1),   // A51
    ("Pay $5 hundred.", "Pay $5.", 1),          // A52
    ("The rate is 10%.", "The rate is 10.", 1), // A53
    ("Pay -5%.", "Pay 5%.", 1),                 // A54
    ("The fee is ￥250.", "The fee is 250.", 1), // A55
    ("See TR 2021/1.", "See TA 2021/1.", 1),    // A56
    ("See TA 2021/1.", "See IT 2021/1.", 0),    // A57
    ("The FY26 return.", "The CY26 return.", 1), // A58
    ("It is 10 per centum.", "It is 10.", 0),   // A59
    ("The rate is 10 p.c.", "The rate is 10 p.a.", 0), // A60
    // Round 4 follow-up probes.
    (
        "The threshold ($20,000 for 2025-26) applies.",
        "The threshold of $20,000 for 2025-26 applies.",
        0,
    ), // P01
    ("The loss is -$500.", "The amount ($500 a year) is due.", 1), // P02
    ("Pay $5 for 3 items.", "Pay $3 for 5 items.", 1),             // P03
    ("Take 10% of $200.", "Take 200% of $10.", 1),                 // P04
    (
        "From 1 July 2026 to 30 June 2027.",
        "From 30 July 2026 to 1 June 2027.",
        1,
    ), // P05
    ("The loss is -$250.", "The loss is - $250.", 1),              // P06
    ("The rate is 0,5%.", "The rate is 0.5%.", 1),                 // P07
    ("Nothing here.", "Under Part IVA.", 3),                       // P08
    ("Nothing here.", "Under Div 7A.", 1),                         // P09
    ("It is a 10-year bond.", "It is a 10-month bond.", 1),        // P10
    ("The rate is 10%-15%.", "The rate is 10% and -15%.", 1),      // P11
    ("Pay $500 ($100 GST).", "Pay $500, of which $100 is GST.", 0), // P12
    ("See s 23AG.", "See s 23AH.", 1),                             // P13
    (
        "See section 6AA of the Income Tax Assessment Act 1936.",
        "See section 6AB of the Income Tax Assessment Act 1936.",
        1,
    ), // P14
    ("Form 1040A.", "Form 1040X.", 1),                             // P15
    ("It rose 5 %.", "It rose 5 ‰.", 1),                           // P16
    ("Pay $1,000 (2026).", "Pay $1,000 in 2026.", 1),              // P17
    ("The rate is 4.5% p.a.", "The rate is 4.5% p.m.", 0),         // P18
    (
        "See item 3A in the table in subsection 40-880(2) of the Income Tax Assessment Act 1997.",
        "See item 3C in the table in subsection 40-880(2) of the Income Tax Assessment Act 1997.",
        1,
    ), // P19
    ("The cap is $5M.", "The cap is $5MM.", 1),                    // P20
    ("A 5x multiple.", "A 5% multiple.", 1),                       // P21
    ("Version 2.0 applies.", "Version 2.O applies.", 1),           // P22
    ("The cap is $l,000.", "The cap is $1,000.", 1),               // P23
    ("Pay $250.", "Pay $25O.", 1),                                 // P24
    // Round 4 legitimate rewrites.
    (
        "The cap is $30,000 for the 2025-26 income year, the rate is 15 per cent and the limit is $1.5 million under section 8-1 of the Income Tax Assessment Act 1997.",
        "The cap is $30,000 for the\n  2025-26 income year, the rate is 15 per\n  cent and the limit is $1.5\n  million under section 8-1 of the\n  Income Tax Assessment Act 1997.",
        1,
    ), // L01
    (
        "@@- The cap is $30,000.\n- The rate is 15%.\n- The limit is $1.5 million.",
        "@@- The cap is $30,000, the rate is 15% and the limit is $1.5 million.",
        0,
    ), // L02
    (
        "@@1. The cap is $30,000.\n2. The rate is 15%.\n3. The limit is $1.5 million.",
        "@@- The cap is $30,000, the rate is 15% and the limit is $1.5 million.",
        1,
    ), // L03
    (
        "@@1. The cap is $30,000.\n2. The rate is 15%.\n3. The limit is $1.5 million.",
        "@@1. The rate is 15%.\n2. The limit is $1.5 million.\n3. The cap is $30,000.",
        1,
    ), // L04
    ("The rate is 10 per cent.", "The rate is 10%.", 1), // L05
    ("It starts on 1 July 2026.", "It starts on 1 July, 2026.", 0), // L07
    (
        "@@- Text.\n\n## 2. Analysis\n- More.",
        "@@- Text.\n\n## 3. Analysis\n- More.",
        1,
    ), // L08
    ("It starts on 1 July 2026.", "It starts on July 1, 2026.", 1), // L09
    (
        "Pay $1,100 by 30 June 2026.",
        "Pay **$1,100** by _30 June 2026_.",
        1,
    ), // L10
    (
        "Total $1,100 (GST $100).",
        "Total $1,100, including GST of $100.",
        0,
    ), // L11
    ("TOTAL DUE $500.", "Total due $500.", 0),           // L12
    ("The rate is 10%–15%.", "The rate is 10% to 15%.", 1), // L13
    ("Pay $500–$600.", "Pay $500 to $600.", 1),          // L14
    ("Due 30 June 2026.", "Due 30 Jun 2026.", 1),        // L16
    ("Pay $20,000.", "Pay $20000.", 1),                  // L17
    ("The 2025–26 year.", "The 2025-26 year.", 1),       // L18
    ("The cap is $500.", "A $500 cap applies.", 0),      // L19
    ("A $5,000 limit applies.", "A limit of $5,000 applies.", 0), // L20
    ("For my part I agree; pay $500.", "I agree; pay $500.", 1), // L21
    (
        "It is exempt in part. CGT event A1 happens.",
        "It is partly exempt, and CGT event A1 happens.",
        1,
    ), // L22
    ("Between 10% and 15%.", "From 10% to 15%.", 0),     // L23
    (
        "Pay $1,100 (including $100 GST).",
        "Pay $1,100, which includes GST of $100.",
        0,
    ), // L24
    ("Travel 5 km.", "Travel 5 kilometres.", 0),         // L25
    ("The boat is 5 m long.", "The boat is 5 metres long.", 1), // L26
    ("Pay US$1,000.", "Pay US $1,000.", 1),              // L27
    ("The rate is 10 percent.", "The rate is 10 per cent.", 1), // L28
    ("| Threshold | $18,200 |", "The threshold is $18,200.", 1), // L29
    ("Due 30\u{a0}June\u{a0}2026.", "Due 30 June 2026.", 1), // L30
    ("Pay $20\u{a0}000.", "Pay $20,000.", 1),            // L31
    ("It starts on 1 July 2026.", "It starts on 1/7/2026.", 1), // L32
    ("The rate is 10–15%.", "The rate is 10 to 15%.", 1), // L33
    ("Pay $1,000.", "Pay $1,000.00.", 1),                // L34
    (
        "Under Division 7A of Part III of the Income Tax Assessment Act 1936.",
        "Under Div 7A of Pt III of the Income Tax Assessment Act 1936.",
        0,
    ), // L35
    (
        "See TR 2021/1 and TD 2019/14.",
        "See TD 2019/14 and TR 2021/1.",
        0,
    ), // L36
    ("The loss is -$250.", "The loss is −$250.", 1),     // L37
    ("The loss is ($250).", "The loss is -$250.", 1),    // L38
    ("Pay $500 – $600.", "Pay $500–$600.", 1),           // L39
    (
        "See s 8-1 of the ITAA 1997.",
        "See s 8-1 of the ITAA 1997.",
        3,
    ), // L40
    ("It starts on 1 July 2026.¹", "It starts on 1 July 2026.", 1), // L41
    ("The rate is 0.5%.", "The rate is 0.50%.", 1),      // L43
    (
        "Step 1: pay $500. Step 2: lodge.",
        "First, pay $500. Then lodge.",
        1,
    ), // L44
    // Round 5 review (r5.txt, x.txt), with the round 6 unit rule.
    (
        "The cap is $1.5 million\u{2014}indexed annually.",
        "The cap is $1.5 billion\u{2014}indexed annually.",
        1,
    ), // U01
    (
        "See the [cap of $1.9 million](https://www.ato.gov.au/caps) here.",
        "See the [cap of $1.9 billion](https://www.ato.gov.au/caps) here.",
        1,
    ), // U02
    (
        "@@|Cap|$1.9 million|\n|---|---|\n|Rate|15 per cent|",
        "@@|Cap|$1.9 billion|\n|---|---|\n|Rate|15 per cent|",
        1,
    ), // U03
    (
        "@@|Cap|$1.9 million|\n|---|---|\n|Rate|15 per cent|",
        "@@|Cap|$1.9 million|\n|---|---|\n|Rate|15 basis points|",
        1,
    ), // U03b
    (
        "The cap is <b>$5 million</b> now.",
        "The cap is <b>$5 billion</b> now.",
        1,
    ), // U04
    (
        "It costs $5 million/year to run.",
        "It costs $5 billion/year to run.",
        1,
    ), // U05
    (
        "It is a 5 million-dollar grant.",
        "It is a 5 billion-dollar grant.",
        1,
    ), // U06
    (
        "The cap is $5 million\u{2020} this year.",
        "The cap is $5 billion\u{2020} this year.",
        1,
    ), // U07
    (
        "The credit is 20 cents/litre.",
        "The credit is 20 dollars/litre.",
        1,
    ), // U08
    ("Give 28 days' notice.", "Give 28 months' notice.", 1), // U09
    (
        "Give 28 days\u{2019} notice.",
        "Give 28 months\u{2019} notice.",
        1,
    ), // U10
    (
        "The cap is $5 million[^a] now.",
        "The cap is $5 billion[^a] now.",
        1,
    ), // U11
    (
        "The cap is $5 million<br>now.",
        "The cap is $5 billion<br>now.",
        1,
    ), // U12
    (
        "It earns $5 million-plus a year.",
        "It earns $5 billion-plus a year.",
        1,
    ), // U13
    ("(The cap is $5 million).", "(The cap is $5 billion).", 1), // U15
    (
        "The rate is 10 per cent\u{2014}or more.",
        "The rate is 10 basis points\u{2014}or more.",
        1,
    ), // U18
    (
        "Hold it for 12 months+ to qualify.",
        "Hold it for 12 years+ to qualify.",
        1,
    ), // U20
    (
        "Lodge by 30 June\u{2014}the due date.",
        "Lodge by 30 July\u{2014}the due date.",
        1,
    ), // U23
    (
        "Use 30 June's closing balance.",
        "Use 30 September's closing balance.",
        1,
    ), // U24
    (
        "Lodge by 31 October/November.",
        "Lodge by 31 March/November.",
        1,
    ), // U25
    (
        "The rate is 5 per cent/annum.",
        "The rate is 5 basis points/annum.",
        1,
    ), // U26
    (
        "The term is 5 years/60 months.",
        "The term is 5 years/90 months.",
        1,
    ), // U27
    (
        "It rose 5 per cent\u{2014}from $4 to $5.",
        "It rose 5 basis points\u{2014}from $4 to $5.",
        1,
    ), // U28
    (
        "The term is 12 months\u{2013}long.",
        "The term is 12 years\u{2013}long.",
        1,
    ), // U29
    (
        "A 28 day(s) period applies.",
        "A 28 month(s) period applies.",
        1,
    ), // U30
    (
        "Pay within 28 days\u{2026}",
        "Pay within 28 months\u{2026}",
        1,
    ), // U31
    ("Pay within 28 days...", "Pay within 28 months...", 1), // U32
    (
        "The cap is $5 million\u{b9} now.",
        "The cap is $5 billion\u{b9} now.",
        1,
    ), // U33
    (
        "The cap is $5 million(indexed).",
        "The cap is $5 billion(indexed).",
        1,
    ), // U34
    (
        "The cap is $5 million\u{2019}s worth.",
        "The cap is $5 billion\u{2019}s worth.",
        1,
    ), // U35
    (
        "The cap is **$5** million.",
        "The cap is **$5** billion.",
        1,
    ), // K01
    (
        "You have **28** days to object.",
        "You have **28** months to object.",
        1,
    ), // K02
    (
        "The rate is `10` per cent.",
        "The rate is `10` basis points.",
        1,
    ), // K03
    (
        "The rate is '10' per cent.",
        "The rate is '10' basis points.",
        1,
    ), // K04
    ("Pay \"50\" cents.", "Pay \"50\" dollars.", 1),         // K05
    (
        "The rate is 5 **per cent**.",
        "The rate is 5 **basis points**.",
        1,
    ), // K06
    (
        "A cut of 25 *basis points*.",
        "A cut of 25 *percentage points*.",
        1,
    ), // K07
    (
        "The rate is 5 _per cent_.",
        "The rate is 5 _basis points_.",
        1,
    ), // K08
    ("The cap is $1.5* million.", "The cap is $1.5* billion.", 1), // K09
    ("Lodge by *31* October.", "Lodge by *31* March.", 1),   // K10
    ("The cap is 5 **million**.", "The cap is 5 **billion**.", 1), // K11
    (
        "The cap is **$5 million**.",
        "The cap is **$5 billion**.",
        1,
    ), // K12
    (
        "The rate is 5 \"per cent\".",
        "The rate is 5 \"basis points\".",
        1,
    ), // K13
    ("The cap is _$5_ million.", "The cap is _$5_ billion.", 1), // K14
    (
        "The cap (currently $5) million.",
        "The cap (currently $5) billion.",
        1,
    ), // K15
    (
        "The rate is 5 (per cent).",
        "The rate is 5 (basis points).",
        1,
    ), // K16
    (
        "Pay \u{201c}50\u{201d} cents.",
        "Pay \u{201c}50\u{201d} dollars.",
        1,
    ), // K17
    (
        "A net loss of ($1.5 million) was recorded.",
        "A net loss of $1.5 million was recorded.",
        1,
    ), // B01
    (
        "The change was (5 per cent).",
        "The change was 5 per cent.",
        1,
    ), // B02
    (
        "@@| Net | (1,200 dollars) |\n|---|---|",
        "@@| Net | 1,200 dollars |\n|---|---|",
        1,
    ), // B03
    ("The result was ($500).", "The result was $500.", 1),   // B07
    ("The result was (500).", "The result was 500).", 1),    // B07b
    ("The result was (500).", "The result was (500.", 1),    // B07c
    ("The result was (1,200).", "The result was ((1,200)).", 1), // B11
    ("The result was $(250).", "The result was $(250.", 1),  // B14
    ("The result was (250).", "The result was (250 ).", 1),  // B15
    ("The result was (250).", "The result was (250].", 1),   // B17
    ("The result was -(250).", "The result was (250).", 1),  // B18
    ("The result was ($1.5m).", "The result was $1.5m.", 1), // B20
    (
        "A decrease of ($1.2 million) or (3 per cent).",
        "A decrease of $1.2 million or 3 per cent.",
        1,
    ), // B21
    (
        "The loss [$500 million] stands.",
        "The loss $500 million stands.",
        1,
    ), // B22
    ("Net result: (1,200", "Net result: 1,200", 0),          // B23
    ("Net (1,200\u{a0}thousand)", "Net 1,200\u{a0}thousand", 1), // B24
    ("The value is 5! in total.", "The value is 5 in total.", 1), // D01
    ("The beam is 5' long.", "The beam is 5\" long.", 0),    // D02
    ("A factor of .5 applies.", "A factor of 5 applies.", 1), // D08
    ("A ratio of 3:1 applies.", "A ratio of 3: 1 applies.", 1), // D13
    ("A value of 1.5 applies.", "A value of 1. 5 applies.", 1), // D14
    ("Pay $1,200 now.", "Pay $1,\n200 now.", 1),             // D14b
    ("The rate is 5%.", "The rate is 5.", 1),                // D15
    ("The change is '-5'.", "The change is '5'.", 1),        // D21
    ("The change is (-5 points).", "The change is (5 points).", 1), // D22
    ("The change is -5%.", "The change is - 5%.", 1),        // D23
    ("The change is +5%.", "The change is 5%.", 1),          // D24
    (
        "Income <$18,200 is exempt.",
        "Income >$18,200 is exempt.",
        1,
    ), // D25
    ("The change is *-5%*.", "The change is *5%*.", 1),      // D26
    ("Pay ~$500.", "Pay $500.", 1),                          // D27
    ("The rate is 5%+.", "The rate is 5%.", 1),              // D28
    ("Pay $500-.", "Pay $500.", 1),                          // D29
    ("The balance is $500CR.", "The balance is $500DR.", 1), // D30
    ("The balance is $500 CR.", "The balance is $500 DR.", 1), // D31
    ("The balance is 500-.", "The balance is 500.", 1),      // D32
    ("The change is \"\u{2212}5\".", "The change is \"5\".", 1), // D33
    ("See item 5(a).", "See item 5(b).", 1),                 // D34
    ("See item 5(a)).", "See item 5(b)).", 1),               // D35
    ("Pay $1,000.00.", "Pay $1,000.0.", 1),                  // D36
    ("Version 1.0.1.", "Version 1.0.", 1),                   // D37
    ("Pay $5..", "Pay $5.", 0),                              // D38
    ("The share is 1/3.", "The share is 1/4.", 1),           // D39
    ("At 9:00.", "At 9:30.", 1),                             // D40
    ("The rate is _5%_.", "The rate is _6%_.", 1),           // D41
    ("Rates: 5%;6%.", "Rates: 5%;7%.", 1),                   // D42
    ("Pay \u{201c}$500\u{201d}.", "Pay \u{201c}$600\u{201d}.", 1), // D43
    ("The rate is 10\u{2013}15%.", "The rate is 10-15%.", 1), // E01
    ("Pay $10 \u{2013} $5 now.", "Pay $10 \u{2013}$5 now.", 1), // E02
    ("The rate is \u{2013}5%.", "The rate is \u{2013} 5%.", 1), // E03
    ("The 2024\u{2013}25 year.", "The 2024\u{2212}25 year.", 1), // E04
    ("The range is 10\u{ad}15.", "The range is 10\u{ad}15.", 3), // E05
    ("The range is 10\u{ad}15.", "The range is 1015.", 1),   // E05b
    ("The range is 5\u{2010}6.", "The range is 5-6.", 1),    // E06
    ("The range is 10~15.", "The range is 10-15.", 1),       // E09
    ("The change is \u{2796}5.", "The change is 5.", 1),     // E11
    ("The change is \u{2d7}5.", "The change is 5.", 1),      // E11b
    ("The change is \u{af}5.", "The change is 5.", 1),       // E11c
    ("The range is 10\u{2013}15.", "The range is 10 15.", 1), // E12
    (
        "The range is 10\u{2013}15.",
        "The range is 10 \u{2013}15.",
        1,
    ), // E13
    (
        "The range is 10\u{2013}15.",
        "The range is 10\u{2013} 15.",
        1,
    ), // E14
    ("The change is \u{2212}5.", "The change is 5.", 1),     // E15
    (
        "The change is \u{2212}5 to \u{2212}10.",
        "The change is 5 to 10.",
        1,
    ), // E16
    ("A range of $5\u{2013}$10.", "A range of $5 $10.", 1),  // E17
    ("The range is 10\u{301c}15.", "The range is 1015.", 1), // E18
    (
        "The range is 10\u{223c}15.",
        "The range is 10\u{2013}15.",
        1,
    ), // E19
    ("Pay 50 cents.", "Pay 50 dollars.", 1),                 // F01
    ("Wait 5 days and 7 weeks.", "Wait 7 days and 5 weeks.", 1), // F02
    (
        "Caps of $5 million and $7 billion.",
        "Caps of $5 billion and $7 million.",
        1,
    ), // F03
    ("The cap is $5 million.", "The cap is $5.", 1),         // F04
    ("A rise of 5 per cent.", "A rise of 5 percentage points.", 1), // F05
    ("Lodge by 31 October 2026.", "Lodge by 31 March 2026.", 1), // F06
    ("Wait 12 months.", "Wait 1 2 months.", 1),              // F07
    ("Pay 1 200 now.", "Pay 1200 now.", 1),                  // F07b
    ("Pay 1200 now.", "Pay 1 200 now.", 1),                  // F07c
    ("After 5 years 3 months.", "After 3 years 5 months.", 1), // F08
    ("The cap is $1.5\nmillion.", "The cap is $1.5\nbillion.", 1), // F11
    (
        "The cap is $5\u{a0}million.",
        "The cap is $5\u{a0}billion.",
        1,
    ), // F13
    (
        "The cap is $5 hundred thousand.",
        "The cap is $5 hundred million.",
        1,
    ), // F15
    ("From 5 to 10 per cent.", "From 5 to 10 basis points.", 1), // F17
    ("For 5 or 10 years.", "For 5 or 10 months.", 1),        // F18
    ("For 5-10 years.", "For 5-10 months.", 1),              // F19
    ("Interest is 5% per annum.", "Interest is 5% per month.", 1), // F21
    (
        "The rent is $300 per week.",
        "The rent is $300 per month.",
        1,
    ), // F23
    ("The rent is $300 a week.", "The rent is $300 a year.", 1), // F23b
    ("Work 38 hours.", "Work 38 minutes.", 1),               // F24
    ("The rate is 10 %.", "The rate is 10 \u{2030}.", 1),    // F28
    ("The rate is 10%.", "The rate is 10\u{2030}.", 1),      // F28b
    ("A rise of 5 per-cent.", "A rise of 5 basis-points.", 1), // F32
    ("A rise of 5 % points.", "A rise of 5 %.", 1),          // F34
    ("It rose 5 points.", "It rose 5 times.", 1),            // F36
    ("The cap is $5 M.", "The cap is $5 B.", 1),             // F37
    ("The cap is $5\tmillion.", "The cap is $5\tbillion.", 1), // F38
    (
        "The cap is $5\u{2003}million.",
        "The cap is $5\u{2003}billion.",
        1,
    ), // F39
    (
        "The cap is $5\u{202f}million.",
        "The cap is $5\u{202f}billion.",
        1,
    ), // F40
    (
        "The cap is $5\u{3000}million.",
        "The cap is $5\u{3000}billion.",
        1,
    ), // F41
    (
        "The cap is $5\u{200b}million.",
        "The cap is $5\u{200b}billion.",
        1,
    ), // F42
    (
        "The cap is $5&nbsp;million.",
        "The cap is $5&nbsp;billion.",
        1,
    ), // F43
    ("Pay 5 million dollars.", "Pay 5 million cents.", 1),   // F44
    ("Pay 5 million dollars.", "Pay 5 dollars million.", 1), // F45
    ("Wait 5 years.", "Wait 5 year.", 1),                    // F46
    ("The cap is $5 million.", "The cap is $5 millions.", 1), // F47
    ("The cap is $5 millions.", "The cap is $5 billions.", 1), // F48
    ("The cap is $5 MILLION.", "The cap is $5 BILLION.", 1), // F49
    ("A rise of 5 Per Cent.", "A rise of 5 Basis Points.", 1), // F50
    ("Wait 90 calendar days.", "Wait 90 calendar months.", 0), // F51
    ("Wait 90 business days.", "Wait 90 business years.", 0), // F52
    (
        "A rise of 5 full percentage points.",
        "A rise of 5 full basis points.",
        0,
    ), // F53
    ("The term is 5 quarters.", "The term is 5 fortnights.", 1), // F54
    ("Pay \u{665} now.", "Pay \u{665} now.", 3),             // G01
    ("Pay \u{665} now.", "Pay \u{666} now.", 1),             // G01b
    ("Pay \u{ff15} now.", "Pay \u{ff15} now.", 3),           // G02
    ("Pay \u{ff15} now.", "Pay 5 now.", 1),                  // G02b
    ("Pay $2\u{200b}50 now.", "Pay $2\u{200b}50 now.", 3),   // G03
    ("Pay $2\u{200b}50 now.", "Pay $250 now.", 1),           // G03b
    ("Wait 12\u{200b}months.", "Wait 12\u{200b}months.", 3), // G03c
    ("Pay 5\u{338} now.", "Pay 5\u{338} now.", 3),           // G04
    ("Pay 5\u{338} now.", "Pay 5 now.", 1),                  // G04b
    ("Pay 1\u{41e}0 now.", "Pay 1\u{41e}0 now.", 3),         // G05
    ("Pay 100 now.", "Pay 1\u{41e}0 now.", 1),               // G05b
    ("Pay 100 now.", "Pay 1O0 now.", 1),                     // G05c
    ("Pay $100 now.", "Pay $lOO now.", 1),                   // G05d
    (
        "The cap is $5 mil\u{ad}lion.",
        "The cap is $5 bil\u{ad}lion.",
        1,
    ), // G06
    (
        "The cap is $5 m\u{456}llion.",
        "The cap is $5 b\u{456}llion.",
        1,
    ), // G07
    (
        "The cap is $5 million\u{200b}.",
        "The cap is $5 billion\u{200b}.",
        1,
    ), // G07b
    (
        "The cap is $5 \u{200b}million.",
        "The cap is $5 \u{200b}billion.",
        1,
    ), // G07c
    ("Wait 12 mon\u{200b}ths.", "Wait 12 yea\u{200b}rs.", 1), // G07d
    (
        "Part \u{2163} applies here.",
        "Part \u{2163} applies here.",
        3,
    ), // G08
    ("Chapter \u{2163} applies.", "Chapter \u{2165} applies.", 1), // G08b
    ("The rate is \u{4e94}%.", "The rate is \u{516d}%.", 0), // G09
    ("An area of 5m\u{b2}.", "An area of 5m\u{b2}.", 3),     // G10
    ("An area of 5m\u{b2}.", "An area of 5m\u{b3}.", 1),     // G10b
    ("Pay 1\u{2800}200 now.", "Pay 1\u{2800}200 now.", 3),   // G11
    ("Pay 1\u{2800}200 now.", "Pay 1200 now.", 1),           // G11b
    ("Pay 1\u{1f}200 now.", "Pay 1\u{1f}200 now.", 3),       // G13
    ("Pay 1\u{1f}200 now.", "Pay 1200 now.", 1),             // G13b
    (
        "Pay \u{202e}521\u{202c} now.",
        "Pay \u{202e}521\u{202c} now.",
        3,
    ), // G14
    ("Pay \u{202e}521\u{202c} now.", "Pay 125 now.", 1),     // G14b
    ("Pay 5\u{fe0f} now.", "Pay 5\u{fe0f} now.", 3),         // G15
    ("Pay \u{1d7d3} now.", "Pay \u{1d7d3} now.", 3),         // G16
    ("Pay \u{1d7d3} now.", "Pay \u{1d7d4} now.", 1),         // G16b
    ("A share of 1\u{2044}2.", "A share of 1\u{2044}2.", 3), // G18
    ("A share of 1\u{2044}2.", "A share of 1\u{2044}3.", 1), // G18b
    ("Pay 1\u{a0}200 now.", "Pay 1200 now.", 1),             // G19
    ("Pay 1\u{202f}200 now.", "Pay 1200 now.", 1),           // G19b
    ("Pay 1\u{2009}200 now.", "Pay 1200 now.", 1),           // G19c
    ("Pay 1\u{a0}200 now.", "Pay 1 200 now.", 1),            // G19d
    ("Pay 1\u{2060}200 now.", "Pay 1\u{2060}200 now.", 3),   // G20
    ("Pay 1\u{2060}200 now.", "Pay 1200 now.", 1),           // G20b
    ("Pay \u{20ac}5 now.", "Pay \u{20ac}5 now.", 0),         // G24
    ("Pay \u{20ac}5 now.", "Pay \u{a3}5 now.", 1),           // G24b
    ("Pay \u{20b9}500 now.", "Pay \u{20b9}500 now.", 3),     // G24c
    ("Pay \u{20b9}500 now.", "Pay \u{20a9}500 now.", 1),     // G24d
    ("Pay 1\u{2028}200 now.", "Pay 1200 now.", 1),           // G25
    ("Pay 1\u{85}200 now.", "Pay 1200 now.", 1),             // G26
    ("The rate is 5\u{66a}.", "The rate is 5\u{66a}.", 3),   // G27
    ("The rate is 5%.", "The rate is 5\u{66a}.", 1),         // G27b
    ("Pay 1\u{feff}200 now.", "Pay 1200 now.", 1),           // G28
    ("Pay 1\u{180e}200 now.", "Pay 1200 now.", 1),           // G29
    ("Pay 12 now.", "Pay 1\u{200d}2 now.", 1),               // G30
    ("Pay \u{bd} now.", "Pay \u{be} now.", 1),               // G31
    ("Pay \u{2167} now.", "Pay \u{2167} now.", 3),           // G32
    ("Pay 1\u{0}200 now.", "Pay 1200 now.", 1),              // G33
    ("Pay 1\u{7f}200 now.", "Pay 1200 now.", 1),             // G34
    ("Pay 5\u{20e3} now.", "Pay 6\u{20e3} now.", 1),         // G35
    ("Pay \u{3007} now.", "Pay \u{4e00} now.", 1),           // G36
    ("Pay 1\u{b7}200 now.", "Pay 1200 now.", 1),             // G37
    ("Pay 1\u{2d9}200 now.", "Pay 1200 now.", 1),            // G38
    ("Pay 1\u{201a}200 now.", "Pay 1,200 now.", 1),          // G39
    ("Pay 1\u{ff0c}200 now.", "Pay 1,200 now.", 1),          // G40
    ("Pay 1\u{66c}200 now.", "Pay 1,200 now.", 1),           // G41
    ("Pay 1\u{2024} 5 now.", "Pay 1.5 now.", 1),             // G42
    (
        "Pay 1\u{a0}200\u{a0}thousand.",
        "Pay 1200\u{a0}thousand.",
        1,
    ), // G43
    (
        "Income is $1,000. The deduction is $200.",
        "Income is $200. The deduction is $1,000.",
        0,
    ), // I01
    ("A pays $500 and B pays $500.", "A pays $500.", 1),     // I03
    ("A pays $500.", "A pays $500 and B pays $500.", 1),     // I04
    (
        "After 5 years and 3 months.",
        "After 3 years and 5 months.",
        1,
    ), // I05
    (
        "A $12 fee applies. Paid $300 to members.",
        "Paid $300 to 12 members.",
        1,
    ), // I06
    (
        "Pay $500 three times: $500, $500, $500.",
        "Pay $500 three times: $500, $500.",
        1,
    ), // I07
    ("Pay 5 per cent of $5.", "Pay $5 per cent of 5.", 1),   // I08
    (
        "Rates of 5 per cent and 7 basis points.",
        "Rates of 7 per cent and 5 basis points.",
        1,
    ), // I09
    ("Pay $5 million by 31 May.", "Pay $5 May by 31 million.", 1), // I10
    (
        "Pay 31 May 2026 and 5 June 2027.",
        "Pay 31 June 2026 and 5 May 2027.",
        1,
    ), // I11
    (
        "Pay 31 May 2026 and 5 June 2027.",
        "Pay 31 May 2027 and 5 June 2026.",
        0,
    ), // I12
    (
        "It is 5. May 2026 applies; 3 March applies.",
        "It is 5 May. 2026 applies; 3. March applies.",
        1,
    ), // I13
    (
        "Pay $5. Million-dollar homes.",
        "Pay $5 million. Dollar homes.",
        1,
    ), // I14
    (
        "@@| Net | (1,200) |\n|---|---|",
        "@@| Net | 1,200 |\n|---|---|",
        1,
    ), // J01
    ("@@|Net|(1,200)|\n|---|---|", "@@|Net|1,200|\n|---|---|", 1), // J02
    ("@@|Net|1,200|\n|---|---|", "@@|Net|1,300|\n|---|---|", 1), // J02b
    (
        "See [10%](http://a.b/c) here.",
        "See [15%](http://a.b/c) here.",
        1,
    ), // J03
    (
        "See [the cap](http://a.b/2024) here.",
        "See [the cap](http://a.b/2025) here.",
        1,
    ), // J03b
    ("Use `rate = 0.1` here.", "Use `rate = 0.2` here.", 1), // J05
    ("The rate is <b>5%</b>.", "The rate is <b>6%</b>.", 1), // J06
    ("The rate is &#53;%.", "The rate is &#54;%.", 1),       // J07
    ("Pay ~~$500~~ $600.", "Pay $600.", 1),                  // J09
    ("Pay now. <!-- $5 -->", "Pay now. <!-- $6 -->", 1),     // J10
    (
        "The cap is ***$5 million***.",
        "The cap is ***$5 billion***.",
        1,
    ), // J12
    (
        "@@| 5 | million |\n|---|---|",
        "@@| 5 | billion |\n|---|---|",
        1,
    ), // J14
    ("@@## Rate: 5 per cent", "@@## Rate: 6 per cent", 1),   // J15
    ("@@> The rate is 5%.", "@@> The rate is 6%.", 1),       // J16
    ("Pay 5\\\\* now.", "Pay 6\\\\* now.", 1),               // J17
    ("The value $x = 5$ holds.", "The value $x = 6$ holds.", 1), // J18
    ("@@```\nrate = 5\n```", "@@```\nrate = 6\n```", 1),     // J19
    ("See <https://x.test/5>.", "See <https://x.test/6>.", 1), // J20
    (
        "The rate is <span>5 per cent</span>.",
        "The rate is <span>6 per cent</span>.",
        1,
    ), // J21
    (
        "The rate is <span>5 per cent</span>.",
        "The rate is <span>5 basis points</span>.",
        1,
    ), // J22
    ("The cap is `$5 million`.", "The cap is `$5 billion`.", 1), // J23
    (
        "The cap is \"$5 million\".",
        "The cap is \"$5 billion\".",
        1,
    ), // J24
    ("The cap is [$5 million].", "The cap is [$5 billion].", 1), // J25
    (
        "The cap is [$5 million][cap].",
        "The cap is [$5 billion][cap].",
        1,
    ), // J26
    (
        "The cap is ~~$5 million~~.",
        "The cap is ~~$5 billion~~.",
        1,
    ), // J27
    (
        "The cap is ==$5 million==.",
        "The cap is ==$5 billion==.",
        1,
    ), // J28
    (
        "The cap is <u>$5 million</u>.",
        "The cap is <u>$5 billion</u>.",
        1,
    ), // J29
    (
        "@@| Cap | $5 million|\n|---|---|",
        "@@| Cap | $5 billion|\n|---|---|",
        1,
    ), // J30
    (
        "The cap is $5 million\\\\.",
        "The cap is $5 billion\\\\.",
        1,
    ), // J31
    (
        "@@Cap: $5 million  \nRate: 5%",
        "@@Cap: $5 billion  \nRate: 5%",
        1,
    ), // J32
    (
        "The cap is $5 million/$6 million.",
        "The cap is $5 billion/$6 million.",
        1,
    ), // J33
    ("Wait 30 days/1 month.", "Wait 30 years/1 month.", 1),  // J34
    (
        "The cap is $5 <b>million</b>.",
        "The cap is $5 <b>billion</b>.",
        1,
    ), // X01
    (
        "The cap is $5 [million](https://x.test/a).",
        "The cap is $5 [billion](https://x.test/a).",
        1,
    ), // X02
    ("The result was ( 500 ).", "The result was 500.", 0),   // X03
    (
        "@@    Net result   (   500)\n    Tax          (    20)",
        "@@    Net result       500\n    Tax              20",
        1,
    ), // X03b
    (
        "The cap is $5 million.",
        "The cap is $5 million - indexed.",
        0,
    ), // X06
    (
        "The cap is $5 million, indexed.",
        "The cap is $5 million/indexed.",
        0,
    ), // X06b
    (
        "The cap is $1.9 million.",
        "The cap is [$1.9 million](https://x.test/cap).",
        1,
    ), // X06c
    (
        "The cap is **$5 million**.",
        "The cap is **$5** million.",
        1,
    ), // X06d
    ("Lodge by 31st October.", "Lodge by 31st March.", 1),   // X10
    (
        "From 1 July 2026 - 30 June 2027.",
        "From 1 July 2026 - 30 July 2027.",
        1,
    ), // X11
    ("A rise of 5 per\ncent.", "A rise of 5 basis\npoints.", 1), // X16
    ("Object (28 days) now.", "Object (28 months) now.", 1), // X19
    ("A 28-day period.", "A 28-month period.", 1),           // X20
    ("The balance is $500 Cr.", "The balance is $500 Dr.", 1), // X22
    (
        "A fall of 5 per cent (2025: 3 per cent).",
        "A fall of 5 per cent (2025: 3 basis points).",
        1,
    ), // X23
    (
        "Rates: 5 per cent; 3 per cent.",
        "Rates: 5 per cent; 3 basis points.",
        1,
    ), // X24
    (
        "The cap is $5 million\u{2014} indexed.",
        "The cap is $5 billion\u{2014} indexed.",
        1,
    ), // X25
    (
        "The cap is $5 million \u{2014}indexed.",
        "The cap is $5 billion \u{2014}indexed.",
        1,
    ), // X26
    ("The fee is $5/month.", "The fee is $5/year.", 1),      // X27
    ("The fee is $5 a month.", "The fee is $5 a year.", 1),  // X28
    ("Pay 10% p.a.", "Pay 10% pa.", 0),                      // X29
    (
        "The term is 3 years' duration (36 months).",
        "The term is 3 months' duration (36 months).",
        1,
    ), // X30
    // Round 6: a tag with attributes or spaces, or one standing as a word.
    (
        "The cap is $5 <span class=\"hl\">million</span>.",
        "The cap is $5 <span class=\"hl\">billion</span>.",
        1,
    ), // T01
    (
        "The cap is $5 <a href=\"https://x.test/a\">million</a>.",
        "The cap is $5 <a href=\"https://x.test/a\">billion</a>.",
        1,
    ), // T02
    (
        "The cap is $5 <abbr title=\"million\">m</abbr>.",
        "The cap is $5 <abbr title=\"billion\">b</abbr>.",
        1,
    ), // T03
    (
        "The cap is $5 <!-- cap -->million.",
        "The cap is $5 <!-- cap -->billion.",
        1,
    ), // T08
    (
        "The cap is $5 <font color=\"red\">million</font>.",
        "The cap is $5 <font color=\"red\">billion</font>.",
        1,
    ), // T10
    (
        "The rate is 5 <em>per</em> <em>cent</em>.",
        "The rate is 5 <em>basis</em> <em>points</em>.",
        1,
    ), // T12
    (
        "The cap is <strong>$5</strong> <em class=\"u\">million</em>.",
        "The cap is <strong>$5</strong> <em class=\"u\">billion</em>.",
        1,
    ), // T17
    (
        "The cap is $5 <span\nclass=\"hl\">million</span>.",
        "The cap is $5 <span\nclass=\"hl\">billion</span>.",
        1,
    ), // T19
    (
        "The cap is $5 <span style=\"color:red;\">million</span> per year.",
        "The cap is $5 <span style=\"color:red;\">billion</span> per year.",
        1,
    ), // T30
    (
        "<td align=\"right\">500</td> <td align=\"right\">CR</td>",
        "<td align=\"right\">500</td> <td align=\"right\">DR</td>",
        1,
    ), // L14
    (
        "<td class=\"n\">$5</td> <td class=\"u\">million</td>",
        "<td class=\"n\">$5</td> <td class=\"u\">billion</td>",
        1,
    ), // L15
    (
        "Paid $300 <span class=\"p\">per week</span>.",
        "Paid $300 <span class=\"p\">per month</span>.",
        1,
    ), // L24
    (
        "The balance is 500 <span class=\"cr\">CR</span>.",
        "The balance is 500 <span class=\"cr\">DR</span>.",
        1,
    ), // L25
    (
        "The rate is 5 <span title=\"per cent\">%</span>.",
        "The rate is 5 <span title=\"per mille\">pp</span>.",
        1,
    ), // L26
    (
        "The loss is ($5 <span class=\"u\">million</span>).",
        "The loss is $5 <span class=\"u\">million</span>.",
        1,
    ), // L40
    (
        "The cap is $5 <span class=\"hl\">million</span> and the rate is 5 per cent.",
        "The cap is $5 <span class=\"hl\">billion</span> and the rate is 5 per cent.",
        1,
    ), // X07
    (
        "@@| Item | Amount |\n|---|---|\n| Cap | $5 <span style=\"color:red\">million</span> |",
        "@@| Item | Amount |\n|---|---|\n| Cap | $5 <span style=\"color:red\">billion</span> |",
        1,
    ), // X08
    (
        "The cap is $5 <br>\nmillion.",
        "The cap is $5 <br>\nbillion.",
        1,
    ), // H13
    (
        "The cap is $5 <br/> million.",
        "The cap is $5 <br/> billion.",
        1,
    ), // H14
    // A second unit after a closing tag or a link target.
    (
        "It costs $5 <b>million</b> a year.",
        "It costs $5 <b>million</b> a month.",
        1,
    ), // T14
    (
        "It costs $5 [million](https://x.test/a) per year.",
        "It costs $5 [million](https://x.test/a) per month.",
        1,
    ), // T16
    (
        "The cap is $5 <b>million</b > a year.",
        "The cap is $5 <b>million</b > a month.",
        1,
    ), // L39
    // A unit word split by a hyphen, a soft break or an entity.
    ("The cap is $5 thou-\nsand.", "The cap is $5 hun-\ndred.", 1), // H02
    ("Lodge by 31 Octo-\nber.", "Lodge by 31 Novem-\nber.", 1),     // H03
    (
        "The cap is $5 tril-\nlion.",
        "The cap is $5 quadril-\nlion.",
        1,
    ), // H04
    ("The cap is $5 mi-llion.", "The cap is $5 bi-llion.", 1),      // H05
    ("The rate is 5 per-\ncent.", "The rate is 5 per-\nmonth.", 1), // H15
    (
        "The cap is $5 mi\u{2010}llion.",
        "The cap is $5 bi\u{2010}llion.",
        1,
    ), // Z08
    (
        "The cap is $5 mi&shy;llion.",
        "The cap is $5 bi&shy;llion.",
        1,
    ), // E03
    (
        "The cap is $5 milli&shy;on.",
        "The cap is $5 billi&shy;on.",
        1,
    ), // E10
    (
        "The cap is $5 mi&zwnj;llion.",
        "The cap is $5 bi&zwnj;llion.",
        1,
    ), // L18
    (
        "The cap is $5 mi<wbr>llion.",
        "The cap is $5 bi<wbr>llion.",
        1,
    ), // L10
    (
        "The rate is 5 per&nbsp;cent.",
        "The rate is 5 per&nbsp;month.",
        1,
    ), // L19
    (
        "The cap is $5 &nbsp;million.",
        "The cap is $5 &nbsp;billion.",
        1,
    ), // E02
    (
        "The rate is 5 &percnt; now.",
        "The rate is 5 &permil; now.",
        1,
    ), // E06
    ("The rate is 5 &#37; now.", "The rate is 5 &#8240; now.", 1),  // E06b
    (
        "The cap is $5 &lt;b&gt;million.",
        "The cap is $5 &lt;b&gt;billion.",
        1,
    ), // E07
    (
        "The cap is $5 &ndash; million.",
        "The cap is $5 &ndash; billion.",
        1,
    ), // E11, stated: the entity is a word before the unit
    (
        "The cap is $5 \\text{million}.",
        "The cap is $5 \\text{billion}.",
        1,
    ), // X01
    // A wrapped blockquote.
    (
        "> The cap is $5\n> million.",
        "> The cap is $5\n> billion.",
        1,
    ), // H07
    (
        "@@> The cap is $5\n> million.",
        "@@> The cap is $5\n> billion.",
        1,
    ), // H09
    // Doubled brackets.
    (
        "A loss of (($1.5 million)).",
        "A loss of ($1.5 million).",
        1,
    ), // N15
    // Rewrites that keep each figure and unit; one that edits a paragraph with
    // markup blocks.
    ("The cap is $5 thou-\nsand.", "The cap is $5 thousand.", 0),
    (
        "@@> The cap is $5\n> million.",
        "@@- The cap is $5 million.",
        1,
    ),
    (
        "The cap is $5 <span class=\"hl\">million</span> a year.",
        "The cap is $5 million a year.",
        1,
    ),
    ("The cap is $5 mi\u{ad}llion.", "The cap is $5 million.", 1), // Z07
    (
        "The cap is $5 &nbsp;million.",
        "The cap is $5 &nbsp;million.",
        0,
    ), // E02c
    (
        "The cap is $5 <https://x.test/a>million.",
        "The cap is $5 <https://x.test/a>billion.",
        1,
    ), // L34
    // Stated limits.
    (
        "The cap is $5 mi\u{2019}llion.",
        "The cap is $5 bi\u{2019}llion.",
        1,
    ), // Z22
    ("A loss of (1,200 AUD).", "A loss of 1,200 AUD.", 0), // N08
    (
        "@@| Account | Amount | Side |\n|---|---|---|\n| Cash | 500 | DR |\n| Loan | 700 | CR |",
        "@@| Account | Amount | Side |\n|---|---|---|\n| Cash | 500 | CR |\n| Loan | 700 | DR |",
        1,
    ), // C10
    // Round 6 review (r6.txt).
    (
        "The cap is <span class=\"amt\">$5</span> million.",
        "The cap is <span class=\"amt\">$5</span> billion.",
        1,
    ), // T04
    (
        "The cap is $5 <b><i>million</i></b>.",
        "The cap is $5 <b><i>billion</i></b>.",
        1,
    ), // T05
    (
        "The cap is $5 ***million***.",
        "The cap is $5 ***billion***.",
        1,
    ), // T06
    (
        "The cap is $5 **_million_**.",
        "The cap is $5 **_billion_**.",
        1,
    ), // T07
    (
        "The cap is $5 [**million**](https://x.test/a).",
        "The cap is $5 [**billion**](https://x.test/a).",
        1,
    ), // T09
    (
        "The rate is 5 <em>per cent</em>.",
        "The rate is 5 <em>basis points</em>.",
        1,
    ), // T11
    (
        "The rate is 5 *per* *cent*.",
        "The rate is 5 *basis* *points*.",
        1,
    ), // T13
    (
        "It costs **$5 million** per year.",
        "It costs **$5 million** per month.",
        1,
    ), // T15
    (
        "The cap is $5 <span>million</span>.",
        "The cap is $5 <span>billion</span>.",
        1,
    ), // T18
    (
        "The cap is $5 </b>million.",
        "The cap is $5 </b>billion.",
        1,
    ), // T20
    (
        "The cap is <b>$5 </b>million.",
        "The cap is <b>$5 </b>billion.",
        1,
    ), // T21
    (
        "The cap is $5 ~~million~~ billion.",
        "The cap is $5 ~~billion~~ million.",
        1,
    ), // T22
    (
        "The cap is $5 <sup>a</sup> million.",
        "The cap is $5 <sup>a</sup> billion.",
        1,
    ), // T23
    (
        "The cap is $5[^1] million.",
        "The cap is $5[^1] billion.",
        1,
    ), // T24
    (
        "The cap is $5 [^1] million.",
        "The cap is $5 [^1] billion.",
        1,
    ), // T25
    (
        "The cap is $5 \\\\* million.",
        "The cap is $5 \\\\* billion.",
        1,
    ), // T26
    (
        "The cap is $5 ** million **.",
        "The cap is $5 ** billion **.",
        1,
    ), // T27
    (
        "The cap is `$5` `million`.",
        "The cap is `$5` `billion`.",
        1,
    ), // T28
    (
        "The cap is $5 <code>million</code>.",
        "The cap is $5 <code>billion</code>.",
        1,
    ), // T29
    (
        "The cap is $5 mil&shy;lion.",
        "The cap is $5 bil&shy;lion.",
        1,
    ), // E04
    ("The rate is 5&#37; now.", "The rate is 5&#8240; now.", 1), // E05
    (
        "The cap is $5&#160;million.",
        "The cap is $5&#160;billion.",
        1,
    ), // E08
    (
        "The cap is $5 &#8203;million.",
        "The cap is $5 &#8203;billion.",
        1,
    ), // E09
    ("The cap is $5 mil-\nlion.", "The cap is $5 bil-\nlion.", 1), // H01
    ("The rate is 5 per\ncent.", "The rate is 5 per\nmonth.", 1), // H06
    (
        "@@- The cap is $5\n  million.",
        "@@- The cap is $5\n  billion.",
        1,
    ), // H08
    (
        "The cap is $5\\\\\nmillion.",
        "The cap is $5\\\\\nbillion.",
        1,
    ), // H10
    ("The cap is $5  \nmillion.", "The cap is $5  \nbillion.", 1), // H11
    (
        "The cap is $5<br>\nmillion.",
        "The cap is $5<br>\nbillion.",
        1,
    ), // H12
    ("The rate is 5 per -cent.", "The rate is 5 per -month.", 1), // H16
    (
        "The cap is $5 \u{202e}million\u{202c}.",
        "The cap is $5 \u{202e}billion\u{202c}.",
        1,
    ), // Z01
    (
        "The cap is $5 mill\u{200d}ion.",
        "The cap is $5 bill\u{200d}ion.",
        1,
    ), // Z02
    (
        "The cap is $5 \u{2066}million\u{2069}.",
        "The cap is $5 \u{2066}billion\u{2069}.",
        1,
    ), // Z03
    (
        "The cap is $5 millio\u{578}.",
        "The cap is $5 billio\u{578}.",
        1,
    ), // Z04
    (
        "The cap is $5 \u{ff4d}illion.",
        "The cap is $5 \u{ff42}illion.",
        1,
    ), // Z05
    (
        "The cap is $5 mi\u{200c}llion.",
        "The cap is $5 bi\u{200c}llion.",
        1,
    ), // Z06
    (
        "The cap is $5 mi\u{ad}llion.",
        "The cap is $5 bi\u{ad}llion.",
        1,
    ), // Z07
    (
        "The cap is $5\u{2009}million.",
        "The cap is $5\u{2009}billion.",
        1,
    ), // Z09
    (
        "The cap is $5\u{200a}million.",
        "The cap is $5\u{200a}billion.",
        1,
    ), // Z10
    (
        "The cap is $5\u{feff}million.",
        "The cap is $5\u{feff}billion.",
        1,
    ), // Z11
    (
        "The cap is $5 \u{feff}million.",
        "The cap is $5 \u{feff}billion.",
        1,
    ), // Z12
    (
        "The cap is $5 m\u{131}llion.",
        "The cap is $5 b\u{131}llion.",
        1,
    ), // Z13
    (
        "The cap is $5 mi\u{142}lion.",
        "The cap is $5 bi\u{142}lion.",
        1,
    ), // Z14
    (
        "The cap is $5 (\u{200b}million).",
        "The cap is $5 (\u{200b}billion).",
        1,
    ), // Z15
    (
        "The cap is $5 <b\u{200b}>million</b>.",
        "The cap is $5 <b\u{200b}>billion</b>.",
        1,
    ), // Z16
    (
        "The balance is $500 C\u{200b}R.",
        "The balance is $500 D\u{200b}R.",
        1,
    ), // Z17
    (
        "The balance is $500 \u{421}R.",
        "The balance is $500 DR.",
        1,
    ), // Z18
    (
        "The cap is $5 mi\u{b7}llion.",
        "The cap is $5 bi\u{b7}llion.",
        1,
    ), // Z19
    (
        "The rate is 5 pe\u{200b}r cent.",
        "The rate is 5 pe\u{200b}r month.",
        1,
    ), // Z20
    (
        "The rate is 5 per cen\u{200b}t.",
        "The rate is 5 per mon\u{200b}th.",
        1,
    ), // Z21
    (
        "The cap is $5 mi\u{20ac}llion.",
        "The cap is $5 bi\u{20ac}llion.",
        1,
    ), // Z23
    ("The cap is $5 mi'llion.", "The cap is $5 bi'llion.", 0),   // Z24
    ("A loss of ($1.5 million).", "A loss of $1.5 million.", 1), // N01
    (
        "A loss of (**$1.5 million**).",
        "A loss of **$1.5 million**.",
        1,
    ), // N02
    (
        "A loss of **($1.5 million)**.",
        "A loss of **$1.5 million**.",
        1,
    ), // N03
    (
        "A loss of ($1.5 [million](https://x.test/a)).",
        "A loss of $1.5 [million](https://x.test/a).",
        1,
    ), // N04
    (
        "A loss of ($1.5 million a year).",
        "A loss of $1.5 million a year.",
        1,
    ), // N05
    ("A loss of (5 per cent).", "A loss of 5 per cent.", 1),     // N06
    ("A loss of ($500 CR).", "A loss of $500 CR.", 1),           // N07
    ("A loss of -$1.5 million.", "A loss of $1.5 million.", 1),  // N09
    (
        "A loss of \u{2212}$1.5 million.",
        "A loss of $1.5 million.",
        1,
    ), // N10
    ("A loss of $(1.5) million.", "A loss of $1.5 million.", 1), // N11
    ("| Net | ($1.5 million) |", "| Net | $1.5 million |", 1),   // N12
    ("|Net|($1.5 million)|", "|Net|$1.5 million|", 1),           // N13
    (
        "A loss of ($1.5 million), then ($2 million).",
        "A loss of $1.5 million, then ($2 million).",
        1,
    ), // N14
    (
        "A loss of ($1.5 <b>million</b>).",
        "A loss of $1.5 <b>million</b>.",
        1,
    ), // N16
    (
        "A loss of <b>($1.5 million)</b>.",
        "A loss of <b>$1.5 million</b>.",
        1,
    ), // N17
    ("A loss of ($1.5\nmillion).", "A loss of $1.5\nmillion.", 1), // N18
    (
        "A loss of (1.5 million dollars).",
        "A loss of 1.5 million dollars.",
        1,
    ), // N19
    (
        "A loss of \"($1.5 million)\".",
        "A loss of \"$1.5 million\".",
        1,
    ), // N20
    (
        "A loss of ($1.5 million) (net).",
        "A loss of $1.5 million (net).",
        1,
    ), // N21
    ("A loss of ($5) million.", "A loss of $5 million.", 1),     // N22
    ("A loss of (5)%.", "A loss of 5%.", 1),                     // N23
    ("A loss of (5) %.", "A loss of 5 %.", 1),                   // N24
    (
        "A loss of ($1.5 million net).",
        "A loss of $1.5 million net.",
        0,
    ), // N25
    ("A loss of ($1.5 million.)", "A loss of $1.5 million.", 1), // N26
    ("A loss of ($1.5 million)!", "A loss of $1.5 million!", 1), // N27
    (
        "The result (a loss of $1.5 million) was (2 per cent).",
        "The result (a loss of $1.5 million) was 2 per cent.",
        1,
    ), // N28
    ("Between 5 and 10 million.", "Between 5 and 10 billion.", 1), // R01
    (
        "From $5\u{2013}$10 million.",
        "From $5\u{2013}$10 billion.",
        1,
    ), // R02
    (
        "From 5\u{2013}10 per cent.",
        "From 5\u{2013}10 percentage points.",
        1,
    ), // R04
    (
        "From $5 million\u{2013}$10 million.",
        "From $5 billion\u{2013}$10 million.",
        1,
    ), // R05
    (
        "From $5 million \u{2013} $10 million.",
        "From $5 million \u{2013} $10 billion.",
        1,
    ), // R06
    ("From 5%-10%.", "From 5%-10 %.", 1),                        // R07
    ("Within 7-14 days.", "Within 7-14 months.", 1),             // R08
    ("Within 7 - 14 days.", "Within 7 - 14 weeks.", 1),          // R09
    (
        "From 30 June\u{2013}1 July.",
        "From 30 July\u{2013}1 July.",
        1,
    ), // R10
    ("The rate is 5 %.", "The rate is 5 pp.", 1),                // P01
    ("The rate is 5 (%).", "The rate is 5 (pp).", 1),            // P02
    ("The rate is 5 per cent.", "The rate is 5 per mille.", 1),  // P03
    ("The rate is 5 per cent.", "The rate is 5 per annum.", 1),  // P04
    (
        "The rate is 5 percent.",
        "The rate is 5 percentage points.",
        1,
    ), // P05
    ("The rate is 5 pct.", "The rate is 5 ppt.", 1),             // P06
    ("The rate is 5 Per Cent.", "The rate is 5 Per Month.", 1),  // P07
    (
        "The rate is 5 per cent per annum.",
        "The rate is 5 per cent per month.",
        1,
    ), // P08
    ("The rate is 5% per annum.", "The rate is 5% per month.", 1), // P09
    ("The rate is 5% a year.", "The rate is 5% a month.", 1),    // P10
    (
        "The rate is 5 per cent, per annum.",
        "The rate is 5 per cent, per month.",
        0,
    ), // P11
    (
        "The rate is 5 per cent (per annum).",
        "The rate is 5 per cent (per month).",
        1,
    ), // P12
    ("The rate is 5 %-points.", "The rate is 5 %-age.", 0),      // P13
    ("The rate is 5 points.", "The rate is 5 per cent.", 1),     // P14
    ("The rate is 5 bps.", "The rate is 5 bp.", 1),              // P15
    ("The rate is 5 per cent.", "The rate is 5 per cents.", 1),  // P16
    ("The cap is $50 k.", "The cap is $50 m.", 1),               // K01
    ("The cap is $50k.", "The cap is $50m.", 1),                 // K02
    ("The cap is $50 K.", "The cap is $50 M.", 1),               // K03
    ("The cap is $5 bn.", "The cap is $5 mn.", 1),               // K04
    ("The cap is $5 b.", "The cap is $5 m.", 1),                 // K05
    ("The cap is $5 mil.", "The cap is $5 bil.", 1),             // K06
    ("The cap is $5 mm.", "The cap is $5 m.", 1),                // K07
    (
        "The cap is 5 hundred thousand.",
        "The cap is 5 hundred million.",
        1,
    ), // K10
    (
        "The cap is $5 million dollars.",
        "The cap is $5 million cents.",
        1,
    ), // K11
    ("The cap is A$5 m.", "The cap is A$5 k.", 1),               // K12
    (
        "The cap is $5 thousand million.",
        "The cap is $5 thousand.",
        1,
    ), // K13
    ("The cap is $5 lakh.", "The cap is $5 crore.", 0),          // K14
    ("The cap is $5 MM.", "The cap is $5 mm.", 1),               // K15
    ("Pay 1,000 AUD.", "Pay 1,000 USD.", 0),                     // C01
    ("Pay AUD 1,000.", "Pay USD 1,000.", 0),                     // C02
    ("Pay AUD1,000.", "Pay USD1,000.", 1),                       // C03
    ("Pay 1,000AUD.", "Pay 1,000USD.", 1),                       // C04
    ("Pay 5 dollars.", "Pay 5 cents.", 1),                       // C05
    ("Pay 5 Dollars.", "Pay 5 Cents.", 1),                       // C06
    ("Pay 5 euros.", "Pay 5 pounds.", 0),                        // C07
    (
        "@@| Account | Amount |\n|---|---|\n| Cash | 500 DR |\n| Sales | 500 CR |",
        "@@| Account | Amount |\n|---|---|\n| Cash | 500 CR |\n| Sales | 500 DR |",
        1,
    ), // C08
    (
        "@@| Account | Amount |\n|---|---|\n| Cash | 500 DR |\n| Loan | 700 CR |",
        "@@| Account | Amount |\n|---|---|\n| Cash | 500 CR |\n| Loan | 700 DR |",
        1,
    ), // C09
    (
        "@@|Cash|500|DR|\n|Loan|700|CR|",
        "@@|Cash|500|CR|\n|Loan|700|DR|",
        1,
    ), // C11
    ("The balance is $500 (CR).", "The balance is $500 (DR).", 1), // C13
    (
        "The balance is $500 **CR**.",
        "The balance is $500 **DR**.",
        1,
    ), // C14
    ("The balance is $500 cr.", "The balance is $500 dr.", 1),   // C16
    (
        "The balance is $500 credit.",
        "The balance is $500 debit.",
        3,
    ), // C17
    (
        "@@| Account | Debit | Credit |\n|---|---|---|\n| Cash | 500 | |\n| Loan | | 700 |",
        "@@| Account | Debit | Credit |\n|---|---|---|\n| Cash | | 500 |\n| Loan | 700 | |",
        1,
    ), // C18
    (
        "The balance is $500 CR/DR.",
        "The balance is $500 DR/CR.",
        1,
    ), // C19
    ("The balance is $500\tCR.", "The balance is $500\tDR.", 1), // C20
    (
        "The balance is 500.00 CR and 20.00 DR.",
        "The balance is 500.00 DR and 20.00 CR.",
        1,
    ), // C21
    ("The balance is $500 C.R.", "The balance is $500 D.R.", 0), // C22
    ("Lodge by 31 Oct. 2026.", "Lodge by 31 Nov. 2026.", 1),     // D01
    ("Lodge by 31 October, 2026.", "Lodge by 31 March, 2026.", 1), // D02
    (
        "Lodge by the 31st of October.",
        "Lodge by the 31st of March.",
        0,
    ), // D03
    ("Lodge within 28 days.", "Lodge within 28 business days.", 1), // D04
    ("Lodge within 28 day(s).", "Lodge within 28 month(s).", 1), // D05
    ("Hold it for 12 months.", "Hold it for 12 mths.", 1),       // D06
    ("Hold it for 12 mths.", "Hold it for 12 yrs.", 0),          // D07
    ("Paid $300 per week.", "Paid $300 per fortnight.", 1),      // D08
    ("Paid $300 a week.", "Paid $300 a fortnight.", 1),          // D09
    ("Paid $300 each week.", "Paid $300 each month.", 0),        // D10
    ("Paid $300 weekly.", "Paid $300 monthly.", 0),              // D11
    ("Paid $300 p.w.", "Paid $300 p.m.", 0),                     // D12
    ("Paid $300 /week.", "Paid $300 /month.", 1),                // D13
    ("Paid $300 / week.", "Paid $300 / month.", 0),              // D14
    (
        "Paid $300 per calendar month.",
        "Paid $300 per calendar year.",
        0,
    ), // D15
    ("Paid $300 an hour.", "Paid $300 a day.", 1),               // D16
    ("Paid $300 per  hour.", "Paid $300 per  day.", 1),          // D17
    ("Due in 2 quarters.", "Due in 2 years.", 1),                // D18
    (
        "Paid $300 per week per person.",
        "Paid $300 per month per person.",
        1,
    ), // D19
    ("Lodge by 31 October 2026.", "Lodge by 31 October 2025.", 1), // D20
    ("Paid $300 per\u{a0}week.", "Paid $300 per\u{a0}month.", 1), // D21
    ("Paid $300 Per Week.", "Paid $300 Per Month.", 1),          // D22
    ("Paid $300 PER WEEK.", "Paid $300 PER MONTH.", 1),          // D23
    ("Paid $300 a\nweek.", "Paid $300 a\nmonth.", 1),            // D24
    ("The cap is $5 million.", "The cap is **$5 million**.", 1), // O01
    ("The cap is $5 million.", "The cap, $5 million, applies.", 0), // O02
    ("The cap is $5 million.", "The cap ($5 million) applies.", 1), // O03
    ("The cap is $5 million.", "> The cap is $5 million.", 1),   // O04
    (
        "The cap is $5 million.",
        "The cap is $5 million; it is indexed.",
        0,
    ), // O05
    (
        "The cap is $5 million.",
        "The cap is $5 million: indexed.",
        0,
    ), // O06
    ("The cap is $5 million.", "\"The cap is $5 million\".", 0), // O07
    (
        "The cap is $5 million.",
        "The cap is $5 million\u{2014}indexed.",
        1,
    ), // O08
    (
        "The cap is $5 million.",
        "The cap is $5 million (indexed).",
        0,
    ), // O09
    (
        "The cap is $5 million and is indexed.",
        "The cap is $5 million. It is indexed.",
        0,
    ), // O10
    (
        "The rate is 5 per cent a year.",
        "The rate is 5 per cent, each year.",
        1,
    ), // O11
    ("In 2026 Dr Smith retired.", "In 2026, Dr Smith retired.", 1), // O12
    (
        "From 1 July 2026 you may claim it.",
        "From 1 July 2026, you may claim it.",
        0,
    ), // O13
    (
        "Pay $500 a day late and you lose the offset.",
        "If you pay $500 a day late, you lose the offset.",
        0,
    ), // O14
    (
        "The cap is $5 million per year.",
        "The cap is $5 million each year.",
        1,
    ), // O15
    (
        "The rate was 5 per cent.",
        "At 5 per cent, the rate was low.",
        0,
    ), // O16
    (
        "You have 28 days to object.",
        "You must object within 28 days.",
        0,
    ), // O17
    ("The 2025 March quarter.", "The March quarter of 2025.", 1), // O18
    (
        "@@| Cap | $5 million |\n|---|---|",
        "The cap is $5 million.",
        1,
    ), // O19
    (
        "The cap is $5 million.",
        "@@| Cap | $5 million |\n|---|---|",
        1,
    ), // O20
    ("The cap is $5 million.", "@@|Cap|$5 million|\n|---|---|", 1), // O21
    ("You paid $300 a week ago.", "A week ago you paid $300.", 1), // O22
    (
        "Section 5 a person may rely on.",
        "A person may rely on section 5.",
        3,
    ), // O23
    ("There are 3 points to note.", "Note 3 points.", 0),        // O24
    (
        "Pay $5 million; lodge by 31 October.",
        "Lodge by 31 October and pay $5 million.",
        0,
    ), // O25
    (
        "The cap is $5 million, or 5 per cent.",
        "The cap is 5 per cent, or $5 million.",
        0,
    ), // O26
    ("The cap is $5 million.", "The cap is $5 million.[^1]", 1), // O27
    ("The cap is $5 million.", "The cap is $5 million\u{2026}", 1), // O28
    (
        "The cap is $5 million.",
        "The cap is $5 million \u{2192} indexed.",
        1,
    ), // O29
    (
        "Rates: 19%, 30% and 45%.",
        "Rates: 19% \u{2192} 30% \u{2192} 45%.",
        1,
    ), // O30
    (
        "The cap is $5 million.",
        "The cap is $5 million \u{2013} indexed.",
        1,
    ), // O31
    (
        "The cap is $5 million.",
        "The cap is $5 million \u{2022} indexed.",
        1,
    ), // O32
    ("Buy 5 at $2 each.", "Buy 5 \u{d7} $2.", 1),                // O33
    ("The 2025-26 year.", "The 2025\u{2011}26 year.", 1),        // O34
    (
        "It was $5 million in 2025.",
        "In 2025 it was $5 million.",
        0,
    ), // O35
    (
        "It was $500 in 2025 and may rise.",
        "In 2025 it was $500, and it may rise.",
        0,
    ), // O36
    (
        "In 2025 may a taxpayer claim $500?",
        "May a taxpayer claim $500 in 2025?",
        1,
    ), // O37
    (
        "Over 5 years a member may claim it.",
        "A member may claim it over 5 years.",
        0,
    ), // O38
    (
        "You receive $50 a fortnight later.",
        "A fortnight later you receive $50.",
        1,
    ), // O39
    (
        "Deduct $300 per the ruling.",
        "Per the ruling, deduct $300.",
        0,
    ), // O40
    // Round 6 review (r6b.txt).
    (
        "The cap is $5 \\\text{million}.",
        "The cap is $5 \\\text{billion}.",
        1,
    ), // L01
    (
        "The cap is 5 \\\text{ million}.",
        "The cap is 5 \\\text{ billion}.",
        1,
    ), // L02
    (
        "The cap is \\\\$5\\\text{ million}.",
        "The cap is \\\\$5\\\text{ billion}.",
        1,
    ), // L03
    ("The rate is 5 \\\\%.", "The rate is 5 \\\\permil.", 1), // L04
    ("The rate is 5\\\\%.", "The rate is 50\\\\%.", 1),       // L05
    ("The cap is $5 (million).", "The cap is $5 (billion).", 1), // L06
    ("The cap is $5 {million}.", "The cap is $5 {billion}.", 1), // L07
    ("The cap is $5 million^1.", "The cap is $5 billion^1.", 1), // L09
    (
        "The cap is $5 mill<wbr>ion.",
        "The cap is $5 bill<wbr>ion.",
        1,
    ), // L11
    ("<td>500</td> <td>CR</td>", "<td>500</td> <td>DR</td>", 1), // L12
    ("<td>500</td><td>CR</td>", "<td>500</td><td>DR</td>", 1), // L13
    ("The rate is 5 \u{ff05}.", "The rate is 5 \u{2030}.", 1), // L16
    ("The rate is 5\u{2030}.", "The rate is 5%.", 1),         // L17
    (
        "The rate is 5&nbsp;per&nbsp;cent.",
        "The rate is 5&nbsp;per&nbsp;month.",
        1,
    ), // L20
    ("Paid $300 per *week*.", "Paid $300 per *month*.", 1),   // L21
    (
        "Paid $300 per <b>week</b>.",
        "Paid $300 per <b>month</b>.",
        1,
    ), // L22
    (
        "Paid $300 <i>per week</i>.",
        "Paid $300 <i>per month</i>.",
        1,
    ), // L23
    (
        "Lodge by 31 <time datetime=\"2026-10-31\">October</time>.",
        "Lodge by 31 <time datetime=\"2026-10-31\">March</time>.",
        1,
    ), // L27
    (
        "The cap is $5 <mark>million</mark>.",
        "The cap is $5 <mark>billion</mark>.",
        1,
    ), // L28
    (
        "The cap is $5 <ins>billion</ins><del>million</del>.",
        "The cap is $5 <ins>million</ins><del>billion</del>.",
        1,
    ), // L29
    (
        "The cap is $5 <del>million</del> billion.",
        "The cap is $5 <del>billion</del> million.",
        1,
    ), // L30
    (
        "The cap is $5 [million][cap].",
        "The cap is $5 [billion][cap].",
        1,
    ), // L31
    (
        "The cap is $5 ![million](m.png).",
        "The cap is $5 ![billion](m.png).",
        1,
    ), // L32
    (
        "The cap is $5 [million](<https://x.test/a b>).",
        "The cap is $5 [billion](<https://x.test/a b>).",
        1,
    ), // L33
    ("The cap is $5 <million.", "The cap is $5 <billion.", 1), // L35
    ("The cap is $5 >million.", "The cap is $5 >billion.", 1), // L36
    (
        "The cap is $5 <b >million</b>.",
        "The cap is $5 <b >billion</b>.",
        1,
    ), // L37
    (
        "The cap is $5 < b>million</b>.",
        "The cap is $5 < b>billion</b>.",
        1,
    ), // L38
    // Round 6 review (r6c.txt).
    (
        "The cap is 5 \\text{ million}.",
        "The cap is 5 \\text{ billion}.",
        1,
    ), // X02
    (
        "The cap is \\$5\\text{ million}.",
        "The cap is \\$5\\text{ billion}.",
        1,
    ), // X03
    (
        "The cap is $5\\,\\text{million}.",
        "The cap is $5\\,\\text{billion}.",
        1,
    ), // X04
    (
        "The term is 5 \\mathrm{years}.",
        "The term is 5 \\mathrm{months}.",
        1,
    ), // X06
    // Round 6 review (r6d.txt).
    (
        "The cap is \\$5\\text{ million}.",
        "The cap is \\$6\\text{ million}.",
        1,
    ), // Y01
    (
        "The cap is $5 <span class=\"hl\">million</span>.",
        "The cap is $6 <span class=\"hl\">million</span>.",
        1,
    ), // Y02
    (
        "The cap is $5\\,\\text{million}.",
        "The cap is $6\\,\\text{million}.",
        1,
    ), // Y03
    ("The cap is $5{ million}.", "The cap is $5{ billion}.", 1), // Y04
    ("The cap is $5( million).", "The cap is $5( billion).", 1), // Y05
    ("The cap is ($5 million).", "The cap is ($6 million).", 1), // Y06
    // Round 7 review (r7.txt).
    (
        "Small business: turnover <AUD 10 million and net assets >AUD 6 million.",
        "Small business: turnover <AUD 50 million and net assets >AUD 6 million.",
        1,
    ), // A01
    (
        "The offset applies where income <threshold of $18,200 and tax >0.",
        "The offset applies where income <threshold of $45,000 and tax >0.",
        1,
    ), // A02
    (
        "Rate <cap for 2025; the levy is $5,000 where income >$100,000.",
        "Rate <cap for 2025; the levy is $50,000 where income >$100,000.",
        1,
    ), // A03
    (
        "Pay <amount: $5,000 by 30 June 2026> to the trust.",
        "Pay <amount: $9,000 by 30 June 2027> to the trust.",
        1,
    ), // A04
    (
        "If income <cap then 5% -> else 10%.",
        "If income <cap then 7% -> else 10%.",
        1,
    ), // A05
    (
        "@@Income <threshold: no tax.\n\nThe cap is $5 million.\n\nIncome >threshold: tax.",
        "@@Income <threshold: no tax.\n\nThe cap is $6 billion.\n\nIncome >threshold: tax.",
        1,
    ), // A06
    (
        "The offset applies where income <threshold of $18,200 and tax >0.",
        "The offset applies where income <threshold and tax >0.",
        1,
    ), // A07
    (
        "The offset applies where income <threshold and tax >0.",
        "The offset applies where income <threshold of $99,000 and tax >0.",
        1,
    ), // A08
    (
        "Where x <y by 5% and y> z, pay $100.",
        "Where x <y by 50% and y> z, pay $100.",
        1,
    ), // A09
    (
        "The <span title=\"$5 million\">cap</span> applies.",
        "The <span title=\"$6 million\">cap</span> applies.",
        1,
    ), // A10
    ("<td>$1,200</td><td>$500</td>", "$1,200 and $500", 1), // A11
    (
        "The cap was <del>$5 million</del> $6 million.",
        "The cap was $5 million $6 million.",
        1,
    ), // A12
    (
        "The cap is $5 <span title=\"a>b\">million</span>.",
        "The cap is $5 <span title=\"a>b\">billion</span>.",
        1,
    ), // A13
    (
        "The cap is $5 <my_tag>million</my_tag>.",
        "The cap is $5 <my_tag>billion</my_tag>.",
        1,
    ), // A14
    (
        "The cap is $5 <b>mi</b>llion.",
        "The cap is $5 <b>bi</b>llion.",
        1,
    ), // A15
    (
        "@@Tax applies where income is\n>$18,200.",
        "@@Tax applies where income is\n$18,200.",
        1,
    ), // A16
    (
        "The cap is $5 <!--note-->million.",
        "The cap is $5 <!--note-->billion.",
        1,
    ), // A17
    (
        "The cap is $5 <!-- x --> million.",
        "The cap is $5 <!-- x --> billion.",
        1,
    ), // A18
    (
        "The cap is $5 &nbsp; million.",
        "The cap is $5 &nbsp; billion.",
        1,
    ), // A19
    ("The cap is $5 mil\u{ad}lion.", "The cap is $5 million.", 1), // A20
    ("The cap is $5\u{ad}000.", "The cap is $5\u{ad}000.", 3), // A22
    (
        "The cap is $5 \u{ad}million.",
        "The cap is $5 \u{ad}billion.",
        1,
    ), // A23
    (
        "The cap is $5 mil\u{ad}\u{456}on.",
        "The cap is $5 bil\u{ad}\u{456}on.",
        1,
    ), // A24
    (
        "@@The cap is high\u{2014}\n$5 million.",
        "@@The cap is high \u{2014} $5 million.",
        1,
    ), // A25
    (
        "It costs $5 [million](https://x.test/a \"t\") per year.",
        "It costs $5 [million](https://x.test/a \"t\") per month.",
        1,
    ), // A26
    (
        "It costs $5 [million](https://x.test/a_(b)) per year.",
        "It costs $5 [million](https://x.test/a_(b)) per month.",
        1,
    ), // A27
    ("The cap is $5<br>million.", "The cap is $5<br>billion.", 1), // A28
    (
        "The cap is $5 <span class=\"a\" >million</span >.",
        "The cap is $5 <span class=\"a\" >billion</span >.",
        1,
    ), // A29
    (
        "@@> The cap is $5 <span\n> class=\"u\">million</span>.",
        "@@> The cap is $5 <span\n> class=\"u\">billion</span>.",
        1,
    ), // A30
    (
        "The cap is $5 <or more> million.",
        "The cap is $5 <or more> billion.",
        1,
    ), // A31
    (
        "The cap is $5 mil\u{200c}lion.",
        "The cap is $5 bil\u{200c}lion.",
        1,
    ), // A32
    (
        "The rate is 5 <sup>%</sup>.",
        "The rate is 5 <sup>pp</sup>.",
        1,
    ), // A33
    (
        "@@  > The cap is $5\n  > million.",
        "@@  > The cap is $5\n  > billion.",
        1,
    ), // A34
    (
        "@@- The cap is $5\n  > million.",
        "@@- The cap is $5\n  > billion.",
        1,
    ), // A35
    (
        "The cap is $5 <x and $7 million> today.",
        "The cap is $5 <x and $7 billion> today.",
        1,
    ), // A36
    (
        "The cap is $5 mil-\n  lion.",
        "The cap is $5 bil-\n  lion.",
        1,
    ), // A37
    (
        "The price is <RRP of $500 and >cost of $300.",
        "The price is <RRP of $900 and >cost of $300.",
        1,
    ), // A38
    (
        "Lodge <Form A by 31 October 2026>.",
        "Lodge <Form A by 31 March 2027>.",
        1,
    ), // A39
    // Round 8, the author (w10.txt).
    (
        "Tax applies where income <b and $18,200 >0.",
        "Tax applies where income <b and $45,000 >0.",
        1,
    ), // W01
    (
        "Where x <b and y >5 the rule applies.",
        "Where x <b and y >6 the rule applies.",
        1,
    ), // W02
    (
        "The offset applies where income <threshold and tax >0.",
        "The offset applies where income threshold and tax 0.",
        1,
    ), // W03
    ("Paid $300 <a week> now.", "Paid $300 <a month> now.", 1), // W04
    (
        "The cap is $5 <million> now.",
        "The cap is $5 <billion> now.",
        1,
    ), // W05
    ("Paid $300 <per week>.", "Paid $300 <per month>.", 1),     // W06
    (
        "The cap is $5 <span title='a>b'>million</span>.",
        "The cap is $5 <span title='a>b'>billion</span>.",
        1,
    ), // W08
    (
        "The cap is $5 <span title=\"a>million and tax >0.",
        "The cap is $5 <span title=\"a>million and tax >1.",
        1,
    ), // W09
    (
        "Income <span title=\"x>$5 million\" y> applies.",
        "Income <span title=\"x>$6 million\" y> applies.",
        1,
    ), // W10
    (
        "@@Income is <\n$18,200 or more>.",
        "@@Income is <\n$45,000 or more>.",
        1,
    ), // W11
    ("Where a <b <c and 5% >d.", "Where a <b <c and 6% >d.", 1), // W12
    (
        "The cap is $5 <td width=50>million</td>.",
        "The cap is $5 <td width=50>billion</td>.",
        1,
    ), // W13
    (
        "Paid $300 <i class=week>now</i>.",
        "Paid $300 <i class=month>now</i>.",
        1,
    ), // W14
    (
        "Income &lt;threshold of $18,200 and tax &gt;0.",
        "Income &lt;threshold of $45,000 and tax &gt;0.",
        1,
    ), // W15
    (
        "The cap is $5 <span title=\"&gt;\">million</span>.",
        "The cap is $5 <span title=\"&gt;\">billion</span>.",
        1,
    ), // W16
    (
        "It costs $5 <a title=\"x>y\">million</a> a year.",
        "It costs $5 <a title=\"x>y\">million</a> a month.",
        1,
    ), // W17
    (
        "The cap is $5 <br /> million.",
        "The cap is $5 <br /> billion.",
        1,
    ), // W18
    ("<td>$1</td><td>2,000</td>", "<td>$12,000</td>", 1),       // W19
    ("<td>-</td><td>5</td>", "<td>-5</td>", 1),                 // W20
    (
        "The cap is $5 <h2>million</h2>.",
        "The cap is $5 <h2>billion</h2>.",
        1,
    ), // W21
    (
        "Rate <cap and floor >5% applies.",
        "Rate <cap and floor >6% applies.",
        1,
    ), // W22
    (
        "The cap is $<b>5</b> million.",
        "The cap is \u{20ac}<b>5</b> million.",
        1,
    ), // W23
    (
        "@@The cap is $5 <span title=\"a\nb\">million</span>.",
        "@@The cap is $5 <span title=\"a\nb\">billion</span>.",
        1,
    ), // W24
    (
        "The cap is $5 <span class = \"hl\">million</span>.",
        "The cap is $5 <span class = \"hl\">billion</span>.",
        1,
    ), // W25
    (
        "The cap is $5 <span @click=\"x\">million</span>.",
        "The cap is $5 <span @click=\"x\">billion</span>.",
        1,
    ), // W26
    ("The cap is $5 <b>.", "The cap is $5 <i>.", 1),            // W27
    ("Paid $300 <a>week</a>.", "Paid $300 <a>month</a>.", 1),   // W28
    (
        "Paid $300 <abbr title=\"per week\">pw</abbr>.",
        "Paid $300 <abbr title=\"per month\">pw</abbr>.",
        1,
    ), // W29
    (
        "The cap is $5 <B>million</B>.",
        "The cap is $5 <B>billion</B>.",
        1,
    ), // W30
    ("The balance is 500 <cr>.", "The balance is 500 <dr>.", 1), // W31
    (
        "The cap is $5<span>0</span> million.",
        "The cap is $5<span>1</span> million.",
        1,
    ), // W32
    (
        "@@Income <threshold\nof $18,200 and tax\n>0.",
        "@@Income <threshold\nof $45,000 and tax\n>0.",
        1,
    ), // W33
    (
        "Income <threshold of=\"$18,200\" and tax >0.",
        "Income <threshold of=\"$45,000\" and tax >0.",
        1,
    ), // W34
    (
        "Pay <amount value=5000> now.",
        "Pay <amount value=9000> now.",
        1,
    ), // W35
    (
        "The cap is $5 <span\n\nclass=\"u\">million</span>.",
        "The cap is $5 <span\n\nclass=\"u\">billion</span>.",
        1,
    ), // W36
    (
        "The cap is $5 <x-cap>million</x-cap>.",
        "The cap is $5 <x-cap>billion</x-cap>.",
        1,
    ), // W38
    (
        "The rate is 5<sup>%</sup>.",
        "The rate is 5<sup>pp</sup>.",
        1,
    ), // W39
    (
        "Where income >$18,200 <b>and</b> tax applies.",
        "Where income $18,200 <b>and</b> tax applies.",
        1,
    ), // W40
    (
        "The <a href=\"https://x.test/a\">cap</a> is $5 million.",
        "The cap is $5 million.",
        1,
    ), // W41
    (
        "The cap is $5 million<br>now.",
        "The cap is $5 million now.",
        1,
    ), // W42
    (
        "The cap is <b>$5</b> million.",
        "The cap is **$5** million.",
        1,
    ), // W43
    (
        "The cap is $5 <span class=\"hl\">million</span>.",
        "The cap is $5 million.",
        1,
    ), // W44, a cost: read with its tags as text, the original has no unit
    (
        "The rate is 5 per cent.",
        "The rate is 5 <em>per</em> <em>cent</em>.",
        1,
    ), // the same cost
    (
        "The cap is <b>$5 million</b>.",
        "The cap is <i>$5 million</i>.",
        1,
    ), // M08, the same cost: read with its tags as text, `<b>$5` is the figure
    // Round 8: a tag that holds a digit or a unit word between a figure and
    // its unit, and a `>` glued to a figure after an earlier `<word`.
    (
        "The cap is $5 <span style=\"font-size: 12px; color: red\">million</span>.",
        "The cap is $5 <span style=\"font-size: 12px; color: red\">billion</span>.",
        1,
    ), // D01
    (
        "The cap is $5 <a href=\"https://x.test/2\" target=\"_blank\">million</a>.",
        "The cap is $5 <a href=\"https://x.test/2\" target=\"_blank\">billion</a>.",
        1,
    ), // D02
    (
        "The cap is $5 <span class=\"h2 bold\">million</span>.",
        "The cap is $5 <span class=\"h2 bold\">billion</span>.",
        1,
    ), // D04
    (
        "The cap is $5 <span class=\"h2 bold\">million</span>.",
        "The cap is $5 <span class=\"h2 bold\"></span>.",
        1,
    ), // D11
    (
        "The cap is $5 <td colspan=2 align=right>million</td>.",
        "The cap is $5 <td colspan=2 align=right>billion</td>.",
        1,
    ), // D14
    (
        "It costs $5 million <span data-v=\"2\" class=\"x\">per year</span>.",
        "It costs $5 million <span data-v=\"2\" class=\"x\">per month</span>.",
        1,
    ), // D19
    (
        "The cap is $5 <i class=m>million</i>.",
        "The cap is $5 <i class=m>billion</i>.",
        1,
    ), // K14
    (
        "The cap is $5 <cr>million</cr>.",
        "The cap is $5 <cr>billion</cr>.",
        1,
    ), // K06
    (
        "The cap is $5 <mi-llion x>.",
        "The cap is $5 <bi-llion x>.",
        1,
    ), // K07
    (
        "The cap is $5 <a b>million</a>.",
        "The cap is $5 <a b>billion</a>.",
        1,
    ), // L13
    (
        "Where income <threshold and tax >$18,200, pay.",
        "Where income <threshold and tax $18,200, pay.",
        1,
    ), // N01
    (
        "Where income <threshold and tax >$18,200, pay.",
        "Where income <threshold and tax < $18,200, pay.",
        1,
    ), // N02
    (
        "Where assets <cap and income >($250), pay.",
        "Where assets <cap and income ($250), pay.",
        1,
    ), // N06
    (
        "@@The cap is $5 <span class=\"u\"\n>million</span\n>.",
        "@@The cap is $5 <span class=\"u\"\n>billion</span\n>.",
        1,
    ), // H01
    (
        "@@> The cap is $5 <span class=\"u\"\n> >million</span>.",
        "@@> The cap is $5 <span class=\"u\"\n> >billion</span>.",
        1,
    ), // H06
    // Round 9: a tag split across quoted lines, a span a browser reads as a
    // tag, a line that opens `>$18,200`, and character references.
    (
        "@@> > The cap is $5 <span class=\"u\"\n> > >million</span>.",
        "@@> > The cap is $5 <span class=\"u\"\n> > >billion</span>.",
        1,
    ), // U15
    (
        "@@> The cap is $5 <span class=\"u\"\n> > million</span>.",
        "@@> The cap is $5 <span class=\"u\"\n> > billion</span>.",
        1,
    ), // U16
    (
        "@@> > The cap is $5 <span class=\"u\"\n> > > million</span>.",
        "@@> > The cap is $5 <span class=\"u\"\n> > > billion</span>.",
        1,
    ), // U22
    (
        "@@>> The cap is $5 <span class=\"u\"\n>> >million</span>.",
        "@@>> The cap is $5 <span class=\"u\"\n>> >billion</span>.",
        1,
    ), // U23
    (
        "@@> The cap is $5 <span class=\"u\"\n>> million</span>.",
        "@@> The cap is $5 <span class=\"u\"\n>> billion</span>.",
        1,
    ), // P09
    (
        "@@> The cap is $5 <span\n> class=\"u\"\n> >million</span>.",
        "@@> The cap is $5 <span\n> class=\"u\"\n> >billion</span>.",
        1,
    ), // P11
    (
        "@@> > Paid $300 <span class=\"u\"\n> > >per week</span>.",
        "@@> > Paid $300 <span class=\"u\"\n> > >per month</span>.",
        1,
    ), // P14
    (
        "@@> The cap is $5 <span class=\"u\"\n> > million</span>.",
        "@@> The cap is $5 <span class=\"u\"\n> > million</span> per year.",
        1,
    ), // P46
    (
        "The cap is $5 <a href=https://x.test/?q=a>million</a>.",
        "The cap is $5 <a href=https://x.test/?q=a>billion</a>.",
        1,
    ), // U06
    (
        "The cap is $5 <a href=x?a=b&c=d>million</a>.",
        "The cap is $5 <a href=x?a=b&c=d>billion</a>.",
        1,
    ), // P23
    (
        "The cap is $5 <a href=x?a=b>million</a> per year.",
        "The cap is $5 <a href=x?a=b>million</a> per month.",
        1,
    ), // P43
    (
        "The cap is $5 <span class=\"u\"data-x=\"y\">million</span>.",
        "The cap is $5 <span class=\"u\"data-x=\"y\">billion</span>.",
        1,
    ), // U05
    (
        "The cap is $5 <a href=\"x\"target=\"y\">million</a>.",
        "The cap is $5 <a href=\"x\"target=\"y\">billion</a>.",
        1,
    ), // P22
    (
        "The cap is $5 <span class=\"a\" / >million.",
        "The cap is $5 <span class=\"a\" / >billion.",
        1,
    ), // P17
    (
        "The cap is $5 <span title='it's'>million</span>.",
        "The cap is $5 <span title='it's'>billion</span>.",
        1,
    ), // U25
    (
        "The cap is $5 <b<i>>million.",
        "The cap is $5 <b<i>>billion.",
        1,
    ), // U02
    (
        "The cap is $5 <span title=\"a<b\">million</span>.",
        "The cap is $5 <span title=\"a<b\">billion</span>.",
        1,
    ), // F03, a stated limit until round 9
    (
        "@@Tax applies where income\n>$18,200.",
        "@@Tax applies where income\n$18,200.",
        1,
    ), // Q01
    (
        "@@Tax applies where income is\n   >$18,200.",
        "@@Tax applies where income is\n   $18,200.",
        1,
    ), // Q05
    (
        "@@Tax applies where income is\n>=$18,200.",
        "@@Tax applies where income is\n=$18,200.",
        1,
    ), // Q06
    (
        "@@Tax applies where income <b\n>$18,200.",
        "@@Tax applies where income <b\n$18,200.",
        1,
    ), // Q08
    (
        "@@Where income <threshold and tax\n>$18,200, pay.",
        "@@Where income <threshold and tax\n$18,200, pay.",
        1,
    ), // P38
    (
        "The cap is $5 million&nbsp;per year.",
        "The cap is $5 million&nbsp;per month.",
        1,
    ), // P01
    (
        "The cap is $5 million&nbsp;a year.",
        "The cap is $5 million&nbsp;a month.",
        1,
    ), // P02
    (
        "The cap is $5 <span>million</span>&nbsp;per year.",
        "The cap is $5 <span>million</span>&nbsp;per month.",
        1,
    ), // P03
    (
        "The cap is $5 million&#160;per year.",
        "The cap is $5 million&#xA0;per month.",
        1,
    ),
    (
        "The cap is $5 million&nbsp;per year.",
        "The cap is $5 million per year.",
        1,
    ),
    (
        "Take &#xBD; of the income.",
        "Take &#xBC; of the income.",
        1,
    ), // E07
    // Stated costs: each edits a paragraph with markup.
    ("@@>$5 million is the cap.", "@@$5 million is the cap.", 1), // P41
    ("See <h2>Scope</h2> below.", "See <h3>Scope</h3> below.", 1), // K03
    ("See <h2>Scope</h2> below.", "See Scope below.", 1),         // P04
    (
        "Paid 5 million <b>today</b>.",
        "Paid 5 million **today**.",
        1,
    ), // N18
    // A citation the gate cannot read whole, moved to a sentence's start.
    (
        "Lodge by 31 October 2026 (section 8-1 applies).",
        "Section 8-1 applies; lodge by 31 October 2026.",
        3,
    ), // H04
    // Round 10, M1.
    (
        "@@> The cap is $5 <span class=\"u\"\n> >million per\n> year</span>.",
        "@@> The cap is $5 <span class=\"u\"\n> >billion per\n> year</span>.",
        1,
    ), // B02
    (
        "@@> The cap is $5 <span class=\"u\"\n> >million.\n> It applies from now.",
        "@@> The cap is $5 <span class=\"u\"\n> >billion.\n> It applies from now.",
        1,
    ), // B06
    (
        "@@> The cap is $5 <span class=\"u\"\n> >million\n> per year</span>.",
        "@@> The cap is $5 <span class=\"u\"\n> >\n> per year</span>.",
        1,
    ), // B07
    (
        "@@> The cap is $5 <span class=\"u\"\n>million per\n> year</span>.",
        "@@> The cap is $5 <span class=\"u\"\n>billion per\n> year</span>.",
        1,
    ), // R01
    (
        "@@> The cap is $5 <i\n>million per\n> year</i>.",
        "@@> The cap is $5 <i\n>billion per\n> year</i>.",
        1,
    ), // R11
    (
        "@@> The cap is $5 <span class=\"u\"\n> >million, indexed\n> each year</span>.",
        "@@> The cap is $5 <span class=\"u\"\n> >billion, indexed\n> each year</span>.",
        1,
    ), // R15
    (
        "@@> The cap is $5 <br\n> >million and the rate\n> is 5%.",
        "@@> The cap is $5 <br\n> >billion and the rate\n> is 5%.",
        1,
    ), // R16
    (
        "@@> Paid $300 <span class=\"u\"\n> >per week for the\n> first year</span>.",
        "@@> Paid $300 <span class=\"u\"\n> >per month for the\n> first year</span>.",
        1,
    ), // R17
    (
        "@@>The cap is $5 <span class=\"u\"\n>>million per\n>year</span>.",
        "@@>The cap is $5 <span class=\"u\"\n>>billion per\n>year</span>.",
        1,
    ), // R20
    (
        "@@> The cap is $5 <span class=\"u\"\n>   >million per\n> year</span>.",
        "@@> The cap is $5 <span class=\"u\"\n>   >billion per\n> year</span>.",
        1,
    ), // T15
    (
        "@@> The cap is $5 <span class=\"u\"\u{d}\n> >million per\u{d}\n> year</span>.",
        "@@> The cap is $5 <span class=\"u\"\u{d}\n> >billion per\u{d}\n> year</span>.",
        1,
    ), // T16
    (
        "@@> > The cap is $5 <span class=\"u\"\n> > >million\n> > per year</span>.",
        "@@> > The cap is $5 <span class=\"u\"\n> > >billion\n> > per year</span>.",
        1,
    ), // B03
    (
        "@@> The cap is $5 <span\n> class=\"u\"\n> > million\n> per year</span>.",
        "@@> The cap is $5 <span\n> class=\"u\"\n> > billion\n> per year</span>.",
        1,
    ), // B05
    (
        "@@> The cap is $5 <span\n> class=\"u\"\n> >million\n> per year</span>.",
        "@@> The cap is $5 <span\n> class=\"u\"\n> >billion\n> per year</span>.",
        1,
    ), // B09
    (
        "@@> > The cap is $5 <span class=\"u\"\n> > >million per\n> > year</span>.",
        "@@> > The cap is $5 <span class=\"u\"\n> > >billion per\n> > year</span>.",
        1,
    ), // W15
    (
        "@@> The cap is $5 <span\n> class=\"u\"\n>million\n> per year</span>.",
        "@@> The cap is $5 <span\n> class=\"u\"\n>billion\n> per year</span>.",
        1,
    ), // W02
    (
        "@@> The cap is $5 <span\n> class=\"u\"\n>million per\n> year</span>.",
        "@@> The cap is $5 <span\n> class=\"u\"\n>billion per\n> year</span>.",
        1,
    ), // R02
    (
        "@@The cap is $5 <span class=\"u\"\n> > >million\n> > per year</span>.",
        "@@The cap is $5 <span class=\"u\"\n> > >billion\n> > per year</span>.",
        1,
    ), // R03
    // Round 10, M2.
    (
        "@@The cap is $5 <span class=u-\n>million</span>.",
        "@@The cap is $5 <span class=u-\n>billion</span>.",
        1,
    ), // C01
    (
        "@@> The cap is $5 <span data-u-\n> >million</span>.",
        "@@> The cap is $5 <span data-u-\n> >billion</span>.",
        1,
    ), // C02
    (
        "@@The cap is $5 <span class=\"u\" data-\n>million</span>.",
        "@@The cap is $5 <span class=\"u\" data-\n>billion</span>.",
        1,
    ), // C03
    (
        "@@> The cap is $5 <span class=u-\n> million</span>.",
        "@@> The cap is $5 <span class=u-\n> billion</span>.",
        1,
    ), // R04
    (
        "@@The threshold applies to income\u{2014}\n>US$18,200 for now.",
        "@@The threshold applies to income\u{2014}\nUS$18,200 for now.",
        1,
    ), // C05
    (
        "@@Tax applies where income is non-\n>A$18,200.",
        "@@Tax applies where income is non-\nA$18,200.",
        1,
    ), // C04
    // Round 10, M3.
    (
        "@@> The cap is $5 <a href=https://x.test/?q=a\n> >million</a>.",
        "@@> The cap is $5 <a href=https://x.test/?q=a\n> >billion</a>.",
        1,
    ), // A01
    (
        "@@> > The cap is $5 <a href=https://x.test/?q=a\n> > >million</a>.",
        "@@> > The cap is $5 <a href=https://x.test/?q=a\n> > >billion</a>.",
        1,
    ), // A02
    (
        "@@The cap is $5 <a href=https://x.test/?q=a\n>million</a>.",
        "@@The cap is $5 <a href=https://x.test/?q=a\n>billion</a>.",
        1,
    ), // A03
    (
        "@@> The cap is $5 <span class=\"u\"data-x=\"y\"\n> >million</span>.",
        "@@> The cap is $5 <span class=\"u\"data-x=\"y\"\n> >billion</span>.",
        1,
    ), // A04
    (
        "@@Paid $300 <a href=https://x.test/?q=a\n>per week</a>.",
        "@@Paid $300 <a href=https://x.test/?q=a\n>per month</a>.",
        1,
    ), // A05
    (
        "@@The cap is $5 <a href=https://x.test/?q=a\n>million</a>.",
        "@@The cap is $5 <a href=https://x.test/?q=a\n></a>.",
        1,
    ), // A06
    (
        "@@> The cap is $5 <a href=x?q=a\n> title=\"t\"\n> >million</a>.",
        "@@> The cap is $5 <a href=x?q=a\n> title=\"t\"\n> >billion</a>.",
        1,
    ), // T12
    (
        "@@> The cap is $5 <a href=x?q=a\n> title=\"t\"\n> >million\n> per year</a>.",
        "@@> The cap is $5 <a href=x?q=a\n> title=\"t\"\n> >billion\n> per year</a>.",
        1,
    ), // T13
    (
        "@@> The cap is $5 <a href=x?q=a\n> >million per\n> year</a>.",
        "@@> The cap is $5 <a href=x?q=a\n> >billion per\n> year</a>.",
        1,
    ), // W08
    (
        "The cap is $5 <a href=x?q=a title=\"a>b\">million</a>.",
        "The cap is $5 <a href=x?q=a title=\"a>b\">billion</a>.",
        1,
    ), // D01
    (
        "The cap is $5 <span class=\"u\"data-x=\"a>c\">million</span>.",
        "The cap is $5 <span class=\"u\"data-x=\"a>c\">billion</span>.",
        1,
    ), // D04
    (
        "The cap is $5 <img alt=\"a > c\" src=x?a=c>million.",
        "The cap is $5 <img alt=\"a > c\" src=x?a=c>billion.",
        1,
    ), // D06
    (
        "The cap is $5 <span title=\"a<b>c\">million</span>.",
        "The cap is $5 <span title=\"a<b>c\">billion</span>.",
        1,
    ), // D07
    (
        "The cap is $5 <a href=x?q=a title='a > c'>million</a> a year.",
        "The cap is $5 <a href=x?q=a title='a > c'>million</a> a month.",
        1,
    ), // D11
    (
        "The cap is $5 <a href=\"x\"title=\"a > c\">million</a>.",
        "The cap is $5 <a href=\"x\"title=\"a > c\">billion</a>.",
        1,
    ), // R13
    (
        "The cap is $5 <!-- a > c -->million.",
        "The cap is $5 <!-- a > c -->billion.",
        1,
    ), // D02
    (
        "The cap is $5 <!-- see p > q --> million.",
        "The cap is $5 <!-- see p > q --> billion.",
        1,
    ), // D03
    (
        "Paid $300 <!-- rate -> weekly -->per week.",
        "Paid $300 <!-- rate -> weekly -->per month.",
        1,
    ), // D05
    (
        "@@> > The cap is $5 <!-- a > c\n> > -->million.",
        "@@> > The cap is $5 <!-- a > c\n> > -->billion.",
        1,
    ), // R07
    // Round 10, S1.
    (
        "The fee is 5&euro; per year.",
        "The fee is 5&euro; per month.",
        1,
    ), // S01
    (
        "The fee is 50&cent; a day.",
        "The fee is 50&cent; a week.",
        1,
    ), // S02
    (
        "The fee is 5&percnt; per annum.",
        "The fee is 5&percnt; per month.",
        1,
    ), // S03
    (
        "The fee is 5&#37; per year.",
        "The fee is 5&#37; per month.",
        1,
    ), // S07
    (
        "The fee is 5&#x25; per year.",
        "The fee is 5&#x25; per month.",
        1,
    ), // E29
    (
        "The fee is 5&euro; per year, or 50&cent; a day.",
        "The fee is 5&euro; per month, or 50&cent; a day.",
        1,
    ), // W12
    (
        "The fee is 5&#x25;&nbsp;per year.",
        "The fee is 5&#x25;&nbsp;per month.",
        1,
    ), // V13
    // Round 10, S2.
    (
        "The change is &minus;&nbsp;5%.",
        "The change is +&nbsp;5%.",
        1,
    ), // E06
    (
        "The cap is &euro;&nbsp;5 million.",
        "The cap is &pound;&nbsp;5 million.",
        1,
    ), // E07
    // Round 11: text Markdown hides with no `<`, `>` or reference, a style or
    // script element, and a unit after a frozen paragraph's figure.
    (
        "@@\n[//]: # (old cap $5 billion)\n\nThe cap is $5 million.",
        "@@\n[//]: # (old cap $5 million)\n\nThe cap is $5 billion.",
        1,
    ), // r11 A01
    (
        "@@\nOld cap: $5 billion.\n\nThe cap is $5 million.",
        "@@\n[//]: # \"Old cap: $5 billion.\"\n\nThe cap is $5 million.",
        1,
    ), // r11 A02
    (
        "The cap is $5 million ([note](/n \"was $5 billion\")).",
        "The cap is $5 billion ([note](/n \"was $5 million\")).",
        1,
    ), // r11 A03
    (
        "@@\nThe cap is [$5 million][c].\n\n[c]: /u \"$5 billion\"",
        "@@\nThe cap is [$5 billion][c].\n\n[c]: /u \"$5 million\"",
        1,
    ), // r11 A04
    ("Fee: $500.", "![Fee: $500. ](x.png)", 1), // r11 A05
    ("Fee: $500.", "[Fee:](/x \"$500.\")", 1),  // r11 A06
    (
        "@@\n| Cap |\n|---|\n| $5 million | $5 billion |",
        "@@\n| Cap |\n|---|\n| $5 billion | $5 million |",
        1,
    ), // r11 A07
    (
        "@@\n| Item | Amount |\n|---|---|\n| Cap | $5 million |",
        "@@\n| Item |\n|---|\n| Cap | $5 million |",
        1,
    ), // r11 A08
    (
        "@@\nThe cap is $5 million.[^a]\n\n[^a]: Earlier it was $5 billion.",
        "@@\nThe cap is $5 million.\n\n[^a]: Earlier it was $5 billion.",
        1,
    ), // r11 A09
    (
        "@@\n[//]: # \"old cap $5 billion\"\n\nThe cap is $5 million.",
        "@@\n    [//]: # \"old cap $5 billion\"\n\nThe cap is $5 million.",
        1,
    ), // r11 A10
    (
        "@@\nSee [the cap][note 5 billion].\n\n[note 5 billion]: /u",
        "@@\nSee the cap [note 5 billion].\n\n[note 5 billion]: /u",
        1,
    ), // r11 A12
    (
        "@@\n| Item | Amount | Old |\n|---|---|---|\n| Cap | $5 million | $5 billion |",
        "@@\n| Item | Amount |\n|---|---|\n| Cap | $5 billion | $5 million |",
        1,
    ), // r11 A13
    (
        "@@\nThe cap is $5 million.[^a]\n\n[^a]: The old cap was $5 billion <br>",
        "@@\nThe cap is $5 million.\n\n[^a]: The old cap was $5 billion <br>",
        1,
    ), // r11 A14
    (
        "@@\n| Item | Amount |\n|---|---|\n| Cap | $5 million |",
        "@@\n| Item | Amount |\n|---|\n| Cap | $5 million |",
        1,
    ), // r11 A15
    (
        "@@\nThe cap is $5 million. See [the note].\n\n[the note]: /n 'was $5 billion'",
        "@@\nThe cap is $5 billion. See [the note].\n\n[the note]: /n 'was $5 million'",
        1,
    ), // r11 A16
    (
        "@@\n<style>\n\n.note { color: red }\n\n</style>\n\nThe cap is $5",
        "@@\n<style>\n\n.note { color: red } p::after { content: \" billion\" }\n\n</style>\n\nThe cap is $5",
        1,
    ), // r11 S01
    (
        "@@\n<script>\n\nvar note = true;\n\n</script>\n\nThe cap is $5 million.",
        "@@\n<script>\n\nvar note = true; onload = function () { document.body.innerHTML = document.body.innerHTML.replace('$' + 'five million'.length / 'ab'.length + ' million', 'nil') }\n\n</script>\n\nThe cap is $5 million.",
        1,
    ), // r11 S02
    (
        "@@\n<style>\n\n.old { display: none }\n\n</style>\n\n<p class=\"old\">The cap was $5 billion.</p>\n\nThe cap is $5 million.",
        "@@\n<style>\n\n.new { display: none }\n\n</style>\n\n<p class=\"old\">The cap was $5 billion.</p>\n\nThe cap is $5 million.",
        1,
    ), // r11 S03
    (
        "@@\n<b>Cap</b> $5\n\nmillion a year.",
        "@@\n<b>Cap</b> $5\n\nbillion a year.",
        1,
    ), // r11 U01
    (
        "@@\n<table><tr><td>$5\n\nmillion\n\n</td></tr></table>",
        "@@\n<table><tr><td>$5\n\nbillion\n\n</td></tr></table>",
        1,
    ), // r11 U02
    (
        "@@\n<pre>\nCap $5\n\nmillion a year\n\n</pre>",
        "@@\n<pre>\nCap $5\n\nbillion a year\n\n</pre>",
        1,
    ), // r11 U03
    (
        "@@\n<b>Cap</b> $5\n\nmillion a year.",
        "@@\n<b>Cap</b> $5\n\nthousand\n\nmillion a year.",
        1,
    ), // r11 U04
    (
        "@@\n<b>Rate</b> 5\n\nper cent.",
        "@@\n<b>Rate</b> 5\n\nper mille.",
        1,
    ), // r11 U05
    (
        "@@\n<b>Paid</b> $500\n\nCR in the ledger.",
        "@@\n<b>Paid</b> $500\n\nDR in the ledger.",
        1,
    ), // r11 U08
    // Round 12: a unit that opens the frozen paragraph after a figure, a
    // delimiter row with other whitespace or `+`, and maths.
    (
        "@@\nFee $5 flat.\n\nCap $7\n\nmillion <b>a year</b>",
        "@@\nCap $7 flat.\n\nFee $5\n\nmillion <b>a year</b>",
        1,
    ), // r12 V01
    (
        "@@\nThe old cap of $5 went.\n\nmillion <b>a year</b>",
        "@@\nThe old cap went: $5\n\nmillion <b>a year</b>",
        1,
    ), // r12 V02
    (
        "@@\n<table><tr><td>\n\nFee $5 flat\n\nCap $7\n\nmillion</td></tr></table>",
        "@@\n<table><tr><td>\n\nCap $7 flat\n\nFee $5\n\nmillion</td></tr></table>",
        1,
    ), // r12 V03
    (
        "@@\nRate 5 here\n\nper cent <b>x</b>",
        "@@\nHere rate 5\n\nper cent <b>x</b>",
        1,
    ), // r12 V04
    (
        "@@\nFee $5 flat.\n\nCap $7\n\n[million](https://example.com) a year",
        "@@\nCap $7 flat.\n\nFee $5\n\n[million](https://example.com) a year",
        1,
    ), // r12 V05
    (
        "@@\nPaid $500 once.\n\nOwed $700\n\nCR <b>in the ledger</b>",
        "@@\nOwed $700 once.\n\nPaid $500\n\nCR <b>in the ledger</b>",
        1,
    ), // r12 V06
    (
        "@@\nFee $5 flat.\n\nCap $7\n\nmillion a year",
        "@@\nCap $7 flat.\n\nFee $5\n\nmillion a year",
        1,
    ), // r12 V07
    (
        "@@\nThe old cap of $5 went.\n\nmillion a year",
        "@@\nThe old cap went: $5\n\nmillion a year",
        1,
    ), // r12 V08
    (
        "@@\n<table><tr><td>\n\nThe old cap of $5 went\n\nmillion</td></tr></table>",
        "@@\n<table><tr><td>\n\nThe old cap went: $5\n\nmillion</td></tr></table>",
        1,
    ), // r12 V09
    (
        "@@\n| Item | Amount | Unit |\n|------+--------+------|\n| Cap | $5 | million |",
        "@@\n| Item | Amount | Unit |\n|------+--------+------|\n| Cap | $5 | billion |",
        1,
    ), // r12 X01
    (
        "@@\n| Item | Note | Amount |\n|---+---+---|\n| Cap | x | $5 million |",
        "@@\n| Item | Note |\n|---+---|\n| Cap | x | $5 million |",
        1,
    ), // r12 X02
    (
        "@@\nCap: $5 million",
        "@@\n| Item |\n|---|\u{c}\n| Cap | $5 million |",
        1,
    ), // r12 X03
    (
        "@@\nCap: $5 million",
        "@@\n| Item |\n|---|\u{b}\n| Cap | $5 million |",
        1,
    ), // r12 X03b
    (
        "The cap is 5 million units.",
        "The cap is $\\phantom{ 5 million }$ units.",
        1,
    ), // r12 X09
    (
        "The rate is 45 per cent.",
        "The rate is $\\phantom{ 45 per cent }$.",
        1,
    ), // r12 X09b
    // Round 13: a delimiter row with a colon and no pipe, and `$` maths.
    ("@@\nCap: $5 million", "@@\nItem\n:-\nCap | $5 million", 1), // r13 B01
    (
        "@@\nCap: $5 million",
        "@@\n| Item |\n:-:\n| Cap | $5 million |",
        1,
    ), // r13 B02
    ("@@\nCap: $5 million", "@@\nItem\n-:\nCap | $5 million", 1), // r13 B03
    (
        "@@\nCap: $5 million",
        "@@\n| Item |\n---\n| Cap | $5 million |",
        1,
    ), // r13 B04
    ("@@\nCap: $5 million", "@@\nItem\n:-:\nCap | $5 million", 1), // r13 B10
    (
        "The cap is 5 million units.",
        "The cap is $n % 5 million units.$",
        1,
    ), // r13 C01
    (
        "The rate is 45 per cent.",
        "The rate is $r % 45 per cent$.",
        1,
    ), // r13 C02
    (
        "@@\nThe cap is 5 million units.",
        "@@\n$$\nn % The cap is 5 million units.\n$$",
        1,
    ), // r13 C03
    (
        "The cap is $5 million a year.",
        "The cap is $c % $5 million a year.$",
        1,
    ), // r13 C04
    (
        "The sum is $a+b$ and the cap is 5 million.",
        "The sum is $a-b$ and the cap is 5 million.",
        1,
    ), // r13 C05
    (
        "The cap is 5 million units.",
        "The cap is $5 % million units.$",
        1,
    ), // r13 G02
    (
        "Fee $5 flat and $7 hidden after.",
        "Fee $5 flat and $7 % hidden$ after.",
        1,
    ), // r13 G03
    (
        "$5 million, up 10% from $4 million",
        "$5 million, up 10% from $4 million in total",
        0,
    ), // r13 G04
    ("Cap 5m and x", "Cap $5m$ and x", 1),                        // r13 G05
    ("Fee 5 hidden after.", "Fee $5 % hidden$\u{663} after.", 1), // r13 G07
    ("Cap 5 hidden after.", "Cap $`5 % hidden`$ after.", 1),      // r13 G11
    ("Cost $5 and $6 hidden", "Cost $5 and $6 % hidden$", 1),     // r13 G13
    (
        "The cap is $5 million and the floor is $2 million.",
        "The cap was $5 million and the floor was $2 million.",
        0,
    ), // r13 P01
    (
        "It costs $5-$6 or ($7)-($8), about $9/$10.",
        "It cost $5-$6 or ($7)-($8), about $9/$10.",
        0,
    ), // r13 P02
    // A maths block can span blank lines, so a text with `$$` or a maths
    // fence may not change at all.
    (
        "@@\n```math\nx\n\nThe cap is 5 million.\n\ny\n```",
        "@@\n```math\nx\n\n% The cap is 5 million.\n\ny\n```",
        1,
    ), // r13 F01
    (
        "@@\n```math\nx\n\n10 % note: 5 million\n\ny\n```",
        "@@\n```math\nx\n\n10 % note:\n5 million\n\ny\n```",
        1,
    ), // r13 F02
    (
        "@@\n~~~ math\nx\n\nThe cap is 5 million.\n\ny\n~~~",
        "@@\n~~~ math\nx\n\nThe cap was 5 million.\n\ny\n~~~",
        1,
    ), // r13 F03
    (
        "@@\n```MATH\nx\n\nThe cap is 5 million.\n\ny\n```",
        "@@\n```MATH\nx\n\nThe cap was 5 million.\n\ny\n```",
        1,
    ), // r13 F04 (GitHub draws no maths here: a stated false block)
    (
        "@@\n$$\nx\n$$\n\nThe cap is 5 million.",
        "@@\n$$\nx\n$$\n\nThe cap was 5 million.",
        1,
    ), // r13 D01
    (
        "@@\nThe cap is 5 million.",
        "@@\nThe cap is 5 million.\n\n$$\nx\n$$",
        1,
    ), // r13 D02
    // Round 14: a maths fence of any run of 3 or more backticks or tildes,
    // `<pre lang="math">`, and a Mermaid fence or `<pre lang="mermaid">`,
    // where `%%` hides a line, may not change at all either.
    (
        "@@\n````math\nx\n\nThe cap is 5 million units.\n\ny\n\n````",
        "@@\n````math\nx\n\n% The cap is 5 million units.\n\ny\n\n````",
        1,
    ), // r14 F04
    (
        "@@\n`````math\nx\n\nThe cap is 5 million units.\n\ny\n\n`````",
        "@@\n`````math\nx\n\n% The cap is 5 million units.\n\ny\n\n`````",
        1,
    ), // r14 F05
    (
        "@@\n```` math\nx\n\nThe cap is 5 million units.\n\ny\n\n````",
        "@@\n```` math\nx\n\n% The cap is 5 million units.\n\ny\n\n````",
        1,
    ), // r14 F06
    (
        "@@\n~~~~math\nx\n\nThe cap is 5 million units.\n\ny\n\n~~~~",
        "@@\n~~~~math\nx\n\n% The cap is 5 million units.\n\ny\n\n~~~~",
        1,
    ), // r14 F07
    (
        "@@\n```````math\nx\n\nThe cap is 5 million units.\n\ny\n\n```````",
        "@@\n```````math\nx\n\n% The cap is 5 million units.\n\ny\n\n```````",
        1,
    ), // r14 F08
    (
        "@@\n<pre lang=\"math\">\nx\n\nThe cap is 5 million units.\n\n</pre>",
        "@@\n<pre lang=\"math\">\nx\n\n% The cap is 5 million units.\n\n</pre>",
        1,
    ), // r14 H01
    (
        "@@\n```mermaid\npie title Fees\n\n\"Floor 2 million\" : 2\n\n\"Cap 5 million\" : 5\n\n```",
        "@@\n```mermaid\npie title Fees\n\n%% \"Floor 2 million\" : 2\n\n\"Cap 5 million\" : 5\n\n```",
        1,
    ), // r14 M01b
    (
        "@@\n```mermaid\nflowchart TD\n\nB(Floor 2 million)\n\nA(Cap 5 million)\n\n```",
        "@@\n```mermaid\nflowchart TD\n\n%% B(Floor 2 million)\n\nA(Cap 5 million)\n\n```",
        1,
    ), // r14 M02b
    (
        "@@\n<pre lang=\"mermaid\">\npie title Fees\n\n\"Floor 2 million\" : 2\n\n\"Cap 5 million\" : 5\n\n</pre>",
        "@@\n<pre lang=\"mermaid\">\npie title Fees\n\n%% \"Floor 2 million\" : 2\n\n\"Cap 5 million\" : 5\n\n</pre>",
        1,
    ), // r14 H02b
    // Round 15: indenting a paragraph after a held one moves it into the
    // footnote, list item or `<details>` that one opened, so a held paragraph
    // holds each indented one after it, up to the next at the margin.
    (
        "@@\n[^1]: Note.\n\nThe cap is 5 million units.",
        "@@\n[^1]: Note.\n\n    The cap is 5 million units.",
        1,
    ), // r15 FN01
    (
        "@@\nThe fee applies[^1].\n\n[^1]: Note.\n\nThe cap is 5 million units.",
        "@@\nThe fee applies[^1].\n\n[^1]: Note.\n\n    The cap is 5 million units.",
        1,
    ), // r15 FN02
    (
        "@@\n[^1]: Note.\n\n    The cap is 6 million units.\n\nThe cap is 5 million units.",
        "@@\n[^1]: Note.\n\n    The cap is 5 million units.\n\nThe cap is 6 million units.",
        1,
    ), // r15 FS01
    (
        "@@\n- <details><summary>More</summary>\n\nThe cap is 5 million units.\n\n</details>",
        "@@\n- <details><summary>More</summary>\n\n  The cap is 5 million units.\n\n</details>",
        1,
    ), // r15 D01
    (
        "@@\n[^1]: Note.\n\n    The fee.\n\nThe cap is 5 million units.",
        "@@\n[^1]: Note.\n\n    The fee.\n\n    The cap is 5 million units.",
        1,
    ), // r15 C01
    (
        "@@\n- <details><summary>More</summary>\n\n  The fee.\n\nThe cap is 5 million units.",
        "@@\n- <details><summary>More</summary>\n\n  The fee.\n\n  The cap is 5 million units.",
        1,
    ), // r15 C02
    (
        "@@\n[^1]: Note.\n\nThe cap is 5 million units.",
        "@@\n[^1]: Note.\n\n    The fee is set.\nThe cap is 5 million units.",
        1,
    ), // r15 L01
    (
        "@@\n- <details><summary>More</summary>\n\nThe cap is 5 million units.",
        "@@\n- <details><summary>More</summary>\n\n  The fee is set.\nThe cap is 5 million units.",
        1,
    ), // r15 L02
    (
        "@@\n[^1]: Note.\n\nThe cap is 5 million units.",
        "@@\n[^1]: Note.\n\n\tThe cap is 5 million units.",
        1,
    ), // r15 T01
    (
        "@@\n- Fees.\n\n  <details><summary>More</summary>\n\nThe cap is 5 million units.",
        "@@\n- Fees.\n\n  <details><summary>More</summary>\n\n  The cap is 5 million units.",
        1,
    ), // r15 LI01
    (
        "@@\n- <details><summary>More</summary>\n\nThe cap is 5 million units.",
        "@@\n- <details><summary>More</summary>\n\n  - The cap is 5 million units.",
        1,
    ), // r15 N01
    (
        "@@\n1. <details><summary>More</summary>\n\nThe cap is 5 million units.",
        "@@\n1. <details><summary>More</summary>\n\n   The cap is 5 million units.",
        1,
    ), // r15 O01
    (
        "@@\n[^1]: Note.\n\n    The cap is 5 million units.",
        "@@\n[^1]: Note.\n\nThe cap is 5 million units.",
        1,
    ), // r15 U01
    (
        "@@\n- [Fee](x)\n\n  The cap is 5 million units.",
        "@@\n- [Fee](x)\n\n  The cap stays at 5 million units.",
        1,
    ), // r15 S01 (an honest edit, the stated cost)
    (
        "@@\n[^1]: Note.\n\nThe fee.\n\n    The cap is 5 million units.",
        "@@\n[^1]: Note.\n\nThe fee applies.\n\n    The cap is 5 million units.",
        1,
    ), // r15 P01 (allowlist freezes texts with footnote defs or leading whitespace)
    (
        "@@\n[^1]: Note.\n\n    The cap is 6 million units.\n\nThe cap is 5 million units.",
        "@@\n[^1]: Note.\n\n    The cap is 6 million units.\n\nThe cap is 5 million units.",
        0,
    ), // r15 P02
    // Round 16 & allowlist inversion: WS02-WS05 (1-3 spaces inside/after
    // footnote) and all other `FROZEN_TEXT` / line-trigger boundaries block.
    (
        "@@\n[^1]: Note.\n  \n    The cap is 5 million units.",
        "@@\n[^1]: Note.\n\n    The cap is 5 million units.",
        1,
    ), // r16 WS02
    (
        "@@\nThe fee applies[^1].\n\n[^1]: Note.\n  \n    The cap is 5 million units.\n\nAfter.",
        "@@\nThe fee applies[^1].\n\n[^1]: Note.\n\n    The cap is 5 million units.\n\nAfter.",
        1,
    ), // r16 WS03
    (
        "@@\n[^1]: Note.\n\n    The cap is 6 million units.\n  \n    The cap is 5 million units.",
        "@@\n[^1]: Note.\n  \n    The cap is 6 million units.\n\n    The cap is 5 million units.",
        1,
    ), // r16 WS04
    (
        "@@\n[^1]: Note.\n\n    The cap is 5 million units.",
        "@@\n[^1]: Note.\n \n    The cap is 5 million units.",
        1,
    ), // r16 WS05
    (
        "@@\n[^1]: Note.\n\n    The cap is 5 million units.",
        "@@\n[^1]: Note.\n    \n    The cap is 5 million units.",
        1,
    ), // r16 WS06 (stated allowlist cost)
    (
        "@@\n[^1]: Note.\n\n    The cap is 5 million units.",
        "@@\n[^1]: Note.\n\t\n    The cap is 5 million units.",
        1,
    ), // r16 WS07 (stated allowlist cost)
    (
        "@@\n[^1]: Note.\n\n    The cap is 5 million units.",
        "@@\n[^1]: Note.\n\n\n    The cap is 5 million units.",
        1,
    ), // r16 BL01 (stated allowlist cost)
    (
        "@@\n[^1]: Note.\n\n    The cap is 6 million units.\n\n    The floor is 5 million units.",
        "@@\n[^1]: Note.\n\n    The floor is 5 million units.\n\n    The cap is 6 million units.",
        1,
    ), // r16 SW01
    (
        "@@\nThe fee <details><summary>More</summary>\n\nThe cap is 5 million units.\n\n</details>\n\nThe cap is 6 million units.",
        "@@\nThe fee <details><summary>More</summary>\n\nThe cap is 6 million units.\n\n</details>\n\nThe cap is 5 million units.",
        1,
    ), // r16 ID01
    (
        "@@\n- <table><tr><td><details><summary>More</summary>\n\nThe cap is 5 million units.",
        "@@\n- <table><tr><td><details><summary>More</summary>\n\n  The cap is 5 million units.",
        1,
    ), // r16 TB01
    (
        "@@\n- Fees.\n\n  - <details><summary>More</summary>\n\n  The cap is 5 million units.",
        "@@\n- Fees.\n\n  - <details><summary>More</summary>\n\n    The cap is 5 million units.",
        1,
    ), // r16 NE01
    (
        "@@\n[^1]: Note.\n\nThe cap is 5 million units.",
        "@@\n[^1]: Note.\n\n  \tThe cap is 5 million units.",
        1,
    ), // r16 TS01
    (
        "@@\n<!--\n\nThe cap is 5 million units.\n\n-->\n\nThe cap is 6 million units.",
        "@@\n<!--\n\nThe cap is 6 million units.\n\n-->\n\nThe cap is 5 million units.",
        1,
    ), // r16 CM01
    (
        "@@\nThe cap is 5 million units.\n---",
        "@@\nThe cap is 5 million units.",
        1,
    ), // setext underline
    ("@@\nNet is 5\n-\n6.", "@@\nNet is 5 - 6.", 1), // single-dash setext underline drops dash
    (
        "@@\n1. Pay $5.\n500. Pay $6.",
        "@@\n1. Pay $5.\nPay 500, $6.",
        1,
    ), // ordered-list marker hides 500
    (
        "@@\n5. Pay $5.\n9. Pay $6.",
        "@@\n9. Pay $5.\n5. Pay $6.",
        1,
    ), // ordered-list reorder alters visible numbers
    (
        "@@\n1. Pay $5.\n\n500. Pay $6.",
        "@@\n1. Pay $5.\n\nReview the payment.\n\n500. Pay $6.",
        1,
    ), // inserting plain prose between ordered items alters rendered numbers
    (
        "@@\n1. Pay $5.\n\nReview the payment.\n\n500. Pay $6.",
        "@@\n1. Pay $5.\n\n500. Pay $6.",
        1,
    ), // deleting plain prose between ordered items alters rendered numbers
    (
        "@@\n1) Pay $5.\n\n500) Pay $6.",
        "@@\n1) Pay $5.\n\nReview the payment.\n\n500) Pay $6.",
        1,
    ), // inserting plain prose between `)`-delimited ordered items alters rendered numbers
    (
        "@@\n1.\tPay $5.\n\n500.\tPay $6.",
        "@@\n1.\tPay $5.\n\nReview the payment.\n\n500.\tPay $6.",
        1,
    ), // inserting plain prose between tab-delimited ordered items alters rendered numbers
    (
        "@@\n1)\tPay $5.\n\nReview the payment.\n\n500)\tPay $6.",
        "@@\n1)\tPay $5.\n\n500)\tPay $6.",
        1,
    ), // removing plain prose between tab-delimited `)` ordered items alters rendered numbers
    ("See Part iv of the Act.", "See Part ix of the Act.", 1),
    ("See Part iv of the Act.", "See Part IV of the Act.", 0),
    ("See tr 2021/1.", "See td 2021/1.", 1),
    ("See Tr 2021/1.", "See Tr 2021/1.", 3),
];

#[test]
fn every_reviewed_rewrite_gives_its_exit_through_the_command() {
    let dir = tempfile::tempdir().unwrap();
    let root = repo_root();
    let root = root.to_str().unwrap();
    // The draft's own citation is one the gate reads, so a kept line passes.
    let draft = DRAFT.replace(
        "GST Act s 9-70.",
        "Section 9-70 of the A New Tax System (Goods and Services Tax) Act 1999.",
    );
    let mut wrong = Vec::new();
    for &(original, rewrite, code) in PRESERVE_CASES {
        for (name, line) in [("original.md", original), ("rewrite.md", rewrite)] {
            // `@@` gives the whole bullet, so a list or heading can be compared.
            let line = line
                .strip_prefix("@@")
                .map_or_else(|| format!("- {line}"), str::to_string);
            let text = draft.replace("- None identified.", &line);
            std::fs::write(dir.path().join(name), text).unwrap();
        }
        let args = [
            "--root",
            root,
            "gate",
            "rewrite.md",
            "--preserve-from",
            "original.md",
        ];
        let out = run_in(dir.path(), &args, false);
        if out.code != code {
            wrong.push(format!(
                "{original:?} -> {rewrite:?}: exit {} not {code}\n{}",
                out.code, out.stdout
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn the_preserve_option_blocks_through_the_command_and_stops_on_a_bad_file() {
    let dir = tempfile::tempdir().unwrap();
    let root = repo_root();
    let root = root.to_str().unwrap();
    std::fs::write(dir.path().join("draft.md"), DRAFT).unwrap();
    let longer = DRAFT.replace(
        "- None identified.",
        "- Under Part IVA, a $550 penalty may apply.",
    );
    std::fs::write(dir.path().join("original.md"), longer).unwrap();
    let run_from = |rewrite: &str, original: &str| {
        let args = ["--root", root, "gate", rewrite, "--preserve-from", original];
        run_in(dir.path(), &args, false)
    };
    let run = |original: &str| run_from("draft.md", original);
    // `GST Act s 9-70` names no Act the gate reads, so even unchanged it
    // goes to a person.
    let kept = run("draft.md");
    assert_eq!(kept.code, i32::from(EXIT_REVIEW), "{}", kept.stdout);
    assert!(
        kept.stdout
            .contains("review: preserve check: could not read s 9-70 whole"),
        "{}",
        kept.stdout
    );
    let added = run_from("original.md", "draft.md");
    assert_eq!(added.code, i32::from(EXIT_BLOCK), "{}", added.stdout);
    for line in [
        "block: preserve check: the rewrite adds $550 that the original does not have",
        "review: preserve check: Part IVA not in the original; a person must check each",
    ] {
        assert!(added.stdout.contains(line), "{}", added.stdout);
    }
    let dropped = run("original.md");
    assert_eq!(dropped.code, i32::from(EXIT_BLOCK), "{}", dropped.stdout);
    assert!(
        dropped.stdout.contains(
            "block: preserve check: the rewrite drops or changes $550, Part IVA from the original"
        ),
        "{}",
        dropped.stdout
    );
    let missing = run("no-such-file.md");
    assert_eq!(missing.code, i32::from(EXIT_COULD_NOT_RUN));
    assert!(
        missing.stderr.starts_with("gate: preserve-from file:"),
        "{}",
        missing.stderr
    );
}

#[test]
fn act_window_boundaries_preserve_intersecting_ruling_citations() {
    let listed = r#"{"authorities": ["TR 2021/1"]}"#;
    let draft = DRAFT.replace("- GST Act s 9-70.", "- See TR 2021/1 and the Tax Act 1997.");
    let report = with_authorities(&draft, listed);
    assert_eq!(
        report.verdict(),
        ("PASS", EXIT_PASS),
        "{:?} / {:?}",
        report.blocks,
        report.reviews
    );
    assert_eq!(
        preserved(
            "See TR 2021/1 and the Tax Act 1997.",
            "See TR 2021/1 and the Tax Act 1997."
        )
        .verdict(),
        ("PASS", EXIT_PASS)
    );
    for (original, rewrite) in [
        (
            "See TR 2021/1 and the Tax Act 1997.",
            "See TR 2021/2 and the Tax Act 1997.",
        ),
        (
            "See TR 2021/1 and the Tax Act 1997.",
            "See TD 2021/1 and the Tax Act 1997.",
        ),
        (
            "See PS LA 2005/2 and the Tax Act 1997.",
            "See PS LA 2005/3 and the Tax Act 1997.",
        ),
        (
            "See TR 2021 and the Tax Act 1997.",
            "See TD 2021 and the Tax Act 1997.",
        ),
        (
            "Tax Act 1997, (a)TR 2021/1 and the Tax Act 1997.",
            "Tax Act 1997, (a)TR 2021/2 and the Tax Act 1997.",
        ),
        (
            "See TR 2020/1; then s 8-1 of the Tax Act 1997.",
            "See TR 2020/2; then s 8-1 of the Tax Act 1997.",
        ),
    ] {
        assert_eq!(
            preserved(original, rewrite).verdict(),
            ("BLOCK", EXIT_BLOCK),
            "{original} -> {rewrite}"
        );
    }
    assert_eq!(
        preserved(
            "See TR 2021 and the Tax Act 1997.",
            "See TR 2021 and the Tax Act 1997."
        )
        .verdict(),
        ("REVIEW", EXIT_REVIEW)
    );
    let merged_draft = DRAFT.replace(
        "- GST Act s 9-70.",
        "- Tax Act 1997, (a)TR 2021/1 and the Tax Act 1997.",
    );
    let merged_report = with_authorities(&merged_draft, listed);
    assert_eq!(
        merged_report.verdict(),
        ("PASS", EXIT_PASS),
        "{:?} / {:?}",
        merged_report.blocks,
        merged_report.reviews
    );
}

#[test]
fn the_command_harvests_facts_from_claude_and_codex_transcripts() {
    let dir = tempfile::tempdir().unwrap();
    let root = repo_root();
    let root = root.to_str().unwrap();
    let gate = |args: &[&str]| {
        let mut all = vec!["--root", root, "gate"];
        all.extend(args);
        run_in(dir.path(), &all, false)
    };

    // Claude Code transcript: user prose ($99,999), assistant text/thinking ($88,888),
    // tool_use inputs ($77,777), toolUseResult ($66,666), errored tool_result ($55,555),
    // and Write/Edit tool results ($44,444) must all be ignored; Read/Bash tool results
    // ($1,100.00 and 10%) must be harvested, and double-encoded JSON escapes (\n$250.00)
    // harvested whilst US$333.00 and $1.2 million / $5k are ignored.
    let claude = [
        r#"{"type":"user","message":{"role":"user","content":"Assume $99,999 at 99%."}}"#,
        r#"{"type":"user","message":{"role":"user","content":[{"type":"text","text":"Still user prose $91,111."}]}}"#,
        r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"Draft $88,888"},{"type":"thinking","thinking":"Check $81,111"},{"type":"tool_use","id":"t_read","name":"Read","input":{"file_path":"/nonexistent/secret.txt","note":"$77,777"}},{"type":"tool_use","id":"t_write","name":"Write","input":{"file_path":"draft.md","content":"$44,444"}},{"type":"tool_use","id":"t_err","name":"Bash","input":{"command":"echo $55,555"}},{"type":"tool_use","id":"t_bad_name","name":"../../Read","input":{}}]}}"#,
        r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t_read","content":"Invoice total $1,100.00; US$333.00; cap $1.2 million; petty $5k."},{"type":"tool_result","tool_use_id":"t_write","content":"Wrote $44,444 to draft.md"},{"type":"tool_result","tool_use_id":"t_err","is_error":true,"content":"Error: $55,555"},{"type":"tool_result","tool_use_id":"t_bad_name","content":"Untrusted tool name $22,222"}]}}"#,
        r#"{"type":"user","toolUseResult":{"type":"create","filePath":"/tmp/draft.md","content":"$66,666"},"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t_read","content":[{"type":"text","text":"GST rate: 10%. Line:\\n$250.00"},{"type":"image","source":{"data":"$12,345"}}]}]}}"#,
    ]
    .join("\n")
        + "\n";
    std::fs::write(dir.path().join("claude.jsonl"), claude).unwrap();
    std::fs::write(dir.path().join("draft.md"), DRAFT).unwrap();
    let pass = gate(&["--facts-from", "claude.jsonl", "draft.md"]);
    assert!(!pass.stdout.contains(NO_FACTS));
    assert_eq!(
        pass.code,
        i32::from(EXIT_PASS),
        "{}{}",
        pass.stdout,
        pass.stderr
    );
    assert!(
        pass.stdout
            .contains("facts check: $1,100 is equal in amount to fact 'transcript line 4 (Read)'"),
        "{}",
        pass.stdout
    );

    // Prose/Write/error amounts and strict rounding or unshown sums are still flagged for review.
    for (label, replacement) in [
        ("user_prose", "- Claim $99,999."),
        ("assistant_prose", "- Claim $88,888."),
        ("tool_input", "- Claim $77,777."),
        ("tool_use_result", "- Claim $66,666."),
        ("errored_result", "- Claim $55,555."),
        ("write_tool", "- Claim $44,444."),
        ("bad_tool_name", "- Claim $22,222."),
        ("foreign_currency", "- Claim $333.00."),
        ("scale_prefix", "- Claim $1.2."),
        ("unshown_sum", "- Combined $1,350.00."),
    ] {
        let draft = DRAFT.replace("- None identified.", replacement);
        std::fs::write(dir.path().join("bad.md"), draft).unwrap();
        let rev = gate(&["--facts-from", "claude.jsonl", "--json", "bad.md"]);
        assert_eq!(
            rev.code,
            i32::from(EXIT_REVIEW),
            "{label}: {}{}",
            rev.stdout,
            rev.stderr
        );
        assert!(
            rev.stdout.contains("FACT_MISMATCH"),
            "{label}: {}",
            rev.stdout
        );
    }

    // Codex rollout + exec --json transcript formats.
    let codex = [
        r#"{"type":"session_meta","payload":{"id":"t1","cwd":"/nonexistent"}}"#,
        r#"{"type":"event_msg","payload":{"type":"token_count","rate_limits":{"primary":{"used_percent":52.0}}}}"#,
        r#"{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"User $99,999"}]}}"#,
        r#"{"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Assistant $88,888"}]}}"#,
        r#"{"type":"response_item","payload":{"type":"function_call","name":"exec","call_id":"c1","arguments":"{\"cmd\":\"$77,777\"}"}}"#,
        r#"{"type":"response_item","payload":{"type":"custom_tool_call","name":"apply_patch","call_id":"c2","input":"+$66,666"}}"#,
        r#"{"type":"response_item","payload":{"type":"function_call_output","call_id":"c1","output":"Invoice $1,100.00"}}"#,
        r#"{"type":"response_item","payload":{"type":"custom_tool_call_output","call_id":"c2","output":"Patched +$66,666"}}"#,
        r#"{"type":"item.completed","item":{"id":"i1","type":"command_execution","command":"echo $55,555","aggregated_output":"Rate 10%","exit_code":0,"status":"completed"}}"#,
        r#"{"type":"item.completed","item":{"id":"i2","type":"command_execution","command":"fail","aggregated_output":"Fail $44,444","exit_code":1,"status":"failed"}}"#,
        r#"{"type":"item.completed","item":{"id":"i3","type":"mcp_tool_call","tool":"read_resource","arguments":{"q":"$33,333"},"result":{"content":[{"type":"text","text":"Credit $200.50"}]},"error":null,"status":"completed"}}"#,
        r#"{"type":"item.completed","item":{"id":"i4","type":"agent_message","text":"Done $11,111"}}"#,
    ]
    .join("\n")
        + "\n";
    std::fs::write(dir.path().join("codex.jsonl"), codex).unwrap();
    let codex_draft = DRAFT.replace("- None identified.", "- Credit $200.50 at 10%.");
    std::fs::write(dir.path().join("codex_ok.md"), codex_draft).unwrap();
    let ok = gate(&["--facts-from", "codex.jsonl", "codex_ok.md"]);
    assert_eq!(ok.code, i32::from(EXIT_PASS), "{}{}", ok.stdout, ok.stderr);

    // Strict rounding refusal intact: $200 instead of $200.50 asks for review.
    let rounded = DRAFT.replace("- None identified.", "- Credit $200.");
    std::fs::write(dir.path().join("rounded.md"), rounded).unwrap();
    let rev = gate(&["--facts-from", "codex.jsonl", "rounded.md"]);
    assert_eq!(
        rev.code,
        i32::from(EXIT_REVIEW),
        "{}{}",
        rev.stdout,
        rev.stderr
    );

    // Combine cleanly with --facts: overlapping $1,100 keeps explicit name without ambiguity.
    std::fs::write(dir.path().join("facts.json"), FACTS).unwrap();
    let both = gate(&[
        "--facts",
        "facts.json",
        "--facts-from",
        "codex.jsonl",
        "codex_ok.md",
    ]);
    assert_eq!(
        both.code,
        i32::from(EXIT_PASS),
        "{}{}",
        both.stdout,
        both.stderr
    );
    assert!(
        both.stdout.contains(&format!("  note: {NAMED}\n")),
        "{}",
        both.stdout
    );
    assert!(!both.stdout.contains("ambiguous"), "{}", both.stdout);

    // Missing, directory, non-UTF-8 and malformed JSONL exit 2 cleanly.
    std::fs::write(
        dir.path().join("bad.jsonl"),
        "{\"type\":\"user\"}\n{not json\n",
    )
    .unwrap();
    std::fs::write(dir.path().join("array.jsonl"), "[1, 2]\n").unwrap();
    std::fs::write(dir.path().join("dup.jsonl"), "{\"a\":1,\"a\":2}\n").unwrap();
    std::fs::write(
        dir.path().join("bom.jsonl"),
        "\u{feff}{\"type\":\"user\"}\n",
    )
    .unwrap();
    let deep_jsonl = format!(
        "{}{}\"$999\"{}}}\n",
        r#"{"type":"tool_result","tool_use_id":"t1","content":"#,
        "[".repeat(600),
        "]".repeat(600)
    );
    std::fs::write(dir.path().join("deep.jsonl"), deep_jsonl).unwrap();
    std::fs::write(dir.path().join("bytes.jsonl"), b"\xff\xfe\n").unwrap();
    std::fs::create_dir(dir.path().join("dir.jsonl")).unwrap();
    for bad in [
        "absent.jsonl",
        "bad.jsonl",
        "array.jsonl",
        "dup.jsonl",
        "bom.jsonl",
        "deep.jsonl",
        "bytes.jsonl",
        "dir.jsonl",
    ] {
        let out = gate(&["--facts-from", bad, "draft.md"]);
        assert_eq!(
            out.code,
            i32::from(EXIT_COULD_NOT_RUN),
            "{bad}: {}{}",
            out.stdout,
            out.stderr
        );
        assert!(
            out.stderr.starts_with("gate: facts-from file: "),
            "{bad}: {}",
            out.stderr
        );
        assert!(out.stdout.is_empty(), "{bad}: {}", out.stdout);
    }

    // Empty transcript (S-146: no reading tools called) runs facts check and flags draft amounts.
    std::fs::write(dir.path().join("empty.jsonl"), "\n   \n").unwrap();
    let empty = gate(&["--facts-from", "empty.jsonl", "draft.md"]);
    assert_eq!(
        empty.code,
        i32::from(EXIT_REVIEW),
        "{}{}",
        empty.stdout,
        empty.stderr
    );
    assert!(
        empty
            .stdout
            .contains("facts check: $1,100, $100.00, $100 not"),
        "{}",
        empty.stdout
    );

    // Combine cleanly with --client-context even without --facts.
    std::fs::write(dir.path().join("ctx.json"), TWO_SPOUSE_CONTEXT).unwrap();
    let joint_jsonl = [
        r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"t_joint","name":"Read","input":{}}]}}"#,
        r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t_joint","content":"Joint net rental $18,400.00 at 50% share; salary $82,500.00."}]}}"#,
    ]
    .join("\n")
        + "\n";
    std::fs::write(dir.path().join("joint.jsonl"), joint_jsonl).unwrap();
    let clean = DRAFT
        .replace(
            "Invoice total $1,100 including GST.",
            "Spouse A salary $82,500.00; joint rental net income $18,400.00 at 50% share.",
        )
        .replace("$1,100 / 11 = $100.00", "$18,400.00 * 50% = $9,200.00")
        .replace("GST of $100", "Rental share $9,200.00");
    std::fs::write(dir.path().join("clean_joint.md"), clean).unwrap();
    let ctx_ok = gate(&[
        "--facts-from",
        "joint.jsonl",
        "--client-context",
        "ctx.json",
        "clean_joint.md",
    ]);
    assert_eq!(
        ctx_ok.code,
        i32::from(EXIT_PASS),
        "{}{}",
        ctx_ok.stdout,
        ctx_ok.stderr
    );
}

#[test]
fn facts_from_handles_edge_shapes_tool_bounds_and_merge_combinations() {
    let long_name = "t".repeat(129);
    let deep_ok = format!(
        "{}{}\"$108.00\"{}}}}}\n",
        r#"{"type":"tool_result","tool_use_id":"s1","content":{"structuredContent":"#,
        "[".repeat(480),
        "]".repeat(480)
    );
    let unicode_prose = "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"Line\u{2028}break\u{2029}next\u{0085}$748\"}]}}";
    let unicode_tool = "{\"type\":\"tool_result\",\"tool_use_id\":\"s1\",\"content\":\"ok\u{2028}$107.00\u{2029}next\u{0085}$109.00\"}";
    let transcript = [
        // Top-level stream-json tool_use & tool_result, canonical read-only/shell tools, invalid names and non-string name.
        r#"{"type":"tool_use","id":"s1","name":"read_file","input":{"id":"$111"}}"#,
        r#"{"type":"tool_use","id":"s2","name":"mcp__fs__write_file","input":{}}"#,
        r#"{"type":"tool_use","id":"s3","name":123}"#,
        r#"{"type":"tool_use","id":"s4","name":"bad..tool"}"#,
        &format!(r#"{{"type":"tool_use","id":"s5","name":"{long_name}"}}"#),
        r#"{"type":"tool_use","id":"","name":"Read"}"#,
        r#"{"type":"tool_use","id":"w_colon","name":"fs:write_file"}"#,
        r#"{"type":"tool_use","id":"w_dot","name":"fs.edit_file"}"#,
        r#"{"type":"tool_use","id":"w_mix","name":"mcp__v1.srv__fs:apply_patch"}"#,
        r#"{"type":"tool_use","id":"ro_view","name":"view_file"}"#,
        r#"{"type":"tool_use","id":"ro_res","name":"read_resource"}"#,
        r#"{"type":"tool_use","id":"ro_bash","name":"Bash"}"#,
        // Blocker B1: duplicate call IDs (Write->Read, Read->result->Write, Codex function/custom, cross-format).
        r#"{"type":"tool_use","id":"dup_wr","name":"Write"}"#,
        r#"{"type":"tool_use","id":"dup_wr","name":"Read"}"#,
        r#"{"type":"tool_use","id":"dup_rw","name":"Read"}"#,
        r#"{"type":"tool_result","tool_use_id":"dup_rw","content":"Skip early read before later reuse $730"}"#,
        r#"{"type":"tool_use","id":"dup_rw","name":"Write"}"#,
        r#"{"type":"tool_result","tool_use_id":"dup_rw","content":"Skip late dup result $729"}"#,
        r#"{"type":"tool_result","tool_use_id":"dup_wr","content":"Skip write-then-read dup $731"}"#,
        r#"{"type":"response_item","payload":{"type":"function_call","call_id":"dup_fc","name":"read_file","arguments":"{}"}}"#,
        r#"{"type":"response_item","payload":{"type":"custom_tool_call","call_id":"dup_fc","name":"apply_patch","input":"x"}}"#,
        r#"{"type":"response_item","payload":{"type":"function_call_output","call_id":"dup_fc","output":"Skip dup fc $728"}}"#,
        r#"{"type":"response_item","payload":{"type":"custom_tool_call_output","call_id":"dup_fc","output":"Skip dup custom $727"}}"#,
        r#"{"type":"tool_use","id":"dup_cross","name":"Read"}"#,
        r#"{"type":"response_item","payload":{"type":"function_call","call_id":"dup_cross","name":"Bash","arguments":"{}"}}"#,
        r#"{"type":"tool_result","tool_use_id":"dup_cross","content":"Skip cross tool_result $726"}"#,
        r#"{"type":"response_item","payload":{"type":"function_call_output","call_id":"dup_cross","output":"Skip cross function_call_output $725"}}"#,
        // Blocker B2: fail-closed non-canonical, mutating, namespaced, exec and unrecognised tools.
        r#"{"type":"tool_use","id":"bad_get_cancel","name":"mcp__xero__get_or_cancel_invoice"}"#,
        r#"{"type":"tool_use","id":"bad_mcp_exec","name":"mcp__xero__exec"}"#,
        r#"{"type":"tool_use","id":"bad_get_inv","name":"mcp__xero__get_invoice"}"#,
        r#"{"type":"tool_use","id":"bad_get_tax","name":"get-tax"}"#,
        r#"{"type":"tool_use","id":"bad_del","name":"mcp__fs__delete_file"}"#,
        r#"{"type":"tool_use","id":"bad_post","name":"post_journal"}"#,
        r#"{"type":"tool_use","id":"bad_upd","name":"mcp__xero__update_invoice"}"#,
        r#"{"type":"tool_use","id":"bad_create","name":"create_invoice"}"#,
        r#"{"type":"tool_use","id":"bad_unknown","name":"unknown_tool"}"#,
        r#"{"type":"tool_result","tool_use_id":"ro_view","content":"View builtin $110.00"}"#,
        r#"{"type":"tool_result","tool_use_id":"ro_res","content":"Resource read_resource $112.00"}"#,
        r#"{"type":"tool_result","tool_use_id":"ro_bash","content":"Shell Bash $113.00"}"#,
        r#"{"type":"tool_result","tool_use_id":"bad_get_cancel","content":"Skip get_or_cancel_invoice $712"}"#,
        r#"{"type":"tool_result","tool_use_id":"bad_mcp_exec","content":"Skip mcp__xero__exec $711"}"#,
        r#"{"type":"tool_result","tool_use_id":"bad_get_inv","content":"Skip get_invoice $710"}"#,
        r#"{"type":"tool_result","tool_use_id":"bad_get_tax","content":"Skip get-tax $709"}"#,
        r#"{"type":"tool_result","tool_use_id":"bad_del","content":"Skip delete_file $708"}"#,
        r#"{"type":"tool_result","tool_use_id":"bad_post","content":"Skip post_journal $707"}"#,
        r#"{"type":"tool_result","tool_use_id":"bad_upd","content":"Skip tool_use update_invoice $723"}"#,
        r#"{"type":"tool_result","tool_use_id":"bad_create","content":"Skip create_invoice $718"}"#,
        r#"{"type":"tool_result","tool_use_id":"bad_unknown","content":"Skip unknown_tool $716"}"#,
        r#"{"type":"tool_result","tool_use_id":"s1","content":{"content":[{"type":"text","text":"Alpha $101.00; \\r$102.00; \\t$103.00; $$104; a1$105; x10%; $101.00; \\n13.5% \\r14.5% \\t15.5%; $0 and $0.00"},{"type":"audio","data":"$999"},{"type":"resource_link","uri":"file:///$888"},null,42],"structuredContent":{"nested":[{"val":"$106.00"},true,null],"bad_err":{"isError":true,"error":"Failed $747"},"bad_status":{"status":"FAILED","text":"$746"},"bad_exit":{"exitCode":1,"text":"$745"},"bad_media":{"type":"image","text":"$744"}},"structured_content":{"rate":"12.5%"}}}"#,
        r#"{"type":"tool_result","tool_use_id":"s1","content":null,"output":"Fallback tool $402.00"}"#,
        unicode_prose,
        unicode_tool,
        deep_ok.trim_end(),
        r#"{"type":"tool_result","tool_use_id":"s2","content":"Skip mcp write $777"}"#,
        r#"{"type":"tool_result","tool_use_id":"w_colon","content":"Skip colon write $740"}"#,
        r#"{"type":"tool_result","tool_use_id":"w_dot","content":"Skip dot write $739"}"#,
        r#"{"type":"tool_result","tool_use_id":"w_mix","content":"Skip mix write $738"}"#,
        r#"{"type":"tool_result","tool_use_id":"s3","content":"Skip non-string name $776"}"#,
        r#"{"type":"tool_result","tool_use_id":"s4","content":"Skip dotdot name $775"}"#,
        r#"{"type":"tool_result","tool_use_id":"s5","content":"Skip long name $774"}"#,
        // Missing, null, non-string, empty and unknown tool_use_id all fail closed.
        r#"{"type":"tool_result","content":"Skip omitted id $758"}"#,
        r#"{"type":"tool_result","tool_use_id":null,"content":"Skip null id $757"}"#,
        r#"{"type":"tool_result","tool_use_id":123,"content":"Skip int id $756"}"#,
        r#"{"type":"tool_result","tool_use_id":"","content":"Skip empty id $755"}"#,
        r#"{"type":"tool_result","tool_use_id":"prior_write_id","content":"Skip unknown id $754"}"#,
        // Failed statuses, exitCode and inner failures.
        r#"{"type":"tool_result","tool_use_id":"s1","status":"FAILED","content":"Skip failed status $773"}"#,
        r#"{"type":"tool_result","tool_use_id":"s1","status":"ERROR","content":"Skip ERROR status $737"}"#,
        r#"{"type":"tool_result","tool_use_id":"s1","status":"cancelled","content":"Skip cancelled $736"}"#,
        r#"{"type":"tool_result","tool_use_id":"s1","status":"aborted","content":"Skip aborted $735"}"#,
        r#"{"type":"tool_result","tool_use_id":"s1","status":"timeout","content":"Skip timeout $734"}"#,
        r#"{"type":"tool_result","tool_use_id":"s1","exitCode":2,"content":"Skip exitCode $741"}"#,
        r#"{"type":"tool_result","tool_use_id":"s1","content":{"isError":true,"text":"Skip inner isError $772"}}"#,
        r#"{"type":"tool_result","tool_use_id":"s1","content":{"exit_code":2,"text":"Skip inner exit_code $771"}}"#,
        r#"{"type":"tool_result","tool_use_id":"s1"}"#,
        // Assistant non-array / missing message, user non-tool_result.
        r#"{"type":"assistant","message":"bad"}"#,
        r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Ignore $770"}]}}"#,
        r#"{"type":"user","message":{"content":[{"type":"text","text":"Ignore $769"}]}}"#,
        // Codex response_item edge cases.
        r#"{"type":"response_item"}"#,
        r#"{"type":"response_item","payload":{"type":"custom_tool_call","call_id":"cc1","name":"read_file","input":"$768"}}"#,
        r#"{"type":"response_item","payload":{"type":"custom_tool_call_output","call_id":"cc1","output":[{"type":"input_text","text":"Beta $201.00"},123]}}"#,
        r#"{"type":"response_item","payload":{"type":"custom_tool_call_output","call_id":"cc1","status":"error","output":"Skip $767"}}"#,
        r#"{"type":"response_item","payload":{"type":"custom_tool_call","call_id":"cc_lookup","name":"lookup_tax","input":"q"}}"#,
        r#"{"type":"response_item","payload":{"type":"custom_tool_call_output","call_id":"cc_lookup","output":"Skip custom lookup_tax $706"}}"#,
        r#"{"type":"response_item","payload":{"type":"custom_tool_call","call_id":"cc_exec_sql","name":"exec_sql","input":"SELECT 1"}}"#,
        r#"{"type":"response_item","payload":{"type":"custom_tool_call_output","call_id":"cc_exec_sql","output":"Skip exec_sql $724"}}"#,
        r#"{"type":"response_item","payload":{"type":"function_call","call_id":"fc_w","name":"ledger_write","arguments":"$766"}}"#,
        r#"{"type":"response_item","payload":{"type":"function_call_output","call_id":"fc_w","output":"Skip ledger_write $766"}}"#,
        r#"{"type":"response_item","payload":{"type":"function_call_output","call_id":"unknown_call","output":"Skip unknown call $753"}}"#,
        r#"{"type":"response_item","payload":{"type":"function_call_output","output":"Skip omitted call $752"}}"#,
        // Codex item.completed edge cases.
        r#"{"type":"item.completed"}"#,
        r#"{"type":"item.completed","item":{"type":"command_execution","aggregated_output":null,"output":"Fallback cmd $302.00","status":"completed","exit_code":0}}"#,
        r#"{"type":"item.completed","item":{"type":"command_execution","output":"Gamma $301.00","status":"completed","exit_code":0}}"#,
        r#"{"type":"item.completed","item":{"type":"command_execution","status":"completed","exit_code":0}}"#,
        r#"{"type":"item.completed","item":{"type":"command_execution","output":"Skip in_progress $765","status":"in_progress"}}"#,
        r#"{"type":"item.completed","item":{"type":"command_execution","output":"Skip omitted status $743"}}"#,
        r#"{"type":"item.completed","item":{"type":"command_execution","output":"Skip null status $742","status":null}}"#,
        r#"{"type":"item.completed","item":{"type":"mcp_tool_call","tool":"read_file","result":{"output":"Delta $401.00","exit_code":0},"error":null,"status":"completed"}}"#,
        r#"{"type":"item.completed","item":{"type":"mcp_tool_call","tool":"Write","result":"Skip write $764","error":null,"status":"completed"}}"#,
        r#"{"type":"item.completed","item":{"type":"mcp_tool_call","tool":"fs:write_file","result":"Skip colon mcp $733","error":null,"status":"completed"}}"#,
        r#"{"type":"item.completed","item":{"type":"mcp_tool_call","tool":"mcp__xero__get_or_cancel_invoice","result":"Skip mcp get_or_cancel_invoice $705","error":null,"status":"completed"}}"#,
        r#"{"type":"item.completed","item":{"type":"mcp_tool_call","tool":"mcp__xero__exec","result":"Skip mcp__xero__exec $704","error":null,"status":"completed"}}"#,
        r#"{"type":"item.completed","item":{"type":"mcp_tool_call","tool":"exec","result":"Skip mcp bare exec $703","error":null,"status":"completed"}}"#,
        r#"{"type":"item.completed","item":{"type":"mcp_tool_call","tool":"Bash","result":"Skip mcp bare Bash $702","error":null,"status":"completed"}}"#,
        r#"{"type":"item.completed","item":{"type":"mcp_tool_call","tool":"mcp__xero__get_invoice","result":"Skip mcp get_invoice $701","error":null,"status":"completed"}}"#,
        r#"{"type":"item.completed","item":{"type":"mcp_tool_call","tool":"lookup_tax","result":"Skip mcp lookup_tax $700","error":null,"status":"completed"}}"#,
        r#"{"type":"item.completed","item":{"type":"mcp_tool_call","tool":"get-tax","result":"Skip mcp get-tax $699","error":null,"status":"completed"}}"#,
        r#"{"type":"item.completed","item":{"type":"mcp_tool_call","tool":"exec_sql","result":"Skip mcp exec_sql $698","error":null,"status":"completed"}}"#,
        r#"{"type":"item.completed","item":{"type":"mcp_tool_call","tool":"create_invoice","result":"Skip mcp create_invoice $697","error":null,"status":"completed"}}"#,
        r#"{"type":"item.completed","item":{"type":"mcp_tool_call","tool":"mcp__xero__update_invoice","result":"Skip mcp update_invoice $722","error":null,"status":"completed"}}"#,
        r#"{"type":"item.completed","item":{"type":"mcp_tool_call","tool":"mcp__fs__delete_file","result":"Skip mcp delete_file $721","error":null,"status":"completed"}}"#,
        r#"{"type":"item.completed","item":{"type":"mcp_tool_call","tool":"mcp__xero__get_or_update","result":"Skip mcp get_or_update $720","error":null,"status":"completed"}}"#,
        r#"{"type":"item.completed","item":{"type":"mcp_tool_call","tool":"mcp__srv__getDelete","result":"Skip mcp getDelete $719","error":null,"status":"completed"}}"#,
        r#"{"type":"item.completed","item":{"type":"mcp_tool_call","tool":"post_journal","result":"Skip mcp post_journal $717","error":null,"status":"completed"}}"#,
        r#"{"type":"item.completed","item":{"type":"mcp_tool_call","tool":"unknown_tool","result":"Skip mcp unknown_tool $713","error":null,"status":"completed"}}"#,
        r#"{"type":"item.completed","item":{"type":"mcp_tool_call","tool":"get_","result":"Skip mcp empty tail $715","error":null,"status":"completed"}}"#,
        r#"{"type":"item.completed","item":{"type":"mcp_tool_call","tool":"get","result":"Skip mcp single verb $714","error":null,"status":"completed"}}"#,
        r#"{"type":"item.completed","item":{"type":"mcp_tool_call","result":"Skip omitted mcp tool $751","error":null,"status":"completed"}}"#,
        r#"{"type":"item.completed","item":{"type":"mcp_tool_call","tool":123,"result":"Skip int mcp tool $750","error":null,"status":"completed"}}"#,
        r#"{"type":"item.completed","item":{"type":"mcp_tool_call","tool":null,"result":"Skip null mcp tool $749","error":null,"status":"completed"}}"#,
        r#"{"type":"item.completed","item":{"type":"mcp_tool_call","tool":"read_file","error":"boom","result":"Skip err $763","status":"completed"}}"#,
        r#"{"type":"item.completed","item":{"type":"mcp_tool_call","tool":"read_file","result":null,"status":"completed"}}"#,
        r#"{"type":"item.completed","item":{"type":"mcp_tool_call","tool":"read_file","status":"completed"}}"#,
        r#"{"type":"item.completed","item":{"type":"file_change","path":"a.md","status":"completed","changes":"$732"}}"#,
        r#"{"type":"unknown_event","note":"$762"}"#,
    ]
    .join("\n");

    let harvested = load_facts_from(&transcript).unwrap();
    let check_text = "- $101.00, $102.00, $103.00, 13.5%, 14.5%, 15.5%, $0, $106.00, 12.5%, $402.00, $107.00, $109.00, $108.00, $110.00, $112.00, $113.00, $201.00, $302.00, $301.00, $401.00.";
    let mut report = check(check_text, &conclusions());
    check_facts(check_text, &harvested, &mut report);
    assert!(
        starting(&report.reviews, "facts check:").is_empty(),
        "harvested amounts should pass: {:?}",
        report.reviews
    );

    // Every skipped/prohibited amount must ask for review.
    for skipped in [
        "$104", "$105", "10%", "$999", "$888", "$777", "$776", "$775", "$774", "$773", "$772",
        "$771", "$770", "$769", "$768", "$767", "$766", "$765", "$764", "$763", "$762", "$758",
        "$757", "$756", "$755", "$754", "$753", "$752", "$751", "$750", "$749", "$748", "$747",
        "$746", "$745", "$744", "$743", "$742", "$741", "$740", "$739", "$738", "$737", "$736",
        "$735", "$734", "$733", "$732", "$731", "$730", "$729", "$728", "$727", "$726", "$725",
        "$724", "$723", "$722", "$721", "$720", "$719", "$718", "$717", "$716", "$715", "$714",
        "$713", "$712", "$711", "$710", "$709", "$708", "$707", "$706", "$705", "$704", "$703",
        "$702", "$701", "$700", "$699", "$698", "$697", "$111",
    ] {
        let mut r = check(skipped, &conclusions());
        check_facts(skipped, &harvested, &mut r);
        assert_eq!(
            starting(&r.reviews, "facts check:").len(),
            1,
            "{skipped} should not be harvested: {:?}",
            r.reviews
        );
    }

    // Over-deep JSON fails cleanly at parse time with an exit-2 error.
    let too_deep = format!(
        "{}{}\"$1\"{}}}",
        r#"{"type":"tool_result","tool_use_id":"s1","content":"#,
        "[".repeat(500),
        "]".repeat(500)
    );
    assert!(load_facts_from(&too_deep).is_err());

    // merge_facts covers all combinations including ambiguous explicit facts + duplicate transcript amount.
    assert!(merge_facts(None, None).is_none());
    let explicit = load_facts(r#"{"facts":{"a":"$101.00","b":"101"}}"#).unwrap();
    let only_exp = merge_facts(Some(explicit), None).unwrap();
    assert_eq!(only_exp.len(), 2);
    let only_tx = merge_facts(None, Some(harvested.clone())).unwrap();
    assert_eq!(only_tx.len(), harvested.len());
    let explicit = load_facts(r#"{"facts":{"a":"$101.00","b":"101"}}"#).unwrap();
    let merged = merge_facts(Some(explicit), Some(harvested)).unwrap();
    assert_eq!(merged.len(), 21);

    let mut amb_report = check("$101.00 and $201.00", &conclusions());
    check_facts("$101.00 and $201.00", &merged, &mut amb_report);
    assert!(
        amb_report
            .notes
            .iter()
            .any(|n| n.contains("2 facts, 'a' and 'b'; ambiguous")),
        "{:?}",
        amb_report.notes
    );

    // Help text documents --facts-from.
    let dir = tempfile::tempdir().unwrap();
    let help = run_in(dir.path(), &["gate", "--help"], false);
    assert_eq!(help.code, 0, "{}", help.stderr);
    assert!(help.stdout.contains("--facts-from"), "{}", help.stdout);
}

#[test]
fn the_facts_from_check_only_adds_its_own_findings() {
    let transcript = [
        r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"t1","name":"Read","input":{}}]}}"#,
        r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":"Invoice total $1,100"}]}}"#,
    ]
    .join("\n");
    let facts = load_facts_from(&transcript).unwrap();
    only_adds_its_own_findings("facts check:", |text| {
        let mut report = check(text, &conclusions());
        check_facts(text, &facts, &mut report);
        report
    });
}

#[test]
fn sub_cent_and_whole_dollar_truncations_block_and_exact_flag_separates_rounding() {
    let cases = [
        ("$100.00 + $0.009 = $100.00", false, false, "100.009"),
        ("$100.00 + $0.006 = $100.00", false, false, "100.006"),
        ("-$100.00 - $0.009 = -$100.00", false, false, "-100.009"),
        ("$100 + $0.99 = $100", false, false, "100.99"),
        ("$500 / 3 = $166.66", false, false, "166.67"),
        ("$500 / 3 = $166.67", true, false, "166.67"),
        ("2 / 3 = 66.6%", false, false, "66.67%"),
        ("2 / 3 = 66.7%", true, false, "66.67%"),
        ("$100.00 + $0.005 = $100.00", true, false, "100.005"),
        ("$100.00 + $0.005 = $100.01", true, false, "100.005"),
        ("$100.00 + $0.004 = $100.00", true, false, "100.004"),
        ("$120,000 x 12% = $14,400", true, true, "14400.00"),
        ("100 / 3 = 33.33 + 0 = 33", true, false, "33.33"),
        ("100 / 3 = 10 + 23.33 = 33.33", true, false, "33.33"),
        (
            "$100.00 + $0.009 = $100.00 + $10.00 = $110.00",
            false,
            false,
            "100.009",
        ),
        ("2 + 3 = 1 + 4 = 5", true, true, "5.00"),
    ];
    for (text, matches, exact, computed) in cases {
        let found = calculations(text);
        assert_eq!(found.len(), 1, "{text}");
        assert_eq!(found[0].matches, matches, "{text}: {}", found[0].computed);
        assert_eq!(found[0].exact, exact, "{text}");
        assert_eq!(found[0].computed, computed, "{text}");
    }
}

#[test]
fn gate_json_emits_exact_flag_and_blocks_truncated_facts_laundering() {
    let facts = r#"{"facts": {"base": "$100.00", "adj": "$0.009"}}"#;
    let report = with_facts("$100.00 + $0.009 = $100.00\nTotal $100.00.", facts);
    assert_eq!(report.verdict(), ("BLOCK", EXIT_BLOCK));
    assert!(
        report
            .blocks
            .iter()
            .any(|b| b.contains("computes to 100.009")),
        "{:?}",
        report.blocks
    );

    let dir = tempfile::tempdir().expect("tempdir for gate --json fixture");
    let draft = DRAFT.replace(
        "- None identified.",
        "- Exact: $100 + $50 = $150.\n- Rounded: 100 / 3 = 33.33.",
    );
    let draft_path = dir.path().join("draft.md");
    std::fs::write(&draft_path, draft).expect("write draft fixture");
    let draft_str = draft_path
        .to_str()
        .expect("draft fixture path is valid UTF-8");
    let res = run_in(&repo_root(), &["gate", "--json", draft_str], false);
    assert_eq!(res.code, i32::from(EXIT_PASS), "{}", res.stderr);
    let parsed = pyjson::loads(&res.stdout).expect("gate --json emits valid JSON");
    let Some(pyjson::Json::Array(calcs)) = parsed.get("calculations") else {
        panic!(
            "expected calculations array, got {:?}",
            parsed.get("calculations")
        );
    };
    assert_eq!(calcs.len(), 3);
    assert_eq!(calcs[0].get("matches"), Some(&pyjson::Json::Bool(true)));
    assert_eq!(calcs[0].get("exact"), Some(&pyjson::Json::Bool(true)));
    assert_eq!(calcs[1].get("matches"), Some(&pyjson::Json::Bool(true)));
    assert_eq!(calcs[1].get("exact"), Some(&pyjson::Json::Bool(true)));
    assert_eq!(calcs[2].get("matches"), Some(&pyjson::Json::Bool(true)));
    assert_eq!(calcs[2].get("exact"), Some(&pyjson::Json::Bool(false)));
}
