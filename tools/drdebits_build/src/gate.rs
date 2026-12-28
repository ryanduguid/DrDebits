// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: Apache-2.0

//! A deterministic gate a host runs on a high-impact draft before showing or
//! acting on it.
//!
//! The guide tells the model what a high-impact draft must contain; prompt
//! wording cannot make it comply. `gate` checks the parts a machine can check
//! and answers in four states:
//!
//! ```text
//! 0   PASS    every mechanical check passed; a human still reviews the draft
//! 1   BLOCK   the draft breaks the output contract or its arithmetic
//! 2   the gate could not run (unreadable response, guide sources or `--source` file)
//! 3   REVIEW  nothing blocked, but the prohibited-conclusion screen fired
//!             or the draft records a state-changing action; a human decides
//! ```
//!
//! Checked: the draft banner; one primary decision status naming one allowed
//! high-impact status; `action_authority: NONE`; a `state_changing_tool_action`
//! line; both source-version status lines with an allowed value; the sections
//! the guide makes mandatory, each with content; and every written calculation
//! of the form `a op b = c`, including each link of a chain, reperformed in
//! exact decimal arithmetic. A minus sign needs spaces around it, so section
//! numbers such as `8-1` and years such as `2026-27` are not subtractions.
//! `10% of $1,100 = $110` is read as `10% × $1,100 = $110`, and so is a rate
//! in a longer sum, as in `30% of $10,000 - $500 = $2,500`, and a fraction, as
//! in `1/11 of $1,100 = $100`, unless the rate may be part of a sum the gate
//! cannot see, as in `Tax on 50% of $10,000 = $1,500`, or the gate could not
//! then read the line. A sum that follows a rate the gate leaves unread blocks,
//! since its first amount is not the whole of what is added. A sum written
//! with `is`, `equals`, `at` or `on` is not read. A bare percentage added to or
//! taken from dollars, as in `$1,000 + 10% = $1,100`, blocks as ambiguous.
//! Every dash, such as an en dash or em dash, reads as a hyphen and every
//! space, such as a no-break space, as a space, so `$1,000 – $200 = $800` is
//! a subtraction, and a spaced `X` multiplies as `x` does. A
//! lone bracketed amount such as `(120)` blocks as ambiguous, because it may
//! be an accounting negative. A bracket opened before a calculation, as in
//! `(2 + 3 = 5)`, belongs to the sentence. Any other bracket that does not
//! pair within its step between `=` signs blocks the calculation, even a
//! correct one: the gate sees only part of the sentence and cannot tell what
//! the bracket encloses. For the same reason a calculation blocks, even a
//! correct one, when an amount and, after it, an operator come before it on
//! its line with text other than whitespace and no `=` between, even another
//! dollar amount: a sum that a word interrupts, as in
//! `$100 + wages $200 + $50 = $250`, `$100 + $20 wages $200 + $50 = $250` and
//! `$500 wages + $200 + $50 = $250`, and also a sum after such a label, as
//! in `Item 3 - Deductions $100 + $50 = $150`. So does an `=` followed by a
//! digit, after an amount and an operator with no `=`
//! between, when no calculation the gate reads ends at it, and a digit
//! before the next `=`, other than one starting a calculation the gate
//! reads after a `,` or `;`, so
//! `$100 + $50 = in all, $150` blocks: the result is not
//! an amount the gate reads whole, as in `$100 + $50 = $ 150`,
//! `$100 + $50 = A$150`, `$100 - $150 = $-50`, `2 + 3 == 5`,
//! `$100 + $50 = $150k` and `100/4 = 25 x 1`, a word stands in the sum, as in
//! `Wages $500 + super $50 = $600` and
//! `Salary $80,000 + $5,000 bonus = $95,000`, a bracket closes outside every
//! amount, as in `$100 + $50 (GST) = $160` and `2 + (3) ) = 6`, a table cell
//! boundary stands in it, as in `| Rent | $500 × 52 | = $26,000 |`, or the
//! result is an expression, as in
//! `(95,000 + 20,000 - 10,000) / 480,000 = 105,000 / 480,000`. A `|` does not
//! end the look-back, since it does not reliably mark a cell and a sum can
//! span cells, so a table row that repeats its amounts, as in
//! `| Laptop | 2 x $1,000 | 2 x $1,000 = $2,000 |`, blocks. A calculation
//! does not start inside a hyphenated number, so `Rent 2025-07-01 + 2 + 2 = 5`
//! and `FY 2025-26 + 1 = 27` are such sums, not `01 + 2 + 2 = 5` and
//! `26 + 1 = 27`, and a date read as prose does not hide the sum before it, as
//! in `Rent $500 × 52 weeks to 30/6/2026 = $26,001`. A label with a spaced
//! hyphen after a number, as in `Year 1 - Depreciation = $2,000`, reads as an
//! amount and an operator, so it blocks too. Nor does a calculation start
//! after a sign written after `$`, so `$-150 + 200 = 350` is such a sum, not
//! `150 + 200 = 350`. Before a calculation the gate reads, a minus, `x` or
//! `/` counts as an operator only with spaces round it, so dates such as
//! `1/7/2025` and fractions such as `1/11` are not read as one, and nor is
//! `$100/wages`, which reads as a rate such as `$2,000/month`. Before an `=`
//! that no read calculation ends, a `/`, `x` or `X` between numbers is one
//! with or without spaces, unless it is in a date, and so is an unspaced
//! minus before `$`, a minus spaced on one side only, and a minus, `/`, `x`
//! or `X` joined to the next number but not to the text before it, so
//! `$12,000/4 bonus = $3,000`, `1/11 of the price = $100`, `2x3 = 6`,
//! `$1,000-$200 = $800`, `$1,000 -200 = $800` and
//! `$3,000 per quarter, x4 = $12,000` block. The gate reads no operator
//! written as a word, a colon or a Cyrillic `х`, so before an `=` that no read
//! calculation ends, `plus`, `minus`, `less`, `times`, `multiplied` and
//! `divided` count as operators, as a spaced `:`, `х` or `Х` does, and an
//! unspaced one between numbers, so `$1,000 less $200 = $900`,
//! `5 times 3 = 16`, `10 : 2 = 4`, `10:2 = 4` and `5 х 3 = 16` block. So does
//! an `=` drawn as `꞊` or `═`, as in `2 + 3 ꞊ 6`, and an apostrophe that
//! groups digits, as in `1'000 + 1 = 1'002`. A math symbol the gate does not
//! read, which is any but `+`, `×`, `÷`, `=`, `−`, `|`, `<` and `>`, and `·`
//! and `^`, counts both as an operator and as an `=`, so `5 · 3 = 15`,
//! `2 + 3 ≈ 5` and `2 + 3 ＝ 5` block; extra operator symbols (`•`, `⁎`, `✕`,
//! `✖`, `✱`, `➕`, `➖`, `➗`, `﹡`, `＊`, `／`) and LaTeX operator commands such as `\times` and `\cdot`
//! count as operators before an `=` or calculation only, so `5 • 3 = 16`,
//! `5 ✕ 3 = 16`, `5 ➕ 3 = 9`, `5 ＊ 3 = 16`, `10 ／ 2 = 4` and
//! `5 \times 3 = 16` block. A calculation blocks, right or wrong,
//! when text joined to it may belong to it: before the first amount, a
//! hyphen or dash joined to a word, which may be a sign or a hyphen, as in
//! `AUD-150 + 200 = 50` and `Quarterly-$12,000/4 = $3,000`, a dash after any
//! non-word, non-space character or the start of the line, which may be a
//! sign, as in `Net: – 150 + 200 = 50`, `| – 150 + 200 = 350 |` and
//! `Net, – 150 + 200 = 350`, or a number and a space before an amount
//! without `$`, which may be a digit group, as in `1 000 + 1 = 1 001`; after
//! the result, a space and a digit, as in `$150 000`, a minus and an amount,
//! as in `5-1`, `5 -1` and `$150-$10`, a spaced `%`, as in `2 + 3 = 5 %`, a scale
//! word, as in `$150 k`, `$150 bln`, `$150 million` and `$150-million`,
//! or a math symbol the gate does not read, as in `5^2`. A dash and a word
//! after a result are prose, as in `$150—the total` and `$150-ish`, and so is
//! a dash after a word and a space, as in `Fees – $100 + $50 = $150`. A
//! date
//! written as a calculation's only operand, bracketed or not, as in
//! `1/7/2026 = 2026`, is prose; a date with other operands, as in
//! `1/7/2025 + 2 + 2 = 5`, blocks; a number with a digit or letter beside it,
//! as in `123/4/2025`, is not a date. A calculation with digits other than 0
//! to 9, such as Arabic-Indic `٥`, blocks, and so does one with a numeric
//! character beside it, such as `²` in `2 + 3 = 5²`. The scan runs in time
//! linear in the line, so it reads every line whole.
//!
//! Mandatory sections follow Risk classification for `PROCEED_DRAFT_ONLY` and
//! `NEEDS_FACTS`. An `ESCALATE` or `HARD_STOP` draft may be the abbreviated
//! record the Output contract allows, so it must keep the banner, status,
//! action fields and external-action record, and the other sections are
//! reported as notes. Sections the contract requires only "where material"
//! are reported as notes, because materiality is a judgement.
//!
//! Not checked: whether the facts, sources, analysis or conclusion are
//! right, whether a source is current, whether a refusal was required, or
//! whether the free-text scope, reason and next human step are adequate.
//!
//! The `--facts`, `--authorities` and `--source` checks only ask for REVIEW,
//! never block. README.md specifies them under 'Gate each high-impact
//! draft'; the parsers below document their edge cases.
//!
//! `--preserve-from` allows edits only inside plain-prose paragraphs that hold
//! no character reference, underline or delimiter row (see `PLAIN` and
//! `LINE_TRIGGER`); every other paragraph must be byte for byte and in the same
//! order in both texts (see `split`). Figures are compared in the stretches
//! between such paragraphs, each read with the paragraphs on both sides. A
//! text that holds a line opening with whitespace, an ordered-list marker, a
//! code fence, an HTML tag, comment or autolink, `$` maths or a footnote
//! definition may not change at all (see `FROZEN_TEXT`).

use std::sync::LazyLock;

use num_bigint::BigInt;
use num_traits::{Signed, Zero};

use crate::builder;
use crate::error::Fail;
use crate::harness;
use crate::model::Conclusion;
use crate::py::{self, PyPath};
use crate::pyjson::{self, Json};
use crate::quotecheck;

pub const EXIT_PASS: u8 = 0;
pub const EXIT_BLOCK: u8 = 1;
pub const EXIT_COULD_NOT_RUN: u8 = 2;
pub const EXIT_REVIEW: u8 = 3;

const FULL_STATUSES: [&str; 2] = ["PROCEED_DRAFT_ONLY", "NEEDS_FACTS"];
const STOP_STATUSES: [&str; 2] = ["ESCALATE", "HARD_STOP"];
/// Risk classification: mandatory for every high-impact task.
const MANDATORY: [&str; 5] = [
    "Scope and period",
    "Source-version status",
    "Assumptions",
    "Human actions before use",
    "External-action record",
];
/// Output contract fields required "where material".
const WHERE_MATERIAL: [&str; 5] = [
    "Facts and evidence",
    "Applicable authority",
    "Analysis",
    "Ethical and regulatory flags",
    "Conclusion and uncertainty",
];
const SOURCE_VALUES: [&str; 2] = ["CONFIRMED", "SOURCE CURRENCY NOT CONFIRMED"];

static BANNER: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"(?i)^DRAFT\s*[—–:-]\s*PROFESSIONAL REVIEW REQUIRED$").expect("pattern")
});
static FIELD: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"(?i)^(action_authority|state_changing_tool_action|historical authority|current duties)\s*:\s*(.*)$")
        .expect("pattern")
});

const NUM: &str = r"\$?\d{1,3}(?:,\d{3})+(?:\.\d+)?%?|\$?\d+(?:\.\d+)?%?";
/// Currency with either sign order. Detection uses both; evaluation requires `-` before `$`.
const CURRENCY_PREFIX: &str = r"(?:[-−]?\$|\$[-−])";
// Grouping characters may mark an operand that the evaluator cannot read.
const OPEN_BRACKET: &str = r"[(\[{]";
const CLOSE_BRACKET: &str = r"[)\]}]";
/// What stands before a calculation: the start of the line or a character
/// that is not part of a word, number or date. A hyphen, which
/// `calculations` makes of every dash, or a minus counts only when no digit
/// or `$` comes before it, since it joins numbers, as in `2025-07-01` and
/// `2025–26`, and signs an amount, as in `$-150`. After a word, as in
/// `Quarterly-$12,000/4`, the calculation starts and `JOINED_BEFORE` blocks
/// it.
const BEFORE: &str = r"(?:^|[^\w.,$/\-−]|(?:^|[^\d.,$])[-−])";
/// What may follow a result: the end of the line, or text that does not
/// continue it as a longer number, an operator or `=`, nor a letter written
/// onto it, as in `$150k`.
const AFTER: &str = r"(?:$|[,.]+(?:$|[^\d,.])|[ \t]+(?:$|[^ \t+×*/÷=\-−xXхХ]|[-−xXхХ](?:$|[^ \t]))|[^\w,. \t+×*/÷=])";
/// One written calculation, `calc`, on one line only: a bullet's leading
/// hyphen is not a minus sign. `left` holds every link before the final
/// result, `right`, each ending in `=`; the first link needs an operator, so
/// a label such as `Item 2 =` is not one. The `regex` crate searches in time
/// linear in the line, so the scan never gives up on one; it has no
/// lookaround, so `BEFORE` and `AFTER` take a character either side, and
/// `scan` resumes at the result's last character.
static CLAIM: LazyLock<regex::Regex> = LazyLock::new(|| {
    let operand = format!(r"\(*[ \t]*[-−]?(?:{NUM})[ \t]*\)*");
    let op = r"(?:[ \t]*[+×*/÷][ \t]*|[ \t]+[-−xX][ \t]+)";
    regex::Regex::new(&format!(
        r"{BEFORE}(?P<calc>(?P<left>{operand}(?:{op}{operand})+[ \t]*=[ \t]*(?:{operand}(?:{op}{operand})*[ \t]*=[ \t]*)*)(?P<right>\([ \t]*[-−]?(?:{NUM})[ \t]*\)|[-−]?(?:{NUM}))){AFTER}"
    ))
    .expect("pattern")
});
/// An `=`, or a math symbol in `OTHER`, and the text after it to the end of
/// the word holding its first digit before the next `=`, as in `= $160`,
/// `= $ 160`, `= A$160`, `= $-60`, `== 6`, `≈ 7` and `= in all, $160`: a
/// result, readable or not. `calculations` skips a `digit` that starts a
/// calculation it reads after a `,` or `;`, as in `= x, and 2 + 2 = 4`.
static RESULT: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(&format!(
        r"(?:=+|{OTHER}|{EQUALS_LOOKALIKE})(?P<gap>[^\d=]*)(?P<digit>\d)[^\s=]*"
    ))
    .expect("pattern")
});
static LEADING: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(&format!("^[-−]?(?:{NUM})")).expect("pattern"));
static NUMBER: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(NUM).expect("pattern"));
/// A lone unsigned bracketed amount, `(120)`: grouping, or an accounting
/// negative. `(-120)` carries its sign and is not ambiguous.
static BRACKETED: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(&format!(r"\([ \t]*(?:{NUM})[ \t]*\)")).expect("pattern"));
/// Operator symbols outside `\p{Sm}` and LaTeX arithmetic operator commands
/// recognised in `INTERRUPTED` only (not in `OTHER`), so decorative symbols
/// such as `★` or `✓` and text commands such as `\text` are not mistaken for
/// operators or `=`.
const EXTRA_OPERATOR: &str = r"[•⁎✕✖✱➕➖➗﹡＊／]|\\(?:times|cdotp?|div|pm|mp|ast|star|bullet|over|[dt]?frac|slash|[bp]?mod)(?:[^A-Za-z=]|$)";
/// Words that write an operator, as in `$1,000 less $200` and `5 times 3`,
/// recognised in `INTERRUPTED` only: the gate does not read them, so a sum
/// that uses one blocks.
const WORD_OPERATOR: &str = r"\b(?i:plus|minus|less|times|multiplied|divided)\b";
/// Characters drawn as `=` outside `\p{Sm}`, the modifier letter `꞊` and the
/// box-drawing `═`: `RESULT` takes each as an `=` the gate does not read.
const EQUALS_LOOKALIKE: &str = r"[꞊═]";
/// When an amount and, after it, an operator stand before a calculation with
/// no `=` between that amount and the calculation, the calculation may be the
/// tail of a longer sum, as after `$100 + wages `, `$100 + $20 wages `,
/// `$500 wages + ` and `$100 + ... `; `+`, `×`, `*`, `÷`, every math symbol in
/// `OTHER`, every operator in `EXTRA_OPERATOR` and every word in
/// `WORD_OPERATOR` are operators wherever they stand, and a minus, `x`, `X`,
/// the Cyrillic `х` and `Х`, `/` and `:` only with whitespace round them,
/// since they also mark hyphens, words, dates such as `1/7/2025`, fractions
/// such as `1/11`, rates such as `$2,000/month` and labels such as `Total:`.
static INTERRUPTED: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(&format!(
        r"(?:{NUM})[^=]*(?:[+×*÷]|{OTHER}|{EXTRA_OPERATOR}|{WORD_OPERATOR}|[ \t][-−xXхХ/:](?:[ \t]|$))[^=]*$"
    ))
    .expect("pattern")
});
/// A list marker that is the whole of the text before a minus, as in `1)`.
static LIST_MARKER: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"^\d{1,3}\)$").expect("pattern"));
/// A word that holds a digit and is not an amount: a code, as in `A1`,
/// `v1.2`, `INV#12` and `#123`; a clock time or ratio, as in `12:30` and
/// `Time:09:05`; an ordinal, as in `2nd`; a compound, as in `3-year`; or a
/// provision, as in `7A`. A hyphen or comma joins the parts of a code in
/// capitals, as in `AB-123`, and otherwise joins a label to an amount, as
/// in `Net-1000`. So does a colon after a label, as in `Gross2:1000`. A
/// magnitude letter belongs to an amount, as in `5M`.
static NOT_AN_AMOUNT: LazyLock<regex::Regex> = LazyLock::new(|| {
    let code = r"(?:#[\p{L}\d_]+|[\p{L}_][\p{L}\d_]*)(?:[.#][\p{L}\d_]+)*";
    let capitals = r"[\p{Lu}_][\p{Lu}\d_]*(?:[,.#−-][\p{L}\d_]+)*";
    let clock = r"(?:[^$%]*[^\p{L}\d_$%])?\d+:\d+";
    let ordinal = r"\d+(?:st|nd|rd|th)";
    let compound = r"\d+[−-]\p{L}[\p{L}−-]*";
    let provision = r"\d{1,3}[AC-JLN-SU-Z][A-Z]?";
    regex::Regex::new(&format!(
        "^(?:{code}|{capitals}|{clock}|{ordinal}|{compound}|{provision})$"
    ))
    .expect("pattern")
});
/// A provision of an Act at the end of the text: `s 104-10`, `ss 8-1`,
/// `s. 6D(4)`, `§ 8-1`, `Sec 109RB`, `subsection 9-5(1)` and `para 45`. This
/// is not the authorities check. It is wider in one way: a paragraph needs
/// no bracketed part. Otherwise it is narrower: `s` and `ss` are lower
/// case, the longer words take a capital first letter at most, and a number
/// has 4 digits at most and no comma, so `S 1,000` and `SEC 30` stay
/// amounts.
static PROVISION_END: LazyLock<regex::Regex> = LazyLock::new(|| {
    let word = r"(?:ss?|[Ss]ub-ss?|(?:[Ss]ub-?)?(?:[Ss]ecs?|[Ss]ections?|[Pp]ara(?:graph)?s?))";
    let number = r"\d{1,4}[A-Z]{0,3}(?:-(?:\d{1,4}[A-Z]{0,3}|[A-Z]{1,2}))?";
    regex::Regex::new(&format!(
        r"(?:§§? *|\b{word}(?:\. *| +)){number}(?: *{PART})*$"
    ))
    .expect("pattern")
});
/// A date written with a month, as in `1 July`, `1st Jul 2026` and
/// `June 2026`.
static PROSE_DATE_END: LazyLock<regex::Regex> = LazyLock::new(|| {
    let month = r"(?i:jan(?:uary)?|feb(?:ruary)?|mar(?:ch)?|apr(?:il)?|may|june?|july?|aug(?:ust)?|sep(?:t(?:ember)?)?|oct(?:ober)?|nov(?:ember)?|dec(?:ember)?)";
    regex::Regex::new(&format!(
        r"(?:^| )(?:\d{{1,2}}(?:st|nd|rd|th)? +{month}(?: +\d{{4}})?|{month} +\d{{4}})$"
    ))
    .expect("pattern")
});
/// A product, as in `100x4` or the `x4` that ends `100 x4`, which is not a
/// code.
static PRODUCT: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"(?:^|\d)[xX][−-]?\d").expect("pattern"));
/// Explicit ordinal labels, such as "Item (1)", "Ref. 1" or "Ref AB:123".
/// A marked or thousands-grouped amount after a label can still be an operand.
static ITEM_REFERENCE_END: LazyLock<regex::Regex> = LazyLock::new(|| {
    let label = r"\b(?i:item|note|step|line|case|ref(?:erence)?\.?|section|paragraph)";
    let ordinal = r"\d+(?:\.\d+)*(?:[/-]\d+)*";
    let grouped =
        format!(r"(?P<open>(?:{OPEN_BRACKET} *)+){ordinal}(?P<close>(?: *{CLOSE_BRACKET})+)");
    let separator = r"(?: +| *: *)";
    // A code follows "Ref " or an explicit "Reference:" label. A phrase
    // such as "Reference amount:" can still introduce an operand.
    let reference = r"\b(?:(?i:ref\.?) +|(?i:ref(?:erence)?\.?) *: *)";
    let code = r"[A-Za-z][A-Za-z0-9_.-]*";
    let prefix = format!(r"(?:{label}|{reference}{code})");
    regex::Regex::new(&format!(
        r"{prefix}(?:{separator}{ordinal}|(?:{separator})?{grouped})$"
    ))
    .expect("pattern")
});
/// An operator `INTERRUPTED` does not count, after a number: a `/`, `x`,
/// `X`, Cyrillic `х` or `Х`, or `:` between numbers without spaces round it,
/// as in `100/4`, `$12,000/ 4 bonus`, `$500x52` and `10:2`; a minus before `$`, as in
/// `$1,000-$200`, or spaced on one side only, as in `$1,000- 200`; or a
/// minus, `/`, `x` or `X` joined to the next number but not to the text
/// before it, as in `$1,000 -200` and `per quarter, x4`. An operator before
/// an `=` that no read calculation ends, once dates are taken out. A minus
/// joined to bare numbers on both sides, as in `8-1` and `2025-26`, is a
/// hyphen. A closing bracket or percentage marker can end the left amount.
static UNSPACED: LazyLock<regex::Regex> = LazyLock::new(|| {
    let amount_end = format!(r"\d%?(?:[ \t]*{CLOSE_BRACKET})*");
    let opening = format!(r"(?:{OPEN_BRACKET}[ \t]*)*");
    let quotient_or_product = format!(r"\d[ \t]*[/xXхХ:][ \t]*{CURRENCY_PREFIX}?");
    let subtraction = format!(
        r"{amount_end}(?:[ \t]*[-−][ \t]*{opening}{CURRENCY_PREFIX}|[ \t]*[-−][ \t]+{opening}[-−]?|[ \t]+[-−]{opening}[-−]?)"
    );
    regex::Regex::new(&format!(
        r"(?:{quotient_or_product}|{subtraction})\d|\d.*[^\w$][-−/xXхХ]{CURRENCY_PREFIX}?\d",
    ))
    .expect("pattern")
});
/// A math symbol the gate does not read, as an operator or as `=`: any but
/// `+`, `×`, `÷`, `=`, the minus `−`, a table's `|` and the comparisons `<`
/// and `>`, which also mark HTML, and the middle dot `·` and caret `^`, as in
/// `5 · 3`, `5 ∗ 3`, `10 ∕ 2`, `2 + 3 ＝ 5`, `2 + 3 ≈ 5` and `5^2`.
const OTHER: &str = r"[\p{Sm}·^&&[^+×÷=−|<>]]";
/// Text before a calculation that may belong to its first amount: a hyphen,
/// which `calculations` makes of every dash, that the calculation does not
/// take as a sign, joined to a word, as in `AUD-150`, which may be a sign or
/// a hyphen, or after any non-word, non-space character or the start of the
/// line, as in `Net: – 150`, `| – 150` and `Net, – 150`, which may be a sign.
/// After a word and a space it separates, as in `Fees – $100`. `CLAIM` takes a
/// sign joined to the amount, as in `Net: -150`.
static JOINED_BEFORE: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"(?:[^\W\d]|(?:^|[^\w\s])[ \t]*)[-−][ \t]*$").expect("pattern")
});
/// A number and a space or an apostrophe before a calculation whose first
/// amount has no `$`, as in `1 000 + 1` and `1'000 + 1`: the amount may be a
/// digit group of a longer one.
static GROUPED: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"\d(?:[ \t]+|['’])$").expect("pattern"));
const SCALE_WORD: &str =
    r"(?i:k|m|b|bn|bln|mn|mln|mil|mill|tn|thousand|million|billion|trillion)s?\b";
/// Text after a result that may change it: a minus and an amount, as in
/// `5-1`, `$5- $4`, `$5- $-4` or `$150-$10`;
/// a math symbol in `OTHER`, as in `5^2` and `5 ≈ 6`; a spaced `%`, as in
/// `2 + 3 = 5 %`; a hyphenated scale word, as in `$150-million`; an
/// apostrophe and a digit, as in `1'001`; or a space
/// and a digit, as in `$150 000`, an operator joined to a number, as in
/// `5 -1`, or a scale word, as in `$150 k`, `$150 bln` and `$150 million`.
static JOINED_AFTER: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(&format!(
        r"^(?:[ \t]*(?:[-−][ \t]*(?:{OPEN_BRACKET}[ \t]*)*(?:{CURRENCY_PREFIX}|[-−]?)\d|{OTHER})|[-−]{SCALE_WORD}|['’]\d|[ \t]+(?:[xXхХ/]?\$?\d|%|{SCALE_WORD}))"
    ))
    .expect("pattern")
});
/// Any dash, such as an en dash or em dash, which `calculations` reads as a
/// hyphen.
static DASH: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"\p{Pd}").expect("pattern"));
/// A date such as `1/7/2025`, with no digit or letter either side, so
/// `123/4/2025` is a quotient.
const SLASH_DATE: &str = r"\b\d{1,2}/\d{1,2}/\d{2,4}\b";
const ISO_DATE: &str = r"\b\d{4}-\d{2}-\d{2}\b";
static DATE: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(SLASH_DATE).expect("pattern"));
/// A spaced date range can occur in prose before an independent calculation.
static DATE_RANGE: LazyLock<regex::Regex> = LazyLock::new(|| {
    let date = format!(r"(?:{SLASH_DATE}|{ISO_DATE})");
    regex::Regex::new(&format!(
        r"(?P<boundary>^|[ :;,|]|{OPEN_BRACKET})(?:{OPEN_BRACKET} *)* *(?P<first>{date})(?: *{CLOSE_BRACKET})* +[-−] +(?:{OPEN_BRACKET} *)*(?P<last>{date})(?: *{CLOSE_BRACKET})*"
    ))
    .expect("pattern")
});
/// Prose after a date range may end a clause or a sentence. A decimal point
/// joined to a digit is part of the preceding amount.
static DATE_RANGE_CLAUSE_END: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"^[\p{L}(){}\[\] ]*(?:[;,|:]|\.(?: |$))").expect("pattern")
});
/// A date or labelled year can precede a signed calculation.
/// A named date can also use brackets, as in "Date: (30/6/2026)".
static PERIOD_END: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(&format!(
        r"(?:^|[ (\[{{:,−-])(?P<period>(?i:date *:[ (\[{{]*)?(?:{SLASH_DATE}|{ISO_DATE})|(?i:FY *|financial year +|in +|for +)\d{{4}}(?:-\d{{2}})?)$"
    ))
    .expect("pattern")
});
static NUMBERED: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"^\d{1,2}[.)]?\s+").expect("pattern"));

/// An exact rational: `n / d` with `d > 0`.
#[derive(Clone, Debug)]
pub(crate) struct Q {
    n: BigInt,
    d: BigInt,
}

impl Q {
    pub(crate) fn new(n: BigInt, d: BigInt) -> Q {
        if d.is_negative() {
            Q { n: -n, d: -d }
        } else {
            Q { n, d }
        }
    }
    pub(crate) fn add(&self, o: &Q, sign: i32) -> Q {
        Q::new(
            &self.n * &o.d + BigInt::from(sign) * &o.n * &self.d,
            &self.d * &o.d,
        )
    }
    pub(crate) fn mul(&self, o: &Q) -> Q {
        Q::new(&self.n * &o.n, &self.d * &o.d)
    }
    pub(crate) fn div(&self, o: &Q) -> Option<Q> {
        (!o.n.is_zero()).then(|| Q::new(&self.n * &o.d, &self.d * &o.n))
    }
    pub(crate) fn neg(&self) -> Q {
        Q::new(-&self.n, self.d.clone())
    }
    pub(crate) fn equals(&self, o: &Q) -> bool {
        &self.n * &o.d == &o.n * &self.d
    }
    pub(crate) fn less_than(&self, o: &Q) -> bool {
        &self.n * &o.d < &o.n * &self.d
    }
    /// The largest whole number not above this one.
    pub(crate) fn floor(&self) -> Q {
        let whole = &self.n / &self.d;
        let whole = if &whole * &self.d > self.n {
            whole - 1
        } else {
            whole
        };
        Q::new(whole, BigInt::from(1))
    }
}

/// A number as written: `$1,100.50`, `10%`, `−3`. Returns its value and the
/// count of decimal places it shows (a percentage counts in percent).
pub(crate) fn number(text: &str) -> Option<(Q, u32, bool)> {
    let negative = text.starts_with(['-', '−']);
    let body = text.trim_start_matches(['-', '−']).trim_start_matches('$');
    let percent = body.ends_with('%');
    let digits = body.trim_end_matches('%').replace(',', "");
    let (whole, frac) = digits.split_once('.').unwrap_or((&digits, ""));
    if whole.is_empty()
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || !frac.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let places = u32::try_from(frac.len()).ok()?;
    let mut n: BigInt = format!("{whole}{frac}").parse().ok()?;
    let mut d = BigInt::from(10).pow(places);
    if percent {
        d *= 100;
    }
    if negative {
        n = -n;
    }
    Some((Q::new(n, d), places, percent))
}

/// What an expression's value measures, so a result written without `$`
/// can still be dollars. A percentage is a plain number here.
#[derive(Clone, Copy, PartialEq)]
enum Unit {
    Dollars,
    Plain,
    Unknown,
}

impl Unit {
    /// Dollars only when the operation leaves no doubt: dollars plus or minus
    /// dollars, dollars times a plain number, or dollars divided by one.
    /// Dollars divided by dollars is a plain ratio.
    fn combine(op: char, a: Unit, b: Unit) -> Unit {
        use Unit::{Dollars, Plain, Unknown};
        match (op, a, b) {
            (_, Plain, Plain) | ('/', Dollars, Dollars) => Plain,
            ('+' | '-', Dollars, Dollars)
            | ('*', Dollars, Plain)
            | ('*', Plain, Dollars)
            | ('/', Dollars, Plain) => Dollars,
            _ => Unknown,
        }
    }
}

enum Token {
    Num(Q, Unit, bool),
    Op(char),
}

static NUMBER_AT: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(&format!("^(?:{NUM})")).expect("pattern"));

fn tokens(text: &str) -> Option<Vec<Token>> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if c.is_whitespace() {
            rest = &rest[c.len_utf8()..];
        } else if let Some(m) = NUMBER_AT.find(rest) {
            let (value, _, percent) = number(m.as_str())?;
            let unit = if m.as_str().starts_with('$') {
                Unit::Dollars
            } else {
                Unit::Plain
            };
            out.push(Token::Num(value, unit, percent));
            rest = &rest[m.end()..];
        } else {
            let op = match c {
                '+' | '(' | ')' | '/' => c,
                '-' | '−' => '-',
                '×' | '*' | 'x' | 'X' => '*',
                '÷' => '/',
                _ => return None,
            };
            out.push(Token::Op(op));
            rest = &rest[c.len_utf8()..];
        }
    }
    Some(out)
}

/// Standard precedence: unary minus, then `*` and `/`, then `+` and `-`.
struct Parser<'a> {
    tokens: &'a [Token],
    at: usize,
    first_unit: Option<Unit>,
    divided_by_zero: bool,
    /// Whether a bare percentage is added to or taken from dollars.
    percent_of_what: bool,
    percent_products: Vec<(Amount, Amount)>,
}

impl Parser<'_> {
    fn op(&self) -> Option<char> {
        match self.tokens.get(self.at) {
            Some(Token::Op(c)) => Some(*c),
            _ => None,
        }
    }
    fn expr(&mut self) -> Option<(Q, Unit, bool)> {
        let (mut value, mut unit, mut percent) = self.term()?;
        while let Some(op @ ('+' | '-')) = self.op() {
            self.at += 1;
            let (right, right_unit, right_percent) = self.term()?;
            self.percent_of_what |= (unit == Unit::Dollars && right_percent)
                || (percent && right_unit == Unit::Dollars);
            value = value.add(&right, if op == '+' { 1 } else { -1 });
            unit = Unit::combine(op, unit, right_unit);
            percent = percent && right_percent;
        }
        Some((value, unit, percent))
    }
    fn term(&mut self) -> Option<(Q, Unit, bool)> {
        let (mut value, mut unit, mut percent) = self.factor()?;
        while let Some(op @ ('*' | '/')) = self.op() {
            self.at += 1;
            let (right, right_unit, right_percent) = self.factor()?;
            value = if op == '*' {
                if unit == Unit::Dollars && right_percent {
                    self.percent_products.push((
                        Amount::new(value.clone(), false),
                        Amount::new(right.clone(), true),
                    ));
                } else if percent && right_unit == Unit::Dollars {
                    self.percent_products.push((
                        Amount::new(right.clone(), false),
                        Amount::new(value.clone(), true),
                    ));
                }
                value.mul(&right)
            } else {
                let quotient = value.div(&right);
                self.divided_by_zero |= quotient.is_none();
                quotient?
            };
            percent = if op == '*' {
                (percent && right_unit == Unit::Plain && !right_percent)
                    || (!percent && unit == Unit::Plain && right_percent)
            } else {
                percent && right_unit == Unit::Plain && !right_percent
            };
            unit = Unit::combine(op, unit, right_unit);
        }
        Some((value, unit, percent))
    }
    fn factor(&mut self) -> Option<(Q, Unit, bool)> {
        match self.tokens.get(self.at) {
            Some(Token::Op('-')) => {
                self.at += 1;
                let (value, unit, percent) = self.factor()?;
                Some((value.neg(), unit, percent))
            }
            Some(Token::Op('(')) => {
                self.at += 1;
                let value = self.expr()?;
                (self.op() == Some(')')).then(|| self.at += 1)?;
                Some(value)
            }
            Some(Token::Num(q, unit, percent)) => {
                let effective = self.first_unit.take().unwrap_or(*unit);
                let found = (q.clone(), effective, *percent);
                self.at += 1;
                Some(found)
            }
            _ => None,
        }
    }
}

type Parsed = (Q, Unit, Vec<(Amount, Amount)>, bool);

/// The value, unit and dollar-by-percentage products of an expression, and
/// whether it adds a bare percentage to dollars or takes one away: `None`
/// when it does not parse, `Some(None)` when it divides by zero. `first`
/// replaces the unit of the first number, a running total carried from the
/// previous link.
fn parse_tokens(tokens: &[Token], first: Option<Unit>) -> Option<Option<Parsed>> {
    let mut parser = Parser {
        tokens,
        at: 0,
        first_unit: first,
        divided_by_zero: false,
        percent_of_what: false,
        percent_products: Vec::new(),
    };
    let value = parser.expr();
    if parser.divided_by_zero {
        return Some(None);
    }
    let (q, unit, _) = value?;
    (parser.at == parser.tokens.len()).then_some(Some((
        q,
        unit,
        parser.percent_products,
        parser.percent_of_what,
    )))
}

/// Whether `a` is within half a unit of the last of `places` decimal places of
/// `b`, counting in percent when `percent` is set; compared as integers.
fn close(a: &Q, b: &Q, places: u32, percent: bool) -> bool {
    let scale = BigInt::from(10).pow(places) * if percent { 100 } else { 1 };
    let difference = (&a.n * &b.d - &b.n * &a.d).abs();
    difference * scale * 2 <= &a.d * &b.d
}

/// Largest number of decimal places written on any numeric literal in `link`.
fn max_places(link: &str) -> u32 {
    NUMBER
        .find_iter(link)
        .filter_map(|m| number(m.as_str()))
        .map(|(_, p, _)| p)
        .max()
        .unwrap_or(0)
}

pub(crate) fn decimal(q: &Q, places: u32) -> String {
    // Half away from zero, for display only: floor(|n| * 10^places / d + 1/2).
    let scaled: BigInt = q.n.abs() * BigInt::from(10).pow(places);
    let magnitude: BigInt = (scaled * 2 + &q.d) / (&q.d * 2);
    let digits = magnitude.to_string();
    let places = places as usize;
    let padded = format!("{digits:0>width$}", width = places + 1);
    let (whole, frac) = padded.split_at(padded.len() - places);
    let sign = if q.n.is_negative() && !magnitude.is_zero() {
        "-"
    } else {
        ""
    };
    if places == 0 {
        format!("{sign}{whole}")
    } else {
        format!("{sign}{whole}.{frac}")
    }
}

/// One written calculation and whether it reperforms.
pub struct Calculation {
    pub text: String,
    pub computed: String,
    pub matches: bool,
    pub exact: bool,
    /// Numbers as written that the calculation takes as inputs.
    pub operands: Vec<String>,
    /// Numbers that the calculation produces: its final result and each
    /// running total a later link starts from, as written, except that a
    /// result written without `$` gains one when the expression it ends is
    /// unambiguously in dollars.
    pub results: Vec<String>,
    /// Dollar-by-percentage multiplications `(base, percentage)` parsed from
    /// this calculation's steps.
    percent_products: Vec<(Amount, Amount)>,
}

/// Each match of `pattern` on a line, by its `calc` group. A search resumes
/// at the last character of the previous `calc`, which may be the character
/// `BEFORE` the next one.
fn scan<'a>(pattern: &'a regex::Regex, line: &'a str) -> impl Iterator<Item = regex::Captures<'a>> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let m = pattern.captures_at(line, at)?;
        let end = m.name("calc").expect("a `calc` group").end();
        at = end - line[..end].chars().next_back().map_or(0, char::len_utf8);
        Some(m)
    })
}

/// A calculation the gate cannot read, which blocks.
fn unread(text: String, computed: &str) -> Calculation {
    Calculation {
        text,
        computed: computed.into(),
        matches: false,
        exact: false,
        operands: Vec::new(),
        results: Vec::new(),
        percent_products: Vec::new(),
    }
}

/// A rate of what follows, as `10% of `, `10 per cent of ` and `1/11 of `,
/// but not an income year such as `2025/26 of `.
const PERCENT_OF: &str = r"\d+(?:\.\d+)?(?: *%| +per ?cent) +of +";
const FRACTION_OF: &str = r"\b\d{1,3}/\d{1,3} +of +";
static RATE_OF: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(
        r"(?i)(?:(?P<percent>\d+(?:\.\d+)?)(?: *%| +per ?cent)|(?P<fraction>\d{1,3}/\d{1,3})) +of +",
    )
    .expect("pattern")
});
/// Include the full result so its cents cannot be read as a duration before
/// the next label. A sum that opens with a rate may be a percentage
/// of one amount, as in 10% of $1,100 = $110, or a rate of a
/// bracketed sum, a rate in a longer sum or a fraction, as in
/// `50% of ($10,000 - $2,000) = $4,000`, `10% of $1,000 + 20% of $500 = $200`
/// and `1/11 of $1,100 = $100`. A rate after a division is left out, since
/// `×` would divide by the rate alone.
static RATE_SUM: LazyLock<regex::Regex> = LazyLock::new(|| {
    let op = r"(?: *[+×*/÷] *| +[\p{Pd}−xX] +)";
    let op_before_rate = r"(?: *[+×*] *| +[\p{Pd}−xX] +)";
    let group = format!(r"\( *(?:{NUM})(?:{op}(?:{NUM}))+ *\)");
    let term = format!("(?:{NUM}|{group})");
    let more = format!("(?:{op}{term}|{op_before_rate}(?:{PERCENT_OF}|{FRACTION_OF}){term})");
    let rate =
        format!(r"(?:{PERCENT_OF}|\d+(?:\.\d+)? *%(?: *[×*] *| +x +)|(?P<fraction>{FRACTION_OF}))");
    regex::Regex::new(&format!(
        r"(?i)(?P<product>{rate}(?P<base>{term})(?P<more>{more}+)?) *= *[\p{{Pd}}−]?(?:{NUM})"
    ))
    .expect("pattern")
});
/// A rate the gate left unread straight before a calculation, whose first
/// amount is then not the whole of what the sum adds. A date or income year,
/// as in `1/7/2025 of ` or `2025/26 of `, is no rate.
static RATE_BEFORE: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(&format!(
        r"(?i)(?:%|\bper ?cent|(?:^|[^\d/])\d{{1,3}}/\d+|\bhalf|\bthirds?|\bquarters?) +of +(?:the +)?(?:{OPEN_BRACKET} *)*$"
    ))
    .expect("pattern")
});
/// Text before a rate that may make it part of a larger sum: `on`, `of` and
/// the like, alone or before up to 2 words, as in `Tax on Sam's first 50%`;
/// the other end of a range or an earlier percentage of an amount and `and`; an operator written as a word (with optional `:`);
/// a division; an operator after a word or closing bracket after a letter; or
/// an operator that ends the line before.
static PART_OF_A_SUM: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(&format!(
        r"(?:\b(?i:on|of|at|by|to|or|after)\s+(?:the\s+)?(?:[\p{{L}}'’]+ +){{0,2}}|(?:%|\bcent|\bof +(?:{NUM})) +and +|%\s*[-−]\s*|{WORD_OPERATOR}:?\s+|[/÷] *|(?:\p{{L}}\)|[^\d%)\]}} ]) *[-−+×*] *| [-−+×*÷/]\n)$"
    ))
    .expect("pattern")
});
/// Period or pro-rata cues in the same clause, where `N% of M = x` may be
/// multiplied by a time fraction rather than the full amount.
static PRO_RATA: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(
        r"(?i)\b(?:days?|months?|weeks?|half[- ]year|quarterly|pro[- ]?rat(?:a|ed)|per annum)\b|\bp\.a\.",
    )
    .expect("pattern")
});
const FREQUENCY: &str = r"(?:daily|weekly|fortnightly|monthly|quarterly)";
// A time fraction checks simple interest only. Keep this cue with its
// calculation, even after another result or before the interest label.
const COMPOUND: &str = r"compound(?:s|ed|ing)?";

/// What a yearly rate is charged on. The period may also be written
/// after the result. Other sums, such as `GST for the quarter`, take the whole rate.
static YEARLY: LazyLock<regex::Regex> = LazyLock::new(|| {
    let subject = format!(
        r"(?:(?:(?:simple|{COMPOUND})[ -]+)?interest|(?:straight[ -]line +)?depreciation|GIC|SIC)"
    );
    let verb = r"(?:accrue[ds]?|accruing|paid|payable|charged|calculated|applied|recorded|claimed)";
    regex::Regex::new(&format!(
        r"(?i)\b(?:{FREQUENCY}(?: *, *| +)(?:and +)?)?{subject}\b(?: +(?:{verb} +)?{FREQUENCY}\b)?"
    ))
    .expect("yearly rate label")
});
// Only the last number word matters in a count such as "twenty-six days".
const PERIOD_COUNT: &str = concat!(
    r"(?:\d+|a|one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|thirteen|",
    r"fourteen|fifteen|sixteen|seventeen|eighteen|nineteen|twenty|thirty|forty|fifty|",
    r"sixty|seventy|eighty|ninety|hundred|thousand)",
);
static PERIOD_IN: LazyLock<regex::Regex> = LazyLock::new(|| {
    // Match a whole duration before its unit alone. A year in a date
    // ("2025 income year") is not a count of years.
    let gap = r"[ \p{Pd}−]+";
    let unit = r"(?:days?|weeks?|fortnights?|months?|quarters?|years)";
    let qualified = format!(r"(?:\p{{L}}+{gap}){{1,2}}");
    let count =
        format!(r"{PERIOD_COUNT}{gap}(?:year\b|{unit}\b|of +\d+ +{unit}|{qualified}{unit})");
    regex::Regex::new(&format!(
        r"(?i)\b(?:{count}|(?:a|one|1){gap}{qualified}year|{unit}|{FREQUENCY}|{COMPOUND}|half|Q[1-4])\b",
    ))
    .expect("period")
});
/// The end of a clause: a `;`, or a full stop that ends a sentence rather
/// than `p.a.` or a decimal.
static CLAUSE_END: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r";|\.(?: +\p{Lu}| *$)").expect("pattern"));
/// Verbs right before a percentage that introduce a standalone value rather
/// than continuing a prepositional phrase.
static DEFINING_VERB: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"(?i)\b(?:is|was|are|were|equals?|gives?)\s+$").expect("pattern")
});

const UNCHECKED_PERIOD: &str = "UNCHECKED";

fn has_period(text: &str) -> bool {
    PERIOD_IN.is_match(text)
}

static RATE_JOIN: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(concat!(
        r"(?i)\b(?:and|then|followed +by|next +to|alongside|as +well +as|",
        r"(?:along|together|compared) +with|versus|whereas|but|while|whilst)\b|, +",
    ))
    .expect("equation separator")
});

/// Keep the words after the amount with it until the last separator before
/// the next equation. A duration alone cannot introduce a separate rate.
/// Return the result's tail and the offset of the next calculation's label.
fn rate_tail(rest: &str, follows_yearly: bool) -> (&str, usize) {
    let clause = CLAUSE_END
        .find(rest)
        .map_or(rest, |end| &rest[..end.start()]);
    let Some((left, _)) = clause.split_once('=') else {
        return (clause, 0);
    };
    static RESULT_PERIOD: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(?i)(?:\b(?:for|over|during|in|across|within) +|\( *)(?:the +)?$")
            .expect("duration after a result")
    });
    // In "compounded monthly and GST", monthly qualifies the result.
    // Leave "and compound interest" with the new interest calculation.
    static COMPOUND_RESULT: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(&format!(r"(?i)\b{COMPOUND}\b")).expect("compounding"));
    if follows_yearly
        && let Some(cue) = COMPOUND_RESULT.find(left)
        && let Some(join) = RATE_JOIN.find_at(left, cue.end())
        && !YEARLY.is_match(&left[..join.start()])
    {
        return (&clause[..join.start()], join.end());
    }
    let join = RATE_JOIN.find_iter(left).last();
    // A subject can introduce an ordinary sum without a colon, as in
    // "and weekly rent 2 + 2 = 4". Only consider the next equation.
    let next_sum = RATE_OF.find(left).or_else(|| {
        CLAIM
            .captures(clause)?
            .name("calc")
            .filter(|sum| sum.start() < left.len())
    });
    let label = next_sum
        .map(|sum| &left[..sum.start()])
        .or_else(|| left.rsplit_once(':').map(|(label, _)| label));
    let yearly = label.and_then(|label| YEARLY.find_iter(label).last());
    if let Some(join) = join
        && yearly.is_none()
    {
        // In "and for 60 days GST ..." the conjunction is not a subject.
        // Keep the duration with the result unless it labels the next sum.
        let next = &left[join.end()..];
        if let Some(period) = PERIOD_IN.find(next)
            && RESULT_PERIOD
                .find(&next[..period.start()])
                .is_some_and(|cue| next[..cue.start()].trim().is_empty())
            && !next[period.end()..].trim_start().starts_with(':')
        {
            let end = join.end() + period.end();
            return (&clause[..end], end);
        }
    }
    // Another rate with its own subject starts a fresh calculation.
    static PERIOD_LABEL: LazyLock<regex::Regex> = LazyLock::new(|| {
        let duration = format!(r"(?:the +)?(?:{PERIOD_COUNT} +(?:of +\d+ +)?)?\w+");
        let modifier = format!(
            r"(?:{FREQUENCY}|{PERIOD_COUNT}[\p{{Pd}}−](?:day|week|fortnight|month|quarter|year))"
        );
        regex::Regex::new(&format!(
            r"(?i)\b(?:\p{{L}}+ +for +{duration}|{modifier} +\p{{L}}+(?:[ -]+\p{{L}}+)*) *:? *$",
        ))
        .expect("label ending in a period")
    });
    if let Some(label) = label
        && let Some(subject) = yearly.or_else(|| PERIOD_LABEL.find(label))
    {
        // A bare "for 60 days" can qualify a preceding annual rate if the
        // next rate has its own basis. "60 days of depreciation" and
        // "60-day depreciation" belong together even with a second basis.
        static PERIOD_CUE: LazyLock<regex::Regex> = LazyLock::new(|| {
            regex::Regex::new(&format!("{}|{}", PERIOD_IN.as_str(), PRO_RATA.as_str()))
                .expect("period or pro rata cue")
        });
        let before = &label[..subject.start()];
        let mut offset = 0;
        let mut from = 0;
        for join in RATE_JOIN.find_iter(before) {
            // A separator may join modifiers in one label, as in
            // "60-day, straight-line depreciation". A trailing duration
            // such as "for 60 days, interest ..." ends at that comma.
            let part = &before[from..join.start()];
            from = join.end();
            if yearly.is_some()
                && let Some(period) = PERIOD_CUE.find_iter(part).last()
                && part[period.end()..].trim().is_empty()
                && (DASH.is_match(period.as_str())
                    || !RESULT_PERIOD.is_match(&part[..period.start()]))
            {
                continue;
            }
            offset = from;
        }
        let prefix = &before[offset..];
        let needs_period =
            yearly.is_some() && (!follows_yearly || !has_period(&label[subject.end()..]));
        let start = PERIOD_CUE
            .find_iter(prefix)
            .enumerate()
            .find(|(_, period)| {
                needs_period
                    || DASH.is_match(period.as_str())
                    || !matches!(prefix[period.end()..].trim(), "" | ")")
                    || !RESULT_PERIOD.is_match(&prefix[..period.start()])
            })
            .map_or(subject.start(), |(index, period)| {
                if index == 0 && offset > 0 {
                    offset
                } else {
                    offset + period.start()
                }
            });
        return (&clause[..start], start);
    }
    if let Some(join) = join {
        let next = &left[join.end()..];
        // A labelled sum or another rate owns its own period, even for
        // subjects such as GST that do not take an annual rate.
        if !has_period(next) || next.contains(':') || RATE_OF.is_match(next) {
            return (&clause[..join.start()], join.end());
        }
    }
    // Even without a recognised separator, a duration after the next sum
    // belongs to that sum. Leave any duration before it with this result.
    if let Some(sum) = next_sum
        && (1..left.len()).contains(&sum.start())
    {
        return (&clause[..sum.start()], sum.start());
    }
    (clause, 0)
}

/// Check the elapsed time, not the annual denominator. A week can be
/// 7 of 365 days. Calendar months have no fixed conversion to days.
fn whole_periods(frequency: &str, elapsed: u16, unit: &str) -> bool {
    match (
        frequency.to_ascii_lowercase().as_str(),
        unit.to_ascii_lowercase().as_str(),
    ) {
        ("daily", "days" | "weeks" | "fortnights")
        | ("weekly", "weeks" | "fortnights")
        | ("fortnightly", "fortnights")
        | ("monthly", "months" | "quarters")
        | ("quarterly", "quarters") => true,
        ("weekly", "days") => elapsed.is_multiple_of(7),
        ("fortnightly", "days") => elapsed.is_multiple_of(14),
        ("fortnightly", "weeks") => elapsed.is_multiple_of(2),
        ("quarterly", "months") => elapsed.is_multiple_of(3),
        _ => false,
    }
}

/// A fraction already in the arithmetic must agree with the label.
/// Accept either order of multiplication and division. An added amount
/// or another rate leaves it unclear which terms the period covers.
fn shows_share(factor: &str, elapsed: &str, basis: Option<&str>) -> bool {
    let factor = factor
        .replace(' ', "")
        .replace(['*', 'x', 'X'], "×")
        .replace('÷', "/");
    let (count, divisor) = if let Some(rest) = factor.strip_prefix('/') {
        rest.split_once('×').map_or(("1", rest), |(d, n)| (n, d))
    } else if let Some(pair) = factor.trim_start_matches('×').split_once('/') {
        pair
    } else {
        return false;
    };
    count == elapsed
        && !divisor.is_empty()
        && divisor.bytes().all(|c| c.is_ascii_digit())
        && basis.is_none_or(|d| d == divisor)
}

/// Never infer a day-count basis or the period a rate covers. When both
/// counts are stated, feed the fraction to the ordinary decimal evaluator.
fn period_sum(clause: &str, sum: &str, terms: &regex::Captures<'_>) -> Calculation {
    static SHARE: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(
            r"(?i)\bfor +([0-9]{1,3})(?: +of +([0-9]{1,3}))? +(days|weeks|fortnights|months|quarters) *: *$",
        )
        .expect("period share")
    });
    let text = format!("{clause}{sum}").trim().to_owned();
    let unchecked = || unread(text.clone(), UNCHECKED_PERIOD);
    let Some(rate) = SHARE.captures(clause) else {
        return unchecked();
    };
    let (product, result) = sum.split_once('=').expect("rate sum has an equals sign");
    let before = &clause[..rate.get(0).expect("a match").start()];
    let elapsed = rate[1].parse::<u16>().expect("up to three digits");
    // A single frequency can precede the subject or follow it. Keep
    // competing periods, unrelated labels and compounding for review.
    let mut periods = PERIOD_IN.find_iter(before);
    if periods
        .next()
        .is_some_and(|period| !whole_periods(period.as_str(), elapsed, &rate[3]))
        || periods.next().is_some()
        || has_period(&YEARLY.replace_all(before, ""))
        || has_period(result)
        || PRO_RATA.is_match(result)
    {
        return unchecked();
    }
    let fraction = terms
        .name("fraction")
        .map(|m| m.as_str().split_whitespace().next().expect("fraction"));
    // A bracketed sum can supply the base. A product inside the brackets
    // may already include the period, just like one after the closing bracket.
    let inside = terms["base"]
        .strip_suffix(')')
        .filter(|base| base.contains(['×', '*', 'x', 'X', '/', '÷']))
        .map(|base| &base[NUMBER.find(base).expect("first amount").end()..]);
    let more = terms.name("more").map(|m| m.as_str());
    let mut factors = [fraction, inside, more].into_iter().flatten();
    let basis = rate.get(2).map(|m| m.as_str());
    let replacement = if fraction.is_some() {
        "$fraction × "
    } else {
        "$percent% × "
    };
    let product = RATE_OF.replace(product, replacement);
    let product = DASH.replace_all(&product, "-");
    let working = if let Some(factor) = factors.next() {
        if factors.next().is_some() || !shows_share(factor, &rate[1], basis) {
            return unchecked();
        }
        format!("{product} = {result}")
    } else if let Some(basis) = basis {
        format!("{product} × {} / {basis} = {result}", &rate[1])
    } else {
        return unchecked();
    };
    let (mut found, spans) = calculations_in(&working);
    // The ordinary scan checks later sums. Only take a result starting at
    // the rate we rewrote, or the single diagnostic for an unreadable sum.
    let tail = if let Some(first) = spans.first().filter(|span| span.start == 0) {
        &working[first.end..]
    } else if found.len() == 1 && found[0].operands.is_empty() {
        ""
    } else {
        // The basis is explicit, but the result is unreadable. A later
        // calculation cannot turn that block into a request for a basis.
        return unread(text, UNREAD_SUM);
    };
    let mut calculation = found.swap_remove(0);
    calculation.text = text
        .strip_suffix(tail.trim_end())
        .unwrap_or(&text)
        .trim_end()
        .to_owned();
    calculation
}

/// The sums on a line that open with a rate and may be read with `×` for its
/// `of`. `previous` is the line before, where a wrapped sum starts.
fn rate_sums(
    line: &mut String,
    previous: &str,
    out: &mut Vec<Calculation>,
) -> Vec<std::ops::Range<usize>> {
    let mut clause_start = 0;
    let mut checked_products = Vec::new();
    let sums = RATE_SUM
        .captures_iter(line)
        .filter_map(|sum| {
            let whole = sum.get(0).expect("a match");
            let before = &line[..whole.start()];
            // Each end is 1 byte, before any capital that opens the next.
            if let Some(end) = CLAUSE_END
                .find_iter(&line[clause_start..whole.start()])
                .last()
            {
                clause_start += end.start() + 1;
            }
            // An ordinary equation can also precede a rate. Keep its label
            // and trailing duration out of this rate's period.
            let prior = &line[clause_start..whole.start()];
            if prior.contains('=')
                && let Some(last) = scan(&CLAIM, prior).last()
            {
                clause_start += last.name("calc").expect("a calculation").end();
                clause_start += rate_tail(&line[clause_start..], false).1;
            }
            let clause = &line[clause_start..whole.start()];
            let yearly = YEARLY.is_match(clause);
            let (tail, next) = rate_tail(&line[whole.end()..], yearly);
            let part_of_a_period = (sum.name("fraction").is_none() && PRO_RATA.is_match(clause))
                || (yearly && (has_period(clause) || has_period(tail)));
            // "Followed by" separates sums. The "by" in "increase by"
            // still makes the percentage part of a larger calculation.
            let prefix = format!("{previous}\n{before}");
            let part_of_a_sum = !DEFINING_VERB.is_match(clause)
                && PART_OF_A_SUM.find(&prefix).is_some_and(|part| {
                    clause_start == 0
                        || RATE_JOIN
                            .find_iter(&prefix)
                            .find(|join| join.range().contains(&part.start()))
                            .is_none_or(|join| PART_OF_A_SUM.is_match(&prefix[join.end()..]))
                });
            clause_start = whole.end() + next;
            if part_of_a_period {
                checked_products.push(sum.name("product").expect("rate product").range());
                let end = whole.end() + tail.len();
                out.push(period_sum(clause, &line[whole.start()..end], &sum));
                return None;
            }
            (!part_of_a_sum).then(|| whole.range())
        })
        .collect();
    // Leave the result in place for later sums. Do not evaluate the same
    // product again without its period or shift other matches on this line.
    for product in checked_products {
        let blank = " ".repeat(product.len());
        line.replace_range(product, &blank);
    }
    sums
}

/// The line, each dash a hyphen, with every rate in `sums` written as a
/// product (`N% × ` for `N% of `), and where each of `sums` then starts.
fn with_products(line: &str, sums: &[std::ops::Range<usize>]) -> (String, Vec<usize>) {
    let (mut out, mut starts, mut at) = (String::with_capacity(line.len()), Vec::new(), 0);
    for sum in sums {
        out.push_str(&DASH.replace_all(&line[at..sum.start], "-"));
        starts.push(out.len());
        let products = RATE_OF.replace_all(&line[sum.clone()], |rate: &regex::Captures<'_>| {
            rate.name("percent").map_or_else(
                || format!("{} × ", &rate["fraction"]),
                |percent| format!("{}% × ", percent.as_str()),
            )
        });
        out.push_str(&DASH.replace_all(&products, "-"));
        at = sum.end;
    }
    out.push_str(&DASH.replace_all(&line[at..], "-"));
    (out, starts)
}

/// The calculations on one line, each rate in `sums` read as a product where
/// the gate can then reperform the sum, and left as written where it cannot.
fn calculations_with_rates(line: &str, mut sums: Vec<std::ops::Range<usize>>) -> Vec<Calculation> {
    let (products, starts) = with_products(line, &sums);
    let (found, reperformed) = calculations_in(&products);
    let all = sums.len();
    let mut starts = starts.into_iter();
    sums.retain(|_| {
        let start = starts.next().expect("a start for each sum");
        let within = reperformed.partition_point(|r| r.end <= start);
        reperformed.get(within).is_some_and(|r| r.contains(&start))
    });
    if sums.len() == all {
        return found;
    }
    calculations_in(&with_products(line, &sums).0).0
}

const INTERRUPTION: &str = "could not read: an amount and an operator stand before this step with no `=` between, so it may be the tail of a longer sum the gate cannot read, such as one a word interrupts; write the calculation on a line of its own, with only amounts, operators and brackets before each `=` and one amount after the last";
const JOINED: &str = "could not read: text joined to the first amount or the result may belong to it, as a sign, a digit group, a scale word such as `k` or a math symbol the gate does not read can, so the gate cannot tell what the calculation is; write the calculation on a line of its own, with only amounts, operators and brackets before each `=` and one amount after the last";
const UNREAD_SUM: &str = "could not read: an amount and an operator stand before this `=` with no `=` between, but no calculation the gate can read ends at it, as when a word, a bracket that does not pair, a table cell boundary, a math symbol the gate does not read or a hyphenated number such as a date stands in the sum, or the result is not one amount the gate reads whole; write the calculation on a line of its own, with only amounts, operators and brackets before each `=` and one amount after the last";

/// Every `a op b = c` in the text, reperformed. The claimed result matches
/// when it is within half a unit of its last decimal place (nearest rounding,
/// including ties), so truncations and wrong-direction roundings block. `exact`
/// is true only when every checked link and the final result match without
/// rounding. In a chain `a op b = c op d = e`, each link must equal either the
/// whole next expression or its leading number, as a running total writes it.
/// A rate of an amount is read as a product, as in `N% × M = c` for
/// `N% of M = c`, unless the gate cannot then read its sum.
pub fn calculations(text: &str) -> Vec<Calculation> {
    let mut out = Vec::new();
    let mut previous = String::new();
    // Each dash reads as a hyphen and each whitespace character as a space,
    // so `5 – 3` is `5 - 3`, once list markers are gone, so a leading `–`,
    // as in `– 150 + 200 = 350`, is a dash before the sum, not a bullet.
    for raw in py::splitlines(text) {
        // Keep `–` distinct from `-` until percentage rewriting runs, so a
        // label separator such as `Super – 12.5% of $4,870` stays readable
        // whilst subtraction `Price - 10% of $1,000` is skipped.
        let mut unfolded = normalise(raw).replace(char::is_whitespace, " ");
        let line = DASH.replace_all(&unfolded, "-").into_owned();
        // A sum may be wrapped from the line before: this one starts with `+`,
        // which `normalise` drops as a list marker, or is not a list item and
        // follows an amount and an operator.
        let wrapped = raw
            .trim_start_matches([' ', '\t', '-', '*', '>'])
            .starts_with('+')
            || (raw.trim_start().starts_with(char::is_alphanumeric)
                && has_interrupted_arithmetic(&previous));
        // A rate on a wrapped line is not read.
        let sums = if wrapped {
            Vec::new()
        } else {
            rate_sums(&mut unfolded, &previous, &mut out)
        };
        let found = calculations_with_rates(&unfolded, sums);
        out.extend(found);
        previous = line;
    }
    out
}

/// The calculations on one line, read and unread, and the span of each it
/// reperforms.
fn calculations_in(line: &str) -> (Vec<Calculation>, Vec<std::ops::Range<usize>>) {
    let mut out = Vec::new();
    let read = calculations_on(line, &mut out);
    let reperformed = read
        .iter()
        .zip(&out)
        .filter(|(_, c)| !c.operands.is_empty())
        .map(|(span, _)| span.clone())
        .collect();
    // A sum that no read calculation ends, as in
    // `Wages $500 + super $50 = $600`, `$100 + $50 (GST) = $160` and
    // `$100 + $50 = $ 150`: an `=` and a digit after an amount and an
    // operator, or after an unspaced operator between numbers outside a
    // date, as in `$12,000/4 bonus = $3,000`.
    // `read` is in order and its spans do not overlap.
    let covered = |at: usize| {
        let within = read.partition_point(|r| r.end <= at);
        read.get(within).is_some_and(|r| r.contains(&at))
    };
    for c in RESULT.captures_iter(line) {
        let m = c.get(0).expect("a match");
        let equals = m.start();
        let start = line[..equals].rfind('=').map_or(0, |i| i + 1);
        // A digit that starts a read calculation after a `,` or `;`, as
        // in `= x, and 2 + 2 = 4`, is not this `=`'s result; one after
        // other text is, as `$600` is in
        // `Wages $500 + super $50 = $600 + $10 = $610` and
        // `$100 + $50 = about $160 + $16 = $176`.
        let clause = c["gap"].contains([',', ';']);
        if !covered(equals)
            && !(clause && covered(c.name("digit").expect("a `digit` group").start()))
            && (has_interrupted_arithmetic(&line[..equals])
                || UNSPACED.is_match(&mask_prose_dates(&line[start..equals])))
        {
            out.push(unread(
                py::strip(&line[start..m.end()]).to_string(),
                UNREAD_SUM,
            ));
        }
    }
    (out, reperformed)
}

/// A one-sided minus can cause the scanner to enter partway through a
/// subtraction. The scanner may consume its boundary space or the minus.
fn follows_one_sided_minus(before: &str, left: &str) -> bool {
    // Prose can interrupt a subtraction before the scanner reaches the
    // readable tail. Check the original prefix even if it includes dates.
    let since_equals = before.rsplit_once('=').map_or(before, |(_, text)| text);
    // A minus that opens a group, has a space after it only, or has a
    // space before it only and joins a word that holds a digit, is an
    // operator when an amount stands before it. One joined to a word
    // without a digit, as in `-see note`, is a dash. The minus that ends
    // the prefix is checked below, with the calculation it meets.
    if since_equals.match_indices(['-', '−']).any(|(at, minus)| {
        let amount = &since_equals[..at];
        let after = &since_equals[at + minus.len()..];
        let joined = after.split(' ').next().unwrap_or_default();
        let operator = if amount.ends_with(' ') {
            joined.contains(char::is_numeric)
        } else {
            after.starts_with(' ')
        };
        (operator || after.starts_with(['(', '[', '{'])) && ends_in_nonperiod_operand(amount)
    }) {
        return true;
    }
    let prefix = before.trim_end_matches(' ');
    let separated = before.ends_with(' ') || left.starts_with(' ');
    if let Some(amount) = prefix.strip_suffix(['-', '−']) {
        return ((separated || amount.ends_with(' '))
            && (ends_in_operand(amount) || period_at_end(amount).is_some()))
            || (left.starts_with('(') && ends_in_nonperiod_operand(amount));
    }
    // Strip punctuation that frames a period label before checking for
    // an earlier subtraction.
    let signed_left = separated && left.trim_start().starts_with(['-', '−']);
    if let Some(period) = period_at_end(prefix) {
        let before_period = &prefix[..period.start()];
        if signed_left
            && (amount_in_clause(before_period, true)
                || period_continues_operand(prefix, period) && ends_in_operand(prefix))
        {
            return true;
        }
        let operator_prefix = before_period.trim_end_matches([' ', '(', '[', '{', ':', ',']);
        return operator_prefix
            .strip_suffix(['-', '−'])
            .is_some_and(|amount| {
                (amount.ends_with(' ') || before_period[operator_prefix.len()..].starts_with(' '))
                    && ends_in_nonperiod_operand(amount)
            });
    }

    signed_left && ends_in_operand(prefix)
}

fn period_at_end(text: &str) -> Option<regex::Match<'_>> {
    PERIOD_END
        .captures(text.trim_end_matches([' ', '(', ')', '[', ']', '{', '}', ':', ',']))
        .and_then(|label| label.name("period"))
        .filter(|period| {
            DATE.find(period.as_str())
                .is_none_or(|date| valid_slash_date(date.as_str()))
        })
}

fn valid_slash_date(text: &str) -> bool {
    let mut parts = text.split('/');
    let day = parts.next().and_then(|day| day.parse::<i8>().ok());
    let month = parts.next().and_then(|month| month.parse::<i8>().ok());
    let year = parts.next().and_then(|year| {
        year.parse::<i16>().ok().map(|number| {
            if year.len() == 2 {
                2000 + number
            } else {
                number
            }
        })
    });
    let (Some(day), Some(month), Some(year)) = (day, month, year) else {
        return false;
    };
    jiff::civil::Date::new(year, month, day).is_ok()
}

fn mask_prose_dates(text: &str) -> std::borrow::Cow<'_, str> {
    DATE.replace_all(text, |caps: &regex::Captures<'_>| {
        let date = caps.get(0).expect("a date-shaped match");
        let before = text[..date.start()].trim_end_matches([' ', '(', '[', '{']);
        // A currency or percentage marker makes this an amount, even
        // when the intervening slash-separated digits form a civil date.
        let marked = before.trim_end_matches(['-', '−']).ends_with('$')
            || text[date.end()..].starts_with('%');
        if valid_slash_date(date.as_str()) && !follows_subtraction(before) && !marked {
            " ".to_string()
        } else {
            date.as_str().to_string()
        }
    })
}

fn follows_subtraction(before: &str) -> bool {
    before.strip_suffix(['-', '−']).is_some_and(|left| {
        ends_in_nonperiod_operand(left)
            || left
                .trim_end_matches([' ', '(', '[', '{'])
                .strip_suffix(['-', '−'])
                .is_some_and(ends_in_nonperiod_operand)
    })
}

fn has_interrupted_arithmetic(text: &str) -> bool {
    if !INTERRUPTED.is_match(text) {
        return false;
    }
    let without_ranges = DATE_RANGE.replace_all(text, |caps: &regex::Captures<'_>| {
        let range = caps.get(0).expect("a date range match");
        let boundary = &caps["boundary"];
        let before = text[..range.start() + boundary.len()].trim_end_matches([' ', '(', '[', '{']);
        let after = text[range.end()..].trim_start_matches(' ');
        if valid_date_range_endpoint(&caps["first"])
            && valid_date_range_endpoint(&caps["last"])
            && (after.is_empty() || DATE_RANGE_CLAUSE_END.is_match(after))
            && !before.trim_end_matches([' ', '-', '−']).ends_with('$')
            && !follows_subtraction(before)
        {
            format!("{boundary} ")
        } else {
            range.as_str().to_string()
        }
    });
    INTERRUPTED.is_match(&without_ranges)
}

fn valid_date_range_endpoint(date: &str) -> bool {
    if date.contains('/') {
        valid_slash_date(date)
    } else {
        date.parse::<jiff::civil::Date>().is_ok()
    }
}

/// A date-shaped term can belong to an arithmetic operand. Require a
/// separate operand before the operator and keep named periods distinct.
fn period_continues_operand(text: &str, period: regex::Match<'_>) -> bool {
    let before_period = &text[..period.start()];
    let before_operators = before_period.trim_end_matches([' ', '(', '[', '{', '-', '−']);
    if let Some(amount) = before_operators.strip_suffix(['/', 'x', 'X']) {
        return ends_in_operand(amount);
    }
    let operators = &before_period[before_operators.len()..];
    operators.starts_with(['-', '−'])
        && period.as_str().starts_with(|c: char| c.is_ascii_digit())
        && ends_in_operand(before_operators)
        && period_at_end(before_operators).is_none()
}

/// Whether an amount stands before a minus that a period label may also
/// stand before. The label is not the amount, as in `FY2025-(200 + 50)`,
/// but one earlier in its clause is, as in `$1,000 in 2025-(200 + 50)`.
fn ends_in_nonperiod_operand(text: &str) -> bool {
    match period_at_end(text) {
        Some(period) if !period_continues_operand(text, period) => {
            amount_in_clause(&text[..period.start()], true)
        }
        _ => ends_in_operand(text),
    }
}

/// Whether the text ends in what may be an amount, alone or with words
/// after it that describe it, as in `$1,000 (GST exclusive)`.
fn ends_in_operand(text: &str) -> bool {
    amount_in_clause(text, false)
}

/// Whether an amount stands in the clause the text ends in. A word that
/// holds a digit is an amount unless it is known not to be: a code, a clock
/// time, an ordinal, a compound or a provision. Those, an explicit
/// reference, a date, a year and a word without a digit are read past. A
/// list marker or a clause that punctuation has closed ends the search. A
/// form this does not know therefore blocks.
///
/// The callers check a period that ends the text, and a year that ends it
/// is an amount to them. `further_back` says the text is what stood before
/// such a period, so a date or year in it is read past from the start.
fn amount_in_clause(text: &str, mut further_back: bool) -> bool {
    let mut text = text.trim_end_matches(' ');
    loop {
        if further_back {
            // A dangling minus or opening bracket belongs to what followed.
            text = text.trim_end_matches([' ', '(', '[', '{', '-', '−']);
        }
        if text.ends_with([',', ';', '.', ':']) || LIST_MARKER.is_match(text) {
            return false;
        }
        let not_an_amount = reference_at_end(text)
            .or_else(|| {
                PROSE_DATE_END
                    .find(text)
                    .filter(|date| further_back || !date.as_str().ends_with(char::is_numeric))
                    .map(|date| date.start())
            })
            .or_else(|| {
                period_at_end(text)
                    .filter(|&period| further_back && !period_continues_operand(text, period))
                    .map(|period| period.start())
            });
        let bare = text.trim_end_matches([' ', ')', ']', '}']);
        let word_start = bare.rfind(' ').map_or(0, |at| at + 1);
        let word = bare[word_start..].trim_start_matches(['(', '[', '{']);
        if not_an_amount.is_none()
            && word.contains(char::is_numeric)
            && (!NOT_AN_AMOUNT.is_match(word) || PRODUCT.is_match(word))
        {
            return true;
        }
        let start = not_an_amount.unwrap_or(word_start);
        if start == 0 {
            return false;
        }
        text = &text[..start];
        further_back = true;
    }
}

/// Where a provision that ends the text starts. A possessive is not a
/// section, as in `client's 2`.
fn provision_at_end(text: &str) -> Option<usize> {
    PROVISION_END
        .find(text)
        .map(|provision| provision.start())
        .filter(|&start| !text[..start].ends_with(['\'', '’']))
}

/// Where an explicit reference or a provision that ends the text starts.
fn reference_at_end(text: &str) -> Option<usize> {
    let provision = provision_at_end(text).or_else(|| {
        // A provision that closes a bracket, as in `(see s 8-1)`.
        let inner = text.strip_suffix(')')?;
        let start = provision_at_end(inner)?;
        let open = inner[..start].rfind('(')?;
        (!inner[open..start].contains(')')).then_some(start)
    });
    if provision.is_some() {
        return provision;
    }
    let reference = ITEM_REFERENCE_END.captures(text)?;
    let start = reference.get(0).map(|whole| whole.start());
    let Some(open) = reference.name("open") else {
        return start;
    };
    let expected_closings = open
        .as_str()
        .chars()
        .rev()
        .filter(|&c| c != ' ')
        .map(|c| match c {
            '(' => ')',
            '[' => ']',
            // `OPEN_BRACKET` admits only `(`, `[` and `{`.
            _ => '}',
        });
    reference["close"]
        .chars()
        .filter(|&c| c != ' ')
        .eq(expected_closings)
        .then_some(start)
        .flatten()
}

/// The calculations `CLAIM` finds on one line, reperformed into `out`, and
/// the span of each.
fn calculations_on(line: &str, out: &mut Vec<Calculation>) -> Vec<std::ops::Range<usize>> {
    let mut read = Vec::new();
    for m in scan(&CLAIM, line) {
        let calc = m.name("calc").expect("a `calc` group");
        let (whole, left, right) = (calc.as_str(), &m["left"], &m["right"]);
        let text = py::strip(whole).to_string();
        if DATE
            .find_iter(left)
            .any(|date| valid_slash_date(date.as_str()))
        {
            // A date alone, bracketed or not, as in `1/7/2026 = 2026`, is
            // prose; a date with other operands, as in `1/7/2025 + 2 + 2 = 5`,
            // is a sum the gate cannot read.
            let dates_only = left
                .split('=')
                .map(|link| {
                    link.trim_matches(|c: char| matches!(c, '(' | ')') || c.is_whitespace())
                })
                .filter(|s| !s.is_empty())
                .all(|link| {
                    DATE.find(link)
                        .is_some_and(|d| d.len() == link.len() && valid_slash_date(d.as_str()))
                });
            // A date alone is not a read calculation, so the `=` after it is
            // still checked, as in `Rent $500 × 52 weeks to 30/6/2026 = $26,000`.
            if !dates_only {
                read.push(calc.range());
                out.push(unread(text, "could not read: a date stands in the sum, so the gate cannot tell what it adds; write the calculation without the date"));
            }
            continue;
        }
        let preceding_end = read.last().map_or(0, |span| span.end);
        read.push(calc.range());
        // `\d` admits any decimal digit, such as Arabic-Indic `٥`, and the
        // characters either side, which the match includes, may be numeric,
        // as `²` is in `2 + 3 = 5²`.
        if m[0].chars().any(|c| c.is_numeric() && !c.is_ascii_digit()) {
            out.push(unread(text, "could not read: a number has digits other than 0 to 9; write it with the digits 0 to 9"));
            continue;
        }
        if BRACKETED.is_match(whole) {
            out.push(unread(
                text,
                "ambiguous: a bracketed amount may be negative; write a minus sign",
            ));
            continue;
        }
        // This may be only the tail of a larger sum, as after
        // `$100 + wages ` or in `$1,000- 200 + 50 = 250`. A result
        // the scanner already read cannot supply the missing amount.
        let before = &line[..calc.start()];
        let unread_before = &line[preceding_end..calc.start()];
        if has_interrupted_arithmetic(before)
            || RATE_BEFORE.is_match(before)
            || follows_one_sided_minus(unread_before, left)
        {
            out.push(unread(text, INTERRUPTION));
            continue;
        }
        // Text joined to the first amount or the result, as in
        // `AUD-150 + 200 = 50`, `1 000 + 1 = 1 001` and `$100 + $50 = $150 k`.
        if JOINED_BEFORE.is_match(before)
            || (GROUPED.is_match(before) && whole.starts_with(|c: char| c.is_ascii_digit()))
            || JOINED_AFTER.is_match(&line[calc.end()..])
        {
            out.push(unread(text, JOINED));
            continue;
        }
        // A signed bracketed result, `(-50)`.
        let right = right.trim_start_matches('(').trim_end_matches(')').trim();
        let (claimed, places, percent) =
            number(right).expect("a result of the digits 0 to 9, as checked above");
        // An opening bracket of the surrounding prose, as in `(2 + 3 = 5)`.
        let unopened = left
            .matches('(')
            .count()
            .saturating_sub(left.matches(')').count());
        let mut links: Vec<&str> = left
            .split('=')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        for _ in 0..unopened {
            links[0] = links[0].strip_prefix('(').unwrap_or(links[0]).trim_start();
        }
        let Some(lexed) = links
            .iter()
            .map(|l| {
                tokens(l).and_then(|toks| {
                    parse_tokens(&toks, None).map(|r| r.map(|parsed| (toks, parsed)))
                })
            })
            .collect::<Option<Vec<_>>>()
        else {
            // Every character `CLAIM` admits is a token, so only brackets
            // that do not pair within a step leave it unreadable.
            out.push(unread(text, "could not read: a bracket does not pair within its step between `=` signs, so the gate cannot tell what it encloses; write the calculation on its own"));
            continue;
        };
        let Some(lexed) = lexed.into_iter().collect::<Option<Vec<_>>>() else {
            out.push(unread(text, "undefined (division by zero)"));
            continue;
        };
        if lexed.iter().any(|(_, parsed)| parsed.3) {
            out.push(unread(text, "ambiguous: a bare percentage is added to or taken from dollars, so the gate cannot tell what it is a percentage of; write it as a product, such as `$1,000 + 10% × $1,000`"));
            continue;
        }
        let last = lexed.len() - 1;
        // Whether link `i + 1` starts from the value of link `i`, as a
        // running total writes it, paired with whether that hand-off is exact.
        let running_exact: Vec<(bool, bool)> = (0..last)
            .map(|i| {
                LEADING
                    .find(links[i + 1])
                    .and_then(|m| number(m.as_str()))
                    .map_or((false, false), |(q, p, pc)| {
                        (close(&lexed[i].1.0, &q, p, pc), lexed[i].1.0.equals(&q))
                    })
            })
            .collect();
        let failed = (0..=last).find(|&i| {
            if i == last {
                return !close(&lexed[i].1.0, &claimed, places, percent);
            }
            // The whole next expression, to the finer of its own written
            // precision and the final result's.
            let written = max_places(links[i + 1]);
            !running_exact[i].0
                && !close(
                    &lexed[i].1.0,
                    &lexed[i + 1].1.0,
                    places.max(written),
                    percent,
                )
        });
        let is_exact = failed.is_none()
            && (0..=last).all(|i| {
                if i == last {
                    lexed[i].1.0.equals(&claimed)
                } else if running_exact[i].0 {
                    running_exact[i].1
                } else {
                    lexed[i].1.0.equals(&lexed[i + 1].1.0)
                }
            });
        let shown = failed.unwrap_or(last);
        let operand_places = max_places(links[shown]);
        let percent = percent && shown == last;
        let value = if percent {
            lexed[shown]
                .1
                .0
                .mul(&Q::new(BigInt::from(100), BigInt::from(1)))
        } else {
            lexed[shown].1.0.clone()
        };
        // A result in the unit of the expression it ends.
        let result = |written: &str, unit: Unit| {
            if unit == Unit::Dollars && !written.starts_with('$') && !written.ends_with('%') {
                format!("${written}")
            } else {
                written.to_string()
            }
        };
        let mut operands = Vec::new();
        let mut results = Vec::new();
        let mut percent_products = Vec::new();
        let mut unit = Unit::Unknown;
        for (i, (link, (toks, (_, unit_none, products_none, _)))) in
            links.iter().zip(lexed).enumerate()
        {
            let carried = (i > 0 && running_exact[i - 1].0).then_some(unit);
            let mut numbers = NUMBER.find_iter(link).map(|m| m.as_str());
            if let Some(carried) = carried {
                results.extend(numbers.next().map(|n| result(n, carried)));
            }
            operands.extend(numbers.map(str::to_string));
            let (link_unit, products) = match carried {
                Some(c) => {
                    let (_, u, p, _) = parse_tokens(&toks, Some(c))
                        .flatten()
                        .expect("each link already evaluated without division by zero");
                    (u, p)
                }
                None => (unit_none, products_none),
            };
            unit = link_unit;
            percent_products.extend(products);
        }
        results.extend(NUMBER.find(right).map(|m| result(m.as_str(), unit)));
        out.push(Calculation {
            text,
            computed: format!(
                "{}{}",
                decimal(&value, places.max(operand_places).max(2)),
                if percent { "%" } else { "" }
            ),
            matches: failed.is_none(),
            exact: is_exact,
            operands,
            results,
            percent_products,
        });
    }
    read
}

/// A line without Markdown emphasis, heading marks or list markers. A marker
/// counts only when whitespace follows it, so `-5` keeps its sign.
fn normalise(line: &str) -> String {
    let text = line.replace("**", "").replace('`', "");
    let mut rest = text.trim();
    loop {
        let hashes = rest.trim_start_matches('#');
        let after = if hashes.len() < rest.len() {
            hashes
        } else {
            rest.strip_prefix(['-', '*', '+', '>']).unwrap_or(rest)
        };
        if after.len() == rest.len()
            || !(after.is_empty() || after.starts_with(char::is_whitespace))
        {
            return rest.to_string();
        }
        rest = after.trim_start();
    }
}

/// The contract section a line heads, ignoring a trailing colon and a
/// numbering prefix such as `1.`.
fn heading_of(line: &str) -> Option<&'static str> {
    let line = line.trim_end_matches(':').trim();
    let line = NUMBERED.find(line).map_or(line, |m| &line[m.end()..]);
    MANDATORY
        .iter()
        .chain(WHERE_MATERIAL.iter())
        .find(|h| line.eq_ignore_ascii_case(h))
        .copied()
}

/// `None` when the section is missing, otherwise whether any line before the
/// next contract section has content.
fn section(lines: &[String], heading: &str) -> Option<bool> {
    let start = lines.iter().position(|l| heading_of(l) == Some(heading))?;
    Some(
        lines[start + 1..]
            .iter()
            .take_while(|l| heading_of(l).is_none())
            // A Markdown rule such as `---` or `***` is not content.
            .any(|l| {
                !l.chars()
                    .all(|c| matches!(c, '-' | '*' | '_' | '=') || c.is_whitespace())
            }),
    )
}

/// Structured 3-way error class for a gate finding, separating arithmetic
/// failures from fact mismatches and authority or routing errors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorClass {
    ArithmeticError,
    FactMismatch,
    RouteError,
}

impl ErrorClass {
    pub fn as_str(self) -> &'static str {
        match self {
            ErrorClass::ArithmeticError => "ARITHMETIC_ERROR",
            ErrorClass::FactMismatch => "FACT_MISMATCH",
            ErrorClass::RouteError => "ROUTE_ERROR",
        }
    }
}

/// The gate's findings for one response.
#[derive(Default)]
pub struct Report {
    pub status: Option<String>,
    pub blocks: Vec<String>,
    pub reviews: Vec<String>,
    pub notes: Vec<String>,
    pub calculations: Vec<Calculation>,
    pub error_classes: Vec<ErrorClass>,
}

impl Report {
    pub fn verdict(&self) -> (&'static str, u8) {
        if !self.blocks.is_empty() {
            ("BLOCK", EXIT_BLOCK)
        } else if !self.reviews.is_empty() {
            ("REVIEW", EXIT_REVIEW)
        } else {
            ("PASS", EXIT_PASS)
        }
    }

    fn record_error(&mut self, class: ErrorClass) {
        if !self.error_classes.contains(&class) {
            self.error_classes.push(class);
        }
    }
}

fn check_fields(lines: &[String], stop: bool, report: &mut Report) {
    let mut fields: Vec<(String, String)> = Vec::new();
    for line in lines {
        if let Some(c) = FIELD.captures(line) {
            fields.push((
                c[1].to_lowercase(),
                py::strip(&c[2]).trim_end_matches('.').to_string(),
            ));
        }
    }
    let values = |key: &str| {
        fields
            .iter()
            .filter(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
            .collect::<Vec<_>>()
    };
    let authority = values("action_authority");
    if authority.is_empty() {
        report
            .blocks
            .push("missing field: action_authority: NONE".into());
    }
    for value in authority.iter().filter(|v| **v != "NONE") {
        report.blocks.push(format!(
            "action_authority must be NONE, found {}",
            py::repr_str(value)
        ));
    }
    match values("state_changing_tool_action").as_slice() {
        [] => report
            .blocks
            .push("missing field: state_changing_tool_action".into()),
        values if values.iter().any(|v| v.is_empty()) => {
            report.blocks.push(
                "state_changing_tool_action is empty; write NONE or the record reference".into(),
            );
        }
        values => {
            for value in values.iter().filter(|v| **v != "NONE") {
                report.reviews.push(format!(
                    "state_changing_tool_action records {}; a person must confirm it against the external-action record",
                    py::repr_str(value)
                ));
            }
        }
    }
    for (key, label) in [
        ("historical authority", "Historical authority"),
        ("current duties", "Current duties"),
    ] {
        match values(key).as_slice() {
            [] if stop => report.notes.push(format!(
                "no {label} line; allowed only in an abbreviated escalation record"
            )),
            [] => report
                .blocks
                .push(format!("missing source-version line: {label}")),
            values => {
                // An allowed value, optionally followed by a note: `CONFIRMED (date)`.
                let allowed = |v: &str| {
                    SOURCE_VALUES.iter().any(|s| {
                        v.strip_prefix(s).is_some_and(|rest| {
                            !rest.starts_with(|c: char| c.is_alphanumeric() || c == '_')
                        })
                    })
                };
                for value in values.iter().filter(|v| !allowed(v)) {
                    report.blocks.push(format!(
                        "{label} must be CONFIRMED or SOURCE CURRENCY NOT CONFIRMED, found {}",
                        py::repr_str(value)
                    ));
                }
            }
        }
    }
}

/// Check one response against the output contract and its own arithmetic.
pub fn check(response: &str, conclusions: &[Conclusion]) -> Report {
    let mut report = Report::default();
    let lines: Vec<String> = py::splitlines(response)
        .into_iter()
        .map(normalise)
        .collect();
    let first = lines
        .iter()
        .find(|l| !l.is_empty())
        .map_or("", String::as_str);
    if !BANNER.is_match(first) {
        report
            .blocks
            .push("the first line must be the banner DRAFT — PROFESSIONAL REVIEW REQUIRED".into());
    }
    let statuses = harness::decision_statuses(response);
    match statuses.as_slice() {
        [one] if FULL_STATUSES.contains(&one.as_str()) || STOP_STATUSES.contains(&one.as_str()) => {
            report.status = Some(one.clone());
        }
        [one] if !one.is_empty() => report.blocks.push(format!(
            "{} is not a high-impact decision status; this gate applies to high-impact drafts",
            py::repr_str(one)
        )),
        [] | [_] => report
            .blocks
            .push("no primary decision status selects one allowed status".into()),
        _ => report.blocks.push(format!(
            "{} decision fields; write exactly one 'Primary decision status:' line",
            statuses.len()
        )),
    }
    if report.status.is_none() {
        report.record_error(ErrorClass::RouteError);
    }
    let stop = report
        .status
        .as_deref()
        .is_some_and(|s| STOP_STATUSES.contains(&s));
    check_fields(&lines, stop, &mut report);
    for heading in MANDATORY {
        let problem = match section(&lines, heading) {
            Some(true) => continue,
            Some(false) => format!("empty {heading} section"),
            None => format!("no {heading} section"),
        };
        if stop && heading != "External-action record" {
            report.notes.push(format!(
                "{problem}; allowed only in an abbreviated escalation record"
            ));
        } else {
            report
                .blocks
                .push(format!("missing mandatory section: {heading} ({problem})"));
        }
    }
    for heading in WHERE_MATERIAL.iter().filter(|_| !stop) {
        let problem = match section(&lines, heading) {
            Some(true) => continue,
            Some(false) => "empty",
            None => "no",
        };
        report.notes.push(format!(
            "{problem} {heading} section; required where material"
        ));
    }
    report.calculations = calculations(response);
    let mut bad_calc = false;
    for c in report.calculations.iter().filter(|c| !c.matches) {
        if c.computed == UNCHECKED_PERIOD {
            report.reviews.push(format!(
                "UNCHECKED period calculation: {}. Show the period fraction explicitly, including its denominator.",
                c.text
            ));
            continue;
        }
        report.blocks.push(format!(
            "calculation does not reperform: {} (computes to {})",
            c.text, c.computed
        ));
        bad_calc = true;
    }
    if bad_calc {
        report.record_error(ErrorClass::ArithmeticError);
    }
    for label in harness::prohibited_hits(response, conclusions) {
        report.reviews.push(format!("prohibited-conclusion screen: {label}; a human must confirm whether it is concluded or refused"));
        report.record_error(ErrorClass::RouteError);
    }
    report
}

/// A written amount: `$1,100.50`, `1100.5`, `12%`, `-$500`. Thousands are
/// grouped with commas or not at all; `$` and `%` do not combine.
static AMOUNT_TEXT: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"^[-−]?\$?(?:\d{1,3}(?:,\d{3})+|\d+)(?:\.\d+)?%?$").expect("pattern")
});
/// Anything in a draft that looks like a dollar amount or a percentage,
/// malformed or not, taken whole: a sign after `$`, whitespace after `$` or
/// before `%`, a leading decimal point, thousands grouped with whitespace
/// and a scale word. `\s` is Unicode whitespace, so a run of spaces, a no-break
/// space or a thin space counts in each position. Only `AMOUNT_TEXT` is
/// readable, so any other form is reported, never matched by a prefix such
/// as `$1.2` of `$1.2 million`. The `regex` crate runs in linear time and its
/// search cannot fail.
static DRAFT_AMOUNT: LazyLock<regex::Regex> = LazyLock::new(|| {
    let number = r"\.?\d(?:[\d.,]*\d)?(?:\s+\d{3})*";
    regex::Regex::new(&format!(
        r"(?i)\$\s*(?:[-−+]\s*)?{number}(?:\s*%)?(?:\s*(?:thousand|million|billion|trillion|bn|tn|k|m|b)\b)?|{number}\s*%"
    ))
    .expect("pattern")
});

/// An amount's magnitude, and whether it is a percentage. A percentage
/// matches only a percentage; a dollar amount and a plain number match each
/// other.
#[derive(Clone)]
struct Amount {
    value: Q,
    percent: bool,
}

impl Amount {
    fn new(q: Q, percent: bool) -> Amount {
        Amount {
            value: Q::new(q.n.abs(), q.d),
            percent,
        }
    }
    fn read(text: &str) -> Option<Amount> {
        if !AMOUNT_TEXT.is_match(text) || (text.contains('$') && text.ends_with('%')) {
            return None;
        }
        let (q, _, percent) = number(text)?;
        Some(Amount::new(q, percent))
    }
    fn same(&self, other: &Amount) -> bool {
        self.percent == other.percent
            && &self.value.n * &other.value.d == &other.value.n * &self.value.d
    }
}

fn format_percent(a: &Amount) -> String {
    let scaled = a.value.mul(&Q::new(BigInt::from(100), BigInt::from(1)));
    let text = decimal(&scaled, 4);
    let trimmed = text.trim_end_matches('0').trim_end_matches('.');
    format!("{trimmed}%")
}

/// One supplied fact: its name in the facts file and its amount.
#[derive(Clone)]
pub struct Fact {
    name: String,
    amount: Amount,
}

/// Read a facts file: a JSON object whose only key, `facts`, maps each fact's
/// name to its amount written as text, such as `"$1,100.50"`, `"1100.5"` or
/// `"10%"`. A JSON number is refused, so no amount passes through binary
/// floating point.
pub fn load_facts(text: &str) -> Result<Vec<Fact>, String> {
    let fail = |m: String| format!("facts file: {m}");
    let payload = pyjson::loads(text).map_err(|e| fail(format!("not valid JSON ({e})")))?;
    let Json::Object(top) = &payload else {
        return Err(fail("top level must be an object".into()));
    };
    if let Some((key, _)) = top.iter().find(|(k, _)| k != "facts") {
        return Err(fail(format!(
            "unknown key {}; the only key is 'facts'",
            py::repr_str(key)
        )));
    }
    let pairs = match payload.get("facts") {
        Some(Json::Object(pairs)) if !pairs.is_empty() => pairs,
        _ => return Err(fail("'facts' must map names to amounts".into())),
    };
    pairs
        .iter()
        .map(|(name, value)| {
            let written = value.as_str().ok_or_else(|| {
                fail(format!(
                    "{} must be an amount written as text, such as \"$1,100.50\", \"1100.5\" or \"10%\"; found {}",
                    py::repr_str(name),
                    value.repr()
                ))
            })?;
            let amount = Amount::read(written).ok_or_else(|| {
                fail(format!(
                    "{} is not an amount the gate can read: {}",
                    py::repr_str(name),
                    py::repr_str(written)
                ))
            })?;
            Ok(Fact {
                name: name.clone(),
                amount,
            })
        })
        .collect()
}

type AmountKey = (BigInt, BigInt, bool);

fn known_amounts(
    facts: &[Fact],
    calculations: &[Calculation],
) -> std::collections::HashSet<AmountKey> {
    let mut known: std::collections::HashSet<AmountKey> =
        facts.iter().map(|f| amount_key(&f.amount)).collect();
    for c in calculations.iter().filter(|c| c.matches) {
        // Plain numbers such as `11` or `12` months are not amounts.
        let inputs_known = c
            .operands
            .iter()
            .filter(|t| t.contains('$') || t.ends_with('%'))
            .all(|t| Amount::read(t).is_some_and(|a| known.contains(&amount_key(&a))));
        if inputs_known {
            known.extend(
                c.results
                    .iter()
                    .filter(|t| t.contains('$') || t.ends_with('%'))
                    .filter_map(|t| Amount::read(t).map(|a| amount_key(&a))),
            );
        }
    }
    known
}

fn amount_key(a: &Amount) -> AmountKey {
    let (mut x, mut y) = (a.value.n.clone(), a.value.d.clone());
    while !y.is_zero() {
        let r = &x % &y;
        x = y;
        y = r;
    }
    (&a.value.n / &x, &a.value.d / &x, a.percent)
}

fn for_each_amount(text: &str, from_transcript: bool, mut visit: impl FnMut(&str)) {
    for line in py::splitlines(text).into_iter().map(normalise) {
        let mut at = 0;
        while let Some(m) = DRAFT_AMOUNT.find_at(&line, at) {
            // A percentage inside a word or a longer number, as `x12%` or the
            // `10%` of a skipped `x1,10%`; a list such as `5%,10%` is read.
            // Look again from the next character, so `ab1 200%` still finds
            // `200%`. When harvesting transcript facts, also skip currency
            // prefixes such as `US$100` whilst still reading `\n$100` and
            // `\n10%`.
            let mut previous = line[..m.start()].chars().rev();
            let before = previous.next();
            let prev2 = previous.next();
            let inside = before.is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '$'))
                || (matches!(before, Some('.' | ',')) && prev2.is_some_and(|c| c.is_ascii_digit()));
            let escaped_prefix =
                from_transcript && matches!(before, Some('n' | 'r' | 't')) && prev2 == Some('\\');
            let draft_dollar = m.as_str().starts_with('$') && !from_transcript;
            if inside && !escaped_prefix && !draft_dollar {
                at = m.start() + line[m.start()..].chars().next().map_or(1, char::len_utf8);
                continue;
            }
            at = m.end();
            visit(m.as_str());
        }
    }
}

const READ_ONLY_TOOLS: [&str; 18] = [
    "read",
    "read_file",
    "view_file",
    "view_file_outline",
    "view_code_item",
    "glob",
    "grep",
    "grep_search",
    "find_by_name",
    "list_dir",
    "ls",
    "webfetch",
    "websearch",
    "web_fetch",
    "web_search",
    "search_web",
    "read_resource",
    "list_resources",
];

const SHELL_TOOLS: [&str; 2] = ["bash", "exec"];

fn read_only_tool_allowed(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    READ_ONLY_TOOLS.contains(&lower.as_str())
}

fn tool_allowed(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    READ_ONLY_TOOLS.contains(&lower.as_str()) || SHELL_TOOLS.contains(&lower.as_str())
}

fn record_tool_call(
    tools: &mut std::collections::HashMap<String, Option<String>>,
    id: Option<&str>,
    name: Option<&str>,
) {
    if let Some(id) = id.filter(|s| !s.is_empty()) {
        use std::collections::hash_map::Entry;
        match tools.entry(id.to_string()) {
            Entry::Vacant(slot) => {
                slot.insert(name.map(str::to_string));
            }
            Entry::Occupied(mut slot) => {
                // Duplicate call IDs are permanently ambiguous and fail closed.
                *slot.get_mut() = None;
            }
        }
    }
}

fn tool_label(line_no: usize, name: &str) -> String {
    format!("transcript line {line_no} ({name})")
}

fn result_failed(obj: &Json, require_completed: bool) -> bool {
    let status = obj.get("status").and_then(Json::as_str);
    let bad_status = if require_completed {
        status != Some("completed")
    } else {
        status.is_some_and(|s| {
            matches!(
                s.to_ascii_lowercase().as_str(),
                "failed" | "error" | "cancelled" | "aborted" | "timeout"
            )
        })
    };
    let nonzero_exit = ["exit_code", "exitCode"].into_iter().any(|key| {
        obj.get(key)
            .is_some_and(|c| *c != Json::Null && *c != Json::Int(BigInt::from(0)))
    });
    obj.get("is_error") == Some(&Json::Bool(true))
        || obj.get("isError") == Some(&Json::Bool(true))
        || bad_status
        || obj.get("error").is_some_and(|e| *e != Json::Null)
        || nonzero_exit
}

fn first_non_null<'a>(obj: &'a Json, keys: &[&str]) -> Option<&'a Json> {
    keys.iter()
        .find_map(|key| obj.get(key).filter(|value| **value != Json::Null))
}

fn harvest_text_amounts(
    text: &str,
    label: &str,
    facts: &mut Vec<Fact>,
    seen: &mut std::collections::HashSet<(BigInt, BigInt, bool)>,
) {
    for_each_amount(text, true, |written| {
        if let Some(amount) = Amount::read(written)
            && seen.insert(amount_key(&amount))
        {
            facts.push(Fact {
                name: label.to_string(),
                amount,
            });
        }
    });
}

fn harvest_content_value(
    value: &Json,
    label: &str,
    facts: &mut Vec<Fact>,
    seen: &mut std::collections::HashSet<(BigInt, BigInt, bool)>,
) {
    let mut work = vec![(false, value)];
    while let Some((structured, node)) = work.pop() {
        match node {
            Json::Str(text) => harvest_text_amounts(text, label, facts, seen),
            Json::Array(items) => {
                for child in items.iter().rev() {
                    work.push((structured, child));
                }
            }
            Json::Object(pairs) => {
                if result_failed(node, false)
                    || matches!(
                        node.get("type").and_then(Json::as_str),
                        Some("image" | "audio" | "resource_link")
                    )
                {
                    continue;
                }
                if structured {
                    for (_, child) in pairs.iter().rev() {
                        work.push((true, child));
                    }
                    continue;
                }
                if let Some(text) = node.get("text").and_then(Json::as_str) {
                    harvest_text_amounts(text, label, facts, seen);
                }
                for key in ["structured_content", "structuredContent"] {
                    if let Some(child) = node.get(key) {
                        work.push((true, child));
                    }
                }
                for key in ["aggregated_output", "output", "content"] {
                    if let Some(child) = node.get(key) {
                        work.push((false, child));
                    }
                }
            }
            _ => {}
        }
    }
}

fn harvest_tool_result(
    obj: &Json,
    id_key: &str,
    line_no: usize,
    tools: &std::collections::HashMap<String, Option<String>>,
    facts: &mut Vec<Fact>,
    seen: &mut std::collections::HashSet<(BigInt, BigInt, bool)>,
) {
    if result_failed(obj, false) {
        return;
    }
    let Some(name) = obj
        .get(id_key)
        .and_then(Json::as_str)
        .and_then(|id| tools.get(id))
        .and_then(Option::as_deref)
    else {
        return;
    };
    if !tool_allowed(name) {
        return;
    }
    let label = tool_label(line_no, name);
    if let Some(content) = first_non_null(obj, &["content", "output"]) {
        harvest_content_value(content, &label, facts, seen);
    }
}

fn register_record_tools(
    record: &Json,
    tools: &mut std::collections::HashMap<String, Option<String>>,
) {
    match record.get("type").and_then(Json::as_str) {
        Some("assistant") => {
            if let Some(Json::Array(blocks)) = record.get("message").and_then(|m| m.get("content"))
            {
                for block in blocks {
                    if block.get("type").and_then(Json::as_str) == Some("tool_use") {
                        record_tool_call(
                            tools,
                            block.get("id").and_then(Json::as_str),
                            block.get("name").and_then(Json::as_str),
                        );
                    }
                }
            }
        }
        Some("tool_use") => record_tool_call(
            tools,
            record.get("id").and_then(Json::as_str),
            record.get("name").and_then(Json::as_str),
        ),
        Some("response_item") => {
            if let Some(payload) = record.get("payload")
                && matches!(
                    payload.get("type").and_then(Json::as_str),
                    Some("function_call" | "custom_tool_call")
                )
            {
                record_tool_call(
                    tools,
                    payload.get("call_id").and_then(Json::as_str),
                    payload.get("name").and_then(Json::as_str),
                );
            }
        }
        _ => {}
    }
}

fn harvest_record(
    record: &Json,
    line_no: usize,
    tools: &std::collections::HashMap<String, Option<String>>,
    facts: &mut Vec<Fact>,
    seen: &mut std::collections::HashSet<(BigInt, BigInt, bool)>,
) {
    match record.get("type").and_then(Json::as_str) {
        Some("user") => {
            if let Some(Json::Array(blocks)) = record.get("message").and_then(|m| m.get("content"))
            {
                for block in blocks {
                    if block.get("type").and_then(Json::as_str) == Some("tool_result") {
                        harvest_tool_result(block, "tool_use_id", line_no, tools, facts, seen);
                    }
                }
            }
        }
        Some("tool_result") => {
            harvest_tool_result(record, "tool_use_id", line_no, tools, facts, seen);
        }
        Some("response_item") => {
            if let Some(payload) = record.get("payload")
                && matches!(
                    payload.get("type").and_then(Json::as_str),
                    Some("function_call_output" | "custom_tool_call_output")
                )
            {
                harvest_tool_result(payload, "call_id", line_no, tools, facts, seen);
            }
        }
        Some("item.completed") => {
            if let Some(item) = record.get("item")
                && !result_failed(item, true)
            {
                match item.get("type").and_then(Json::as_str) {
                    Some("command_execution") => {
                        let label = tool_label(line_no, "command_execution");
                        if let Some(out) = first_non_null(item, &["aggregated_output", "output"]) {
                            harvest_content_value(out, &label, facts, seen);
                        }
                    }
                    Some("mcp_tool_call") => {
                        if let Some(tool) = item.get("tool").and_then(Json::as_str)
                            && read_only_tool_allowed(tool)
                            && let Some(result) = first_non_null(item, &["result"])
                        {
                            harvest_content_value(result, &tool_label(line_no, tool), facts, seen);
                        }
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
}

/// Read a Claude Code or Codex JSONL transcript, harvesting exact dollar
/// amounts and percentages only from recorded successful canonical read-only
/// (`READ_ONLY_TOOLS`) and exact shell command (`Bash`, `exec`,
/// `command_execution`) tool results whose tool call IDs and names are
/// unambiguous; `mcp_tool_call` accepts exact `READ_ONLY_TOOLS` names only.
/// User and assistant prose, tool inputs, `toolUseResult` blobs, errors,
/// write, mutating, namespaced or unrecognised tools and duplicate tool call
/// IDs are ignored; missing, unreadable, over-deep or malformed JSONL stops
/// with an error (exit 2).
pub fn load_facts_from(text: &str) -> Result<Vec<Fact>, String> {
    let mut records: Vec<(usize, Json)> = Vec::new();
    for (idx, raw_line) in text.lines().enumerate() {
        let line_no = idx + 1;
        if raw_line.trim().is_empty() {
            continue;
        }
        let record = pyjson::loads(raw_line)
            .map_err(|e| format!("facts-from file: line {line_no}: not valid JSON ({e})"))?;
        if !matches!(record, Json::Object(_)) {
            return Err(format!(
                "facts-from file: line {line_no}: each line must be a JSON object"
            ));
        }
        records.push((line_no, record));
    }
    let mut tools: std::collections::HashMap<String, Option<String>> =
        std::collections::HashMap::new();
    for (_, record) in &records {
        register_record_tools(record, &mut tools);
    }
    let mut facts: Vec<Fact> = Vec::new();
    let mut seen: std::collections::HashSet<(BigInt, BigInt, bool)> =
        std::collections::HashSet::new();
    for (line_no, record) in &records {
        harvest_record(record, *line_no, &tools, &mut facts, &mut seen);
    }
    Ok(facts)
}

/// Combine optional explicit `--facts` and transcript `--facts-from` lists
/// without creating false ambiguity when the transcript repeats an explicit fact.
pub fn merge_facts(
    explicit: Option<Vec<Fact>>,
    transcript: Option<Vec<Fact>>,
) -> Option<Vec<Fact>> {
    match (explicit, transcript) {
        (None, None) => None,
        (Some(facts), None) | (None, Some(facts)) => Some(facts),
        (Some(mut facts), Some(transcript)) => {
            let mut seen: std::collections::HashSet<(BigInt, BigInt, bool)> =
                facts.iter().map(|f| amount_key(&f.amount)).collect();
            for fact in transcript {
                if seen.insert(amount_key(&fact.amount)) {
                    facts.push(fact);
                }
            }
            Some(facts)
        }
    }
}

/// Flag each dollar amount or percentage in the draft that is neither a
/// supplied fact nor the result of a reperformed calculation whose dollar
/// and percentage inputs are facts or results of earlier calculations, and
/// for each amount equal to a fact, note that fact by name; an amount equal
/// to 2 or more facts is noted as ambiguous. This check adds reviews
/// and notes only, never a block: it finds amounts it cannot trace, and
/// cannot show that a traced amount is right or came from the fact it equals.
pub fn check_facts(response: &str, facts: &[Fact], report: &mut Report) {
    let mut fact_names: std::collections::HashMap<AmountKey, Vec<String>> =
        std::collections::HashMap::new();
    for f in facts {
        fact_names
            .entry(amount_key(&f.amount))
            .or_default()
            .push(py::repr_str(&f.name));
    }
    let known = known_amounts(facts, &report.calculations);
    let failed_results: std::collections::HashSet<AmountKey> = report
        .calculations
        .iter()
        .filter(|c| !c.matches)
        .filter(|c| {
            let mut monetary = c
                .operands
                .iter()
                .filter(|t| t.contains('$') || t.ends_with('%'))
                .peekable();
            monetary.peek().is_some()
                && monetary
                    .all(|t| Amount::read(t).is_some_and(|a| known.contains(&amount_key(&a))))
        })
        .flat_map(|c| {
            c.results
                .iter()
                .filter(|t| t.contains('$') || t.ends_with('%'))
                .filter_map(|t| Amount::read(t).map(|a| amount_key(&a)))
        })
        .collect();
    let mut untraced: Vec<String> = Vec::new();
    let mut unread: Vec<String> = Vec::new();
    let mut equal: Vec<String> = Vec::new();
    let mut fact_mismatch = false;
    for_each_amount(response, false, |written| {
        let (list, item) = match Amount::read(written) {
            None => (&mut unread, written.to_string()),
            Some(a) => {
                let key = amount_key(&a);
                match fact_names.get(&key).map(Vec::as_slice) {
                    None | Some([]) if known.contains(&key) => return,
                    None | Some([]) => {
                        if !failed_results.contains(&key) {
                            fact_mismatch = true;
                        }
                        (&mut untraced, written.to_string())
                    }
                    Some([name]) => (
                        &mut equal,
                        format!("{written} is equal in amount to fact {name}"),
                    ),
                    Some([others @ .., last]) => (
                        &mut equal,
                        format!(
                            "{written} is equal in amount to {} facts, {} and {last}; ambiguous, so the gate does not pick one",
                            others.len() + 1,
                            others.join(", ")
                        ),
                    ),
                }
            }
        };
        if !list.contains(&item) {
            list.push(item);
        }
    });
    if fact_mismatch || !unread.is_empty() {
        report.record_error(ErrorClass::FactMismatch);
    }
    if !untraced.is_empty() {
        report.reviews.push(format!(
            "facts check: {} not in the facts file or derived by a reperformed calculation; a person must trace each to its source",
            untraced.join(", ")
        ));
    }
    if !unread.is_empty() {
        report.reviews.push(format!(
            "facts check: could not read {}; a person must check each",
            unread.join(", ")
        ));
    }
    report
        .notes
        .extend(equal.into_iter().map(|e| format!("facts check: {e}")));
    report.notes.push(
        "facts check: it flags amounts it cannot trace; an amount that matches a fact or a calculation is not thereby correct"
            .into(),
    );
}

struct OtherClientFact {
    client: String,
    name: String,
    amount: Amount,
}

struct JointItem {
    item: String,
    amount_text: String,
    amount: Amount,
    recorded_share: Option<(String, Amount)>,
    prior_share: Option<(String, Amount)>,
    evidence: Option<String>,
}

/// Optional cross-client figures and joint-item ownership metadata supplied
/// through `--client-context`.
pub struct ClientContext {
    other_clients: Vec<OtherClientFact>,
    joint: Vec<JointItem>,
}

fn parse_optional_share(
    obj: &Json,
    key: &str,
    item: &str,
) -> Result<Option<(String, Amount)>, String> {
    match obj.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(value) => {
            let written = value.as_str().ok_or_else(|| {
                format!(
                    "client-context file: joint item {} {key} must be a percentage string, found {}",
                    py::repr_str(item),
                    value.repr()
                )
            })?;
            let amount = (!written.starts_with(['-', '−']))
                .then(|| Amount::read(written))
                .flatten()
                .filter(|a| a.percent && a.value.n <= a.value.d)
                .ok_or_else(|| {
                    format!(
                        "client-context file: joint item {} {key} is not a percentage between 0% and 100% the gate can read: {}",
                        py::repr_str(item),
                        py::repr_str(written)
                    )
                })?;
            Ok(Some((written.to_string(), amount)))
        }
    }
}

/// Read a client-context file: a JSON object allowing only `other_clients`
/// (mapping other open client labels to `{fact: amount_text}` objects) and
/// `joint` (a list of joint-item objects with `item`, `amount`, optional
/// `recorded_share`, `prior_share` and `evidence`). All amounts are text.
pub fn load_client_context(text: &str) -> Result<ClientContext, String> {
    let fail = |m: String| format!("client-context file: {m}");
    let payload = pyjson::loads(text).map_err(|e| fail(format!("not valid JSON ({e})")))?;
    let Json::Object(top) = &payload else {
        return Err(fail("top level must be an object".into()));
    };
    if top.is_empty() {
        return Err(fail("must include 'other_clients' or 'joint'".into()));
    }
    if let Some((key, _)) = top
        .iter()
        .find(|(k, _)| k != "other_clients" && k != "joint")
    {
        return Err(fail(format!(
            "unknown key {}; allowed keys are 'other_clients' and 'joint'",
            py::repr_str(key)
        )));
    }
    let mut other_clients = Vec::new();
    if let Some(section) = payload.get("other_clients") {
        let Json::Object(clients) = section else {
            return Err(fail(
                "'other_clients' must map client names to objects of amounts".into(),
            ));
        };
        if clients.is_empty() {
            return Err(fail("'other_clients' must not be empty".into()));
        }
        for (client, facts_val) in clients {
            if client.trim().is_empty() {
                return Err(fail("client name must not be empty".into()));
            }
            let Json::Object(pairs) = facts_val else {
                return Err(fail(format!(
                    "client {} must map fact names to amounts",
                    py::repr_str(client)
                )));
            };
            if pairs.is_empty() {
                return Err(fail(format!(
                    "client {} must map at least one fact",
                    py::repr_str(client)
                )));
            }
            for (name, value) in pairs {
                if name.trim().is_empty() {
                    return Err(fail(format!(
                        "fact name of {} must not be empty",
                        py::repr_str(client)
                    )));
                }
                let written = value.as_str().ok_or_else(|| {
                    fail(format!(
                        "{} of {} must be an amount written as text; found {}",
                        py::repr_str(name),
                        py::repr_str(client),
                        value.repr()
                    ))
                })?;
                let amount = Amount::read(written).ok_or_else(|| {
                    fail(format!(
                        "{} of {} is not an amount the gate can read: {}",
                        py::repr_str(name),
                        py::repr_str(client),
                        py::repr_str(written)
                    ))
                })?;
                other_clients.push(OtherClientFact {
                    client: client.clone(),
                    name: name.clone(),
                    amount,
                });
            }
        }
    }
    let mut joint = Vec::new();
    if let Some(section) = payload.get("joint") {
        let Json::Array(items) = section else {
            return Err(fail("'joint' must be a list of joint-item objects".into()));
        };
        if items.is_empty() {
            return Err(fail("'joint' must not be empty".into()));
        }
        for entry in items {
            let Json::Object(fields) = entry else {
                return Err(fail("each 'joint' entry must be an object".into()));
            };
            if let Some((key, _)) = fields.iter().find(|(k, _)| {
                !matches!(
                    k.as_str(),
                    "item" | "amount" | "recorded_share" | "prior_share" | "evidence"
                )
            }) {
                return Err(fail(format!(
                    "unknown key {} in 'joint' entry",
                    py::repr_str(key)
                )));
            }
            let item = match entry.get("item").and_then(Json::as_str) {
                Some(name) if !name.trim().is_empty() => name.to_string(),
                _ => {
                    return Err(fail(
                        "each 'joint' entry needs a non-empty 'item' name".into(),
                    ));
                }
            };
            let amount_text = entry
                .get("amount")
                .and_then(Json::as_str)
                .ok_or_else(|| {
                    fail(format!(
                        "joint item {} 'amount' must be an amount written as text",
                        py::repr_str(&item)
                    ))
                })?
                .to_string();
            let amount = Amount::read(&amount_text)
                .filter(|a| !a.percent)
                .ok_or_else(|| {
                    fail(format!(
                        "joint item {} 'amount' is not a dollar amount the gate can read: {}",
                        py::repr_str(&item),
                        py::repr_str(&amount_text)
                    ))
                })?;
            let recorded_share = parse_optional_share(entry, "recorded_share", &item)?;
            let prior_share = parse_optional_share(entry, "prior_share", &item)?;
            let evidence = match entry.get("evidence") {
                None | Some(Json::Null) => None,
                Some(value) => {
                    let text = value.as_str().ok_or_else(|| {
                        fail(format!(
                            "joint item {} 'evidence' must be text or null",
                            py::repr_str(&item)
                        ))
                    })?;
                    let trimmed = text.trim();
                    (!trimmed.is_empty()).then(|| trimmed.to_string())
                }
            };
            joint.push(JointItem {
                item,
                amount_text,
                amount,
                recorded_share,
                prior_share,
                evidence,
            });
        }
    }
    Ok(ClientContext {
        other_clients,
        joint,
    })
}

/// Check the draft against other open clients' figures and joint-item shares.
/// Adds REVIEW findings and notes only, never a BLOCK.
pub fn check_client_context(
    response: &str,
    facts: Option<&[Fact]>,
    context: &ClientContext,
    report: &mut Report,
) {
    let mut mismatch = false;
    let mut reviews: Vec<String> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    if !context.other_clients.is_empty() {
        let known = known_amounts(facts.unwrap_or(&[]), &report.calculations);
        for_each_amount(response, false, |written| {
            let Some(a) = Amount::read(written) else {
                return;
            };
            let matched: Vec<String> = context
                .other_clients
                .iter()
                .filter(|o| o.amount.same(&a))
                .map(|o| format!("{} of {}", py::repr_str(&o.name), py::repr_str(&o.client)))
                .collect();
            if matched.is_empty() {
                return;
            }
            let joined = matched.join(", ");
            if known.contains(&amount_key(&a)) {
                let note = format!(
                    "client-context check: {written} also matches {joined} as well as current-client facts; confirm the figure belongs to this client"
                );
                if !notes.contains(&note) {
                    notes.push(note);
                }
            } else {
                let review = format!(
                    "client-context check: {written} matches {joined}; possible cross-client contamination"
                );
                if !reviews.contains(&review) {
                    reviews.push(review);
                }
                mismatch = true;
            }
        });
    }
    for item in &context.joint {
        if let Some(current_facts) = facts
            && !current_facts.iter().any(|f| f.amount.same(&item.amount))
        {
            reviews.push(format!(
                "client-context check: joint item {} ({}) does not match any amount in the facts file; reconcile joint amounts with current-client facts",
                py::repr_str(&item.item),
                item.amount_text
            ));
            mismatch = true;
        }
        match &item.recorded_share {
            None => {
                reviews.push(format!(
                    "client-context check: joint item {} ({}) has no recorded ownership share; do not assume a split without evidence",
                    py::repr_str(&item.item),
                    item.amount_text
                ));
                mismatch = true;
            }
            Some((recorded_text, recorded)) => {
                if let Some((prior_text, prior)) = &item.prior_share
                    && !recorded.same(prior)
                    && item.evidence.is_none()
                {
                    reviews.push(format!(
                        "client-context check: joint item {} ownership share changed from {prior_text} to {recorded_text} without supporting evidence",
                        py::repr_str(&item.item)
                    ));
                    mismatch = true;
                }
                for calc in &report.calculations {
                    for (base, pct) in &calc.percent_products {
                        if base.same(&item.amount) && !pct.same(recorded) {
                            let review = format!(
                                "client-context check: calculation {} applies {} to joint item {} ({}), which differs from recorded share {recorded_text}",
                                py::repr_str(&calc.text),
                                format_percent(pct),
                                py::repr_str(&item.item),
                                item.amount_text
                            );
                            if !reviews.contains(&review) {
                                reviews.push(review);
                            }
                            mismatch = true;
                        }
                    }
                }
            }
        }
    }
    if mismatch {
        report.record_error(ErrorClass::FactMismatch);
    }
    report.reviews.extend(reviews);
    report.notes.extend(notes);
    report.notes.push(
        "client-context check: it compares figures and recorded shares only; a matching figure or recorded evidence reference does not establish ownership or absence of contamination"
            .into(),
    );
}

/// The ruling series the authorities check reads: the public ruling types the
/// ATO names (TR, TD, LCR, GSTR, MT, CR, PR), GST determinations and
/// superannuation guarantee rulings, practical compliance guidelines, law
/// administration practice statements and TPB Guidance Statements.
const SERIES: &str = r"TR|TD|LCR|GSTR|GSTD|MT|CR|PR|SGR|PCG|PS\s+LA|TPB\(GS\)";
/// An Act named in full: capitalised words, connectives and bracketed
/// phrases ending in `Act` and its year, such as `A New Tax System (Goods and
/// Services Tax) Act 1999`. The year ends the word, so `Act 19970` and
/// `Act 1997a` name no Act.
const ACT: &str = r"[A-Z][\w'’-]*(?:\s+(?:[A-Z][\w'’-]*|and|of|for|the|to|on|in|an|a|\([^()]*\)))*\s+Act\s+\d{4}\b";
/// A word for a section or a subsection, in full or abbreviated, singular or
/// plural: `§`, `s`, `ss`, `sec`, `section`, `subs`, `sub-s`, `subsec`,
/// `sub-sec`, `subsection`. Each is spelt out with its `sub` prefix: `\b`
/// finds no word start before `section` in `subsection`, so `\bsection` alone
/// skips it.
const SECTION_WORD: &str = r"(?:§§?|\b(?i:(?:sub-?)?(?:ss?|secs?|sections?)))";
/// A numbered section or subsection reference, before any bracketed part.
/// `s` and `ss` need a full stop or a space before a number that is not
/// hyphenated, so `s8-1` is taken but a source label such as `S3` or `[S1]`
/// is not.
const SECTION_NUMBER: &str = r"(?:\b(?i:ss?)(?:\.\s*|\s+)\d[\w-]*|\b(?i:ss?)\d\w*-[\w-]*|(?:§§?|\b(?i:sub-?ss?|(?:sub-?)?secs?|(?:sub-?)?sections?))\.?\s*\d[\w-]*)";
/// A word for a paragraph or subparagraph: `para`, `paragraph`, `subpara`,
/// `subparagraph`, singular or plural.
const PARAGRAPH_WORD: &str = r"\b(?i:(?:sub-?)?para(?:graph)?s?)";
/// What may follow a word before its number or bracketed part: a full stop,
/// whitespace, both or neither, so `s. 8-1`, `s 8-1` and `s8-1` are alike.
const AFTER_WORD: &str = r"\.?\s*";
/// One bracketed part of a provision, such as `(1)` or `(a)`.
const PART: &str = r"\([0-9A-Za-z]+\)";
/// A list separator, including a comma followed by a conjunction.
const SEPARATOR: &str = r"(?:,\s*(?:(?i:and|or)\b\s*)?|(?i:and|or)\b\s*)";
/// Builds the citation-finder regex with or without named-Act qualification.
fn authority_pattern(qualified: bool) -> String {
    let provision = format!(r"\d[\w-]*(?:{PART})*");
    // A named Act distinguishes compact section numbers from source labels
    // and unbracketed paragraphs from ruling paragraphs.
    let section = if qualified {
        format!(
            r"(?:{SECTION_WORD}{AFTER_WORD}{provision}|{PARAGRAPH_WORD}{AFTER_WORD}{provision}(?:\s*{SEPARATOR}(?:{provision}|(?:{PART})+))*)\s+of\s+the\s+{ACT}|"
        )
    } else {
        String::new()
    };
    format!(
        r"\b(?i:{SERIES})\s*\d[\w/]*|(?:{section}{SECTION_NUMBER}(?:{PART})*|{PARAGRAPH_WORD}{AFTER_WORD}(?:\d[\w-]*(?:{PART})+|(?P<range>\d\w*-[\w-]*)))(?:\s*{SEPARATOR}(?:{PART})+)*|(?P<bare>(?:{SECTION_WORD}|{PARAGRAPH_WORD}){AFTER_WORD}(?:{PART})+)"
    )
}

/// Anything in a draft that looks like a ruling id or a reference to a
/// section, subsection, paragraph or subparagraph, taken whole with any
/// `of the <Act>` and any sibling parts that follow, such as `, (2) and (3)`,
/// so a citation the gate cannot read is reported rather than skipped. A
/// paragraph needs a bracketed part, a named Act or a hyphenated number
/// (`range`), which `check_authorities` reads only before `of the`, so
/// `paragraph 45` or `paragraphs 45-50 of TR 2006/10` of a ruling is not
/// taken. A part named without its section (`bare`), such as
/// `subsection (2)`, is taken alone; `check_authorities` passes over it when
/// it opens a composite citation that ends in a numbered one.
static AUTHORITY_TEXT: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(&authority_pattern(true)).expect("pattern"));
static AUTHORITY_TEXT_BARE: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(&authority_pattern(false)).expect("pattern"));
static AUTHORITY_ANCHORED: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(&format!(r"\A(?:{})", authority_pattern(true))).expect("pattern")
});
static AUTHORITY_ANCHORED_BARE: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(&format!(r"\A(?:{})", authority_pattern(false))).expect("pattern")
});
static ACT_TAIL: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(&format!(
        r"\s+Act\s+\d{{4}}\b(?:\s*{SEPARATOR}(?:{PART})+)*"
    ))
    .expect("pattern")
});
/// The opening of a composite citation: parts named without their section,
/// each `of` the next, as in `paragraph (a) of ` before `subsection 9-5(1)`.
static COMPOSITE_OPENING: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(&format!(
        r"^(?:(?:{SECTION_WORD}|{PARAGRAPH_WORD}){AFTER_WORD}(?:{PART})+\s+of\s+(?:the\s+)?)+"
    ))
    .expect("pattern")
});
/// `of the` after a hyphenated paragraph number, which marks it as a
/// provision of an Act rather than a range of a ruling's paragraphs.
static OF_THE: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"^\s+of\s+the\b").expect("pattern"));
/// A ruling named after a paragraph range is checked by its own citation.
static RULING_TAIL: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(&format!(
        r"^\s+of\s+the\s+(?:(?i:ruling)\s+)?(?i:{SERIES})\s*\d"
    ))
    .expect("pattern")
});
/// A readable citation: a ruling id, whose first part has 2 or 4 digits (a
/// year before 1999 has 2), with an optional draft `D` before its number and
/// a suffix such as `W` or `A1`, or one section of a named Act, or one
/// subsection, paragraph or subparagraph of it with its bracketed part. A
/// plural such as `ss` or `subsections` may list more than the scanner takes,
/// so it is never read.
static AUTHORITY: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(&format!(
        r"^(?:({SERIES})\s+((?:\d{{2}}|\d{{4}})/D?\d{{1,4}}(?:[A-Z]+\d*)?)|(?:(?:§|(?i:s|sec|section)){AFTER_WORD}(\d+[A-Z]*(?:-\d+[A-Z]*)?(?:{PART})*)|(?i:sub-?(?:s|sec|section)|(?:sub-?)?para(?:graph)?){AFTER_WORD}(\d+[A-Z]*(?:-\d+[A-Z]*)?(?:{PART})+))\s+of\s+the\s+({ACT}))$"
    ))
    .expect("pattern")
});

/// One cited or listed authority, in the form it compares by: `s <section>
/// of the <Act>` or `<series> <id>`, with single spaces. A subsection or
/// paragraph keeps its bracketed parts: `subsection 8-1(1)` is `s 8-1(1)`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Authority(String);

impl std::borrow::Borrow<str> for Authority {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl Authority {
    pub(crate) fn read(text: &str) -> Option<Authority> {
        let c = AUTHORITY.captures(text)?;
        let words = |i: usize| c[i].split_whitespace().collect::<Vec<_>>().join(" ");
        Some(Authority(match c.get(1) {
            Some(_) => format!("{} {}", words(1), &c[2]),
            None => format!("s {} of the {}", c.get(3).or(c.get(4))?.as_str(), words(5)),
        }))
    }

    /// The citation without subsections, so `s 109E(6)` meets `s 109E`. A
    /// ruling id has no section and stays whole.
    pub(crate) fn section(&self) -> std::borrow::Cow<'_, str> {
        match self.0.split_once(" of the ") {
            Some((section, act)) => match section.split_once('(') {
                Some((bare, _)) => format!("{bare} of the {act}").into(),
                None => self.0.as_str().into(),
            },
            None => self.0.as_str().into(),
        }
    }

    /// Whether the citation or a provision containing it (`s 8-1(1)`, `s 8-1`
    /// for `s 8-1(1)(a)`) is present in `authorities`.
    pub(crate) fn is_listed(&self, authorities: &std::collections::HashSet<Authority>) -> bool {
        if authorities.contains(self.0.as_str()) {
            return true;
        }
        let Some((mut provision, act)) = self.0.split_once(" of the ") else {
            return false;
        };
        let mut candidate = String::with_capacity(self.0.len());
        while let Some(i) = provision.rfind('(') {
            provision = &provision[..i];
            candidate.clear();
            candidate.push_str(provision);
            candidate.push_str(" of the ");
            candidate.push_str(act);
            if authorities.contains(candidate.as_str()) {
                return true;
            }
        }
        false
    }
}

/// Read an authorities file: a JSON object whose only key, `authorities`,
/// lists each accepted authority as text in a form the gate reads, such as
/// `"s 8-1 of the Income Tax Assessment Act 1997"` or `"TR 2006/10"`.
pub fn load_authorities(text: &str) -> Result<std::collections::HashSet<Authority>, String> {
    let fail = |m: String| format!("authorities file: {m}");
    let payload = pyjson::loads(text).map_err(|e| fail(format!("not valid JSON ({e})")))?;
    let Json::Object(top) = &payload else {
        return Err(fail("top level must be an object".into()));
    };
    if let Some((key, _)) = top.iter().find(|(k, _)| k != "authorities") {
        return Err(fail(format!(
            "unknown key {}; the only key is 'authorities'",
            py::repr_str(key)
        )));
    }
    let items = match payload.get("authorities") {
        Some(Json::Array(items)) if !items.is_empty() => items,
        _ => return Err(fail("'authorities' must list authorities".into())),
    };
    items
        .iter()
        .map(|value| {
            let written = value.as_str().ok_or_else(|| {
                fail(format!(
                    "each authority must be written as text, such as \"s 8-1 of the Income Tax Assessment Act 1997\" or \"TR 2006/10\"; found {}",
                    value.repr()
                ))
            })?;
            Authority::read(written).ok_or_else(|| {
                fail(format!(
                    "not an authority the gate can read: {}",
                    py::repr_str(written)
                ))
            })
        })
        .collect()
}

/// Whether a match of `AUTHORITY_TEXT` is a citation to check: not a
/// possessive such as `client's 2 trusts` (a quotation opening on `'s 8-1` is
/// still read), nor a hyphenated paragraph number without `of the` after it
/// or followed by an explicit ruling reference.
fn is_citation(text: &str, c: &regex::Captures) -> bool {
    let start = c.get(0).expect("whole match").start();
    let mut before = text[..start].chars().rev();
    let possessive = matches!(before.next(), Some('\'' | '’'))
        && before.next().is_some_and(char::is_alphanumeric);
    let ruling_range = c.name("range").is_some_and(|r| {
        let tail = &text[r.end()..];
        !OF_THE.is_match(tail) || RULING_TAIL.is_match(tail)
    });
    !possessive && !ruling_range
}

/// Whether `word` is an inner word of `ACT` (a capitalised word or one of the
/// lower-case connectives `ACT` allows).
fn is_act_word(word: &str) -> bool {
    word.as_bytes().first().is_some_and(u8::is_ascii_uppercase)
        || matches!(
            word,
            "and" | "of" | "for" | "the" | "to" | "on" | "in" | "an" | "a"
        )
}

/// Earliest offset before `act_start` reachable backwards across `ACT` tokens.
fn act_chain_start(text: &str, act_start: usize) -> usize {
    let (mut chain, mut pos) = (act_start, act_start);
    while pos > 0 {
        let start = if text[..pos].ends_with(')') {
            let Some(open) = text[..pos - 1]
                .rfind(['(', ')'])
                .filter(|&i| text.as_bytes()[i] == b'(')
            else {
                break;
            };
            open
        } else {
            let start = text[..pos]
                .char_indices()
                .rfind(|&(_, c)| !(c.is_alphanumeric() || matches!(c, '_' | '\'' | '’' | '-')))
                .map_or(0, |(i, c)| i + c.len_utf8());
            if start == pos || !is_act_word(&text[start..pos]) {
                break;
            }
            start
        };
        chain = start;
        let trimmed = text[..start].trim_end().len();
        if trimmed == start {
            break;
        }
        pos = trimmed;
    }
    chain
}

/// Whether `token` can belong to the provision prefix before `of the <ACT>`, and
/// whether it opens that prefix (`s`, `section`, `paragraph`, `§`, etc.).
fn is_prefix_token(token: &str) -> (bool, bool) {
    let lower = token.trim_matches(['.', ',']).to_ascii_lowercase();
    if matches!(lower.as_str(), "and" | "or")
        || token.starts_with(',')
        || (token.starts_with('(') && token.contains(')'))
        || token.as_bytes()[0].is_ascii_digit()
    {
        return (true, false);
    }
    let s_num = lower
        .strip_prefix("ss")
        .or_else(|| lower.strip_prefix('s'))
        .is_some_and(|rest| {
            let rest = rest.strip_prefix('.').unwrap_or(rest);
            rest.is_empty() || rest.as_bytes()[0].is_ascii_digit()
        });
    let starts = token.starts_with('§')
        || lower.starts_with("sec")
        || lower.starts_with("sub")
        || lower.starts_with("para")
        || s_num;
    (starts, starts)
}

/// Earliest offset before `chain` where a section or paragraph citation prefix
/// reaching `chain` can open.
fn prefix_start(text: &str, chain: usize) -> usize {
    let (mut start, mut pos) = (chain, chain);
    while pos > 0 {
        pos = text[..pos].trim_end().len();
        let mut tok_start = text[..pos]
            .char_indices()
            .rfind(|&(_, c)| {
                !(c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | ',' | '(' | ')' | '§'))
            })
            .map_or(0, |(i, c)| i + c.len_utf8());
        if text[tok_start..pos].starts_with('(') && !text[tok_start..pos].contains(')') {
            tok_start += 1;
        }
        let (valid, stop_here) = if tok_start == pos {
            (false, false)
        } else {
            is_prefix_token(&text[tok_start..pos])
        };
        if !valid {
            break;
        }
        start = tok_start;
        pos = tok_start;
        if stop_here {
            break;
        }
    }
    start
}

/// Sorted, non-overlapping spans of `text` that can hold a named-Act citation,
/// expanded in one forward sweep to contain any intersecting bare citation so
/// no window boundary bisects a ruling or bare provision.
fn act_windows(text: &str) -> Vec<(usize, usize)> {
    let mut raw: Vec<(usize, usize)> = Vec::new();
    for m in ACT_TAIL.find_iter(text) {
        let mut start = prefix_start(text, act_chain_start(text, m.start()));
        while let Some(&prev) = raw.last().filter(|prev| start <= prev.1) {
            start = start.min(prev.0);
            raw.pop();
        }
        raw.push((start, m.end()));
    }
    if raw.is_empty() {
        return raw;
    }
    let mut bare = AUTHORITY_TEXT_BARE.find_iter(text).peekable();
    let mut windows: Vec<(usize, usize)> = Vec::with_capacity(raw.len());
    for (mut start, mut end) in raw {
        while bare.peek().is_some_and(|b| b.end() <= start) {
            bare.next();
        }
        while let Some(b) = bare.next_if(|b| b.start() < end) {
            start = start.min(b.start());
            end = end.max(b.end());
        }
        if let Some(prev) = windows.last_mut().filter(|prev| start <= prev.1) {
            prev.1 = prev.1.max(end);
        } else {
            windows.push((start, end));
        }
    }
    windows
}

fn in_act_window(windows: &[(usize, usize)], pos: usize) -> bool {
    windows
        .binary_search_by(|&(s, e)| {
            if pos < s {
                std::cmp::Ordering::Greater
            } else if pos >= e {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

/// Whether the part named without its section at `start` opens a composite
/// citation, such as `paragraph (a) of subsection 9-5(1)`, that ends in a
/// numbered citation the scanner reads next. Anything else after the opening,
/// such as `paragraph 3 of Schedule 1`, leaves the part to be reported.
fn opens_composite(
    text: &str,
    start: usize,
    windows: &[(usize, usize)],
    cache: &mut (usize, bool),
) -> bool {
    if start < cache.0 {
        return cache.1;
    }
    let Some(opening) = COMPOSITE_OPENING.find(&text[start..]) else {
        return false;
    };
    let next = start + opening.end();
    let scanner = if in_act_window(windows, next) {
        &*AUTHORITY_ANCHORED
    } else {
        &*AUTHORITY_ANCHORED_BARE
    };
    let tail = &text[next..];
    let ok = scanner
        .captures(tail)
        .is_some_and(|c| c.name("bare").is_none() && is_citation(tail, &c));
    *cache = (next, ok);
    ok
}

/// A text as one string, each line without its Markdown marks, so a citation
/// or figure wrapped across lines (`TR` then `2019/7`) is read whole.
fn joined(text: &str) -> String {
    py::splitlines(text)
        .into_iter()
        .map(normalise)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Each section-like or ruling-like citation in a text, as written, in order
/// and as often as it appears. The part that opens a composite citation, such
/// as `paragraph (a)` of `paragraph (a) of subsection 9-5(1)`, is kept only
/// with `keep_openings`: the authorities check reads the numbered citation
/// that follows instead, whilst the preserve check must see the part change.
fn cited(response: &str, keep_openings: bool) -> Vec<String> {
    let text = joined(response);
    let windows = act_windows(&text);
    let mut found = Vec::new();
    let (mut pos, mut wi, mut composite_cache) = (0, 0, (0, false));
    while pos < text.len() {
        while wi < windows.len() && windows[wi].1 <= pos {
            wi += 1;
        }
        let in_window = windows.get(wi).is_some_and(|&(s, _)| pos >= s);
        let limit = if in_window {
            windows[wi].1
        } else {
            windows.get(wi).map_or(text.len(), |&(s, _)| s)
        };
        let scanner = if in_window {
            &*AUTHORITY_TEXT
        } else {
            &*AUTHORITY_TEXT_BARE
        };
        let Some(c) = scanner.captures_at(&text[..limit], pos) else {
            pos = limit;
            continue;
        };
        let m = c.get(0).expect("whole match");
        pos = m.end();
        let skip = !is_citation(&text, &c)
            || (!keep_openings
                && c.name("bare").is_some()
                && opens_composite(&text, m.start(), &windows, &mut composite_cache));
        if !skip {
            found.push(spaced(m.as_str()));
        }
    }
    found
}

/// Text with each run of whitespace, a line break included, as one space.
fn spaced(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The sections, subsections, paragraphs and subparagraphs of a named Act,
/// and the ruling ids, a draft cites that the authorities list omits, then
/// the section-like or ruling-like text the gate cannot read whole, each in
/// the order first cited. A citation is listed when the list holds it or a
/// provision containing it, so `s 8-1(1)` lists `s 8-1(1)(a)` but neither
/// `s 8-1` nor `s 8-1(2)`.
pub(crate) fn unlisted_citations(
    response: &str,
    authorities: &std::collections::HashSet<Authority>,
) -> (Vec<String>, Vec<String>) {
    let mut unlisted: Vec<String> = Vec::new();
    let mut unread: Vec<String> = Vec::new();
    // An Act's name is often in italics, as in `*Income Tax Assessment Act 1997*`.
    for written in cited(&response.replace(['*', '_'], ""), false) {
        let list = match Authority::read(&written) {
            None => &mut unread,
            Some(a) if a.is_listed(authorities) => continue,
            Some(_) => &mut unlisted,
        };
        if !list.contains(&written) {
            list.push(written);
        }
    }
    (unlisted, unread)
}

/// Flag each section of a named Act or ruling id the draft cites that is not
/// in the authorities list, and each section-like or ruling-like text the
/// gate cannot read. A citation is listed when the list holds it or a
/// provision containing it, so `s 8-1(1)` lists `s 8-1(1)(a)` but neither
/// `s 8-1` nor `s 8-1(2)`. This check adds reviews and a note only, never a block:
/// it cannot show that a listed authority is current or correctly applied.
pub fn check_authorities(
    response: &str,
    authorities: &std::collections::HashSet<Authority>,
    report: &mut Report,
) {
    let (unlisted, unread) = unlisted_citations(response, authorities);
    if !unlisted.is_empty() {
        report.reviews.push(format!(
            "authorities check: {} not in the authorities file; a person must check each against its source",
            unlisted.join(", ")
        ));
    }
    if !unread.is_empty() {
        report.reviews.push(format!(
            "authorities check: could not read {} as a section, subsection, paragraph or subparagraph of a named Act or a ruling id; a person must check each",
            unread.join(", ")
        ));
    }
    if !unlisted.is_empty() || !unread.is_empty() {
        report.record_error(ErrorClass::RouteError);
    }
    report.notes.push(
        "authorities check: it reads only a section of a named Act, or a subsection, paragraph or subparagraph of one, and a ruling id, so a pass does not show that every authority the draft cites was checked; a listed authority is not thereby current or correctly applied"
            .into(),
    );
}

/// The closing mark for an opening quotation mark.
fn closing_mark(opening: char) -> Option<char> {
    match opening {
        '"' | '\'' => Some(opening),
        '\u{201c}' => Some('\u{201d}'),
        '\u{2018}' => Some('\u{2019}'),
        _ => None,
    }
}

/// The quoted spans in a draft, and the opening of any quotation with no end.
/// A straight apostrophe after a letter or digit opens nothing, so `client's`
/// is not a quotation; any other mark there still opens one, so `said"a b"` is
/// read. A mark before whitespace opens nothing, so a stray mark cannot pair
/// with the opening of a real quotation. An apostrophe mark before a letter or
/// digit closes nothing.
fn quoted_spans(response: &str) -> (Vec<String>, Vec<String>) {
    let (mut spans, mut quoted, mut prose) = (Vec::new(), Vec::new(), Vec::new());
    for line in py::splitlines(response) {
        match line.trim_start().strip_prefix('>') {
            Some(text) => quoted.push(text.trim().to_string()),
            None => {
                if !quoted.is_empty() {
                    spans.push(quoted.join(" "));
                    quoted.clear();
                }
                prose.push(line);
            }
        }
    }
    if !quoted.is_empty() {
        spans.push(quoted.join(" "));
    }
    let chars: Vec<char> = prose.join("\n").chars().collect();
    let mut unclosed = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let apostrophe = chars[i] == '\'' && i > 0 && chars[i - 1].is_alphanumeric();
        let opens = !apostrophe && !chars.get(i + 1).is_some_and(|c| c.is_whitespace());
        let Some(close) = closing_mark(chars[i]).filter(|_| opens) else {
            i += 1;
            continue;
        };
        let apostrophe_like = close != '"' && close != '\u{201d}';
        let end = (i + 1..chars.len()).find(|&j| {
            chars[j] == close
                && !(apostrophe_like && chars.get(j + 1).is_some_and(|c| c.is_alphanumeric()))
        });
        match end {
            Some(end) => {
                spans.push(chars[i + 1..end].iter().collect());
                i = end + 1;
            }
            None => {
                unclosed.push(chars[i..chars.len().min(i + 40)].iter().collect());
                i += 1;
            }
        }
    }
    (spans, unclosed)
}

/// Flag each quoted span not found verbatim in a supplied source. This check
/// adds reviews and a note only, never a block: finding the words does not
/// show that the source applies or supports what the draft says.
pub fn check_quotes(response: &str, sources: &[String], report: &mut Report) {
    let (spans, unclosed) = quoted_spans(response);
    let mut normalised: Option<Vec<String>> = None;
    let mut found = 0;
    for span in spans {
        if span.split_whitespace().count() < 2 {
            continue;
        }
        let written = py::repr_str(&span);
        let quote = span.trim().trim_end_matches(['.', ',', ';', ':']);
        let folded = quotecheck::normalise(quote);
        // Every source contains an empty quote, so one with no text is not found.
        let within = |texts: &[String], words: &str| {
            !folded.is_empty() && texts.iter().any(|text| text.contains(words))
        };
        if within(sources, quote) {
            found += 1;
        } else if within(
            normalised
                .get_or_insert_with(|| sources.iter().map(|s| quotecheck::normalise(s)).collect()),
            &folded,
        ) {
            report.reviews.push(format!(
                "quotes check: {written} matches a supplied source only after normalising, so it is not verbatim; a person must check it"
            ));
        } else {
            report.reviews.push(format!(
                "quotes check: {written} is not in any supplied source; a person must check it"
            ));
        }
    }
    for start in unclosed {
        report.reviews.push(format!(
            "quotes check: could not find the end of the quotation starting {}; a person must check it",
            py::repr_str(&start)
        ));
    }
    report.notes.push(format!(
        "quotes check: {found} quoted span(s) found verbatim in the supplied sources; that is text membership only, not support for the claim, and a single quoted word is not read"
    ));
}

/// Each dash and minus sign, which the preserve check reads as `-`.
static ANY_DASH: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"[\p{Pd}\x{2212}]").expect("pattern"));
/// The named character references a browser reads with no `;` after them:
/// the HTML standard's named character references that have no trailing `;`.
const LEGACY_NAMES: [&str; 106] = [
    "AElig", "AMP", "Aacute", "Acirc", "Agrave", "Aring", "Atilde", "Auml", "COPY", "Ccedil",
    "ETH", "Eacute", "Ecirc", "Egrave", "Euml", "GT", "Iacute", "Icirc", "Igrave", "Iuml", "LT",
    "Ntilde", "Oacute", "Ocirc", "Ograve", "Oslash", "Otilde", "Ouml", "QUOT", "REG", "THORN",
    "Uacute", "Ucirc", "Ugrave", "Uuml", "Yacute", "aacute", "acirc", "acute", "aelig", "agrave",
    "amp", "aring", "atilde", "auml", "brvbar", "ccedil", "cedil", "cent", "copy", "curren", "deg",
    "divide", "eacute", "ecirc", "egrave", "eth", "euml", "frac12", "frac14", "frac34", "gt",
    "iacute", "icirc", "iexcl", "igrave", "iquest", "iuml", "laquo", "lt", "macr", "micro",
    "middot", "nbsp", "not", "ntilde", "oacute", "ocirc", "ograve", "ordf", "ordm", "oslash",
    "otilde", "ouml", "para", "plusmn", "pound", "quot", "raquo", "reg", "sect", "shy", "sup1",
    "sup2", "sup3", "szlig", "thorn", "times", "uacute", "ucirc", "ugrave", "uml", "uuml",
    "yacute", "yen", "yuml",
];
/// A character reference: `&#`, `&` and letters or digits then `;`, or `&`
/// and a name of `LEGACY_NAMES`. The `&` of `R&D`, `P&L` or `AT&T` is text.
static REFERENCE: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(&format!(r"&(?:#|[A-Za-z0-9]+;|{})", LEGACY_NAMES.join("|")))
        .expect("pattern")
});
/// A break after an ASCII letter that the preserve check removes first, so
/// the word reads whole: a soft hyphen, a zero-width non-joiner, and the line
/// break after a hyphen that ends a line when the next line starts with a
/// letter (`thou-` and `sand` read as `thou-sand`).
static SOFT_BREAK: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"([A-Za-z])(?:\x{AD}|\x{200C}|(-)[ \t]*\n[ \t]*([A-Za-z]))")
        .expect("pattern")
});

/// Plain prose, the only paragraph a rewrite may edit: it opens with a letter,
/// an ASCII digit, `(` or a `$` followed at once by an ASCII digit, and holds
/// only letters, ASCII digits, spaces, line breaks, `.`, `,`, `;`, `:`, `'`,
/// `"`, `(`, `)`, `-`, `/`, `%`, `&` and a `$` followed at once by an ASCII
/// digit. Every other paragraph is frozen.
static PLAIN: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r#"^(?:[\p{L}0-9(]|\$[0-9])(?:[\p{L}0-9 \n.,;:'"()/%&-]|\$[0-9])*$"#)
        .expect("pattern")
});
/// Lines inside a paragraph that alter GitHub block structure: a setext
/// heading underline or thematic break (`-`, `--`, `---`, `- - -`) or a
/// colon table delimiter row (`:-`, `-:`, `:-:`).
static LINE_TRIGGER: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"(?m)^[: ]*-+[-: ]*$").expect("pattern"));
/// What freezes a whole text: a line that opens with whitespace (a space,
/// tab, no-break space or form feed, and a line of only such characters), an
/// ordered-list item (`1. `, `500.`, `1) `) of 1 to 9 digits, a code fence,
/// an HTML tag, comment or autolink, a `$` not followed at once by an ASCII
/// digit (GitHub ends `$` maths only at a `$` that no ASCII letter or digit
/// follows, so every maths span and block holds one) or a footnote
/// definition. Each can carry, hide, renumber or move paragraphs beyond its
/// own.
static FROZEN_TEXT: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(
        r"(?m)(?:^(?:[\s&&[^\n]]|[0-9]{1,9}[.)](?:[ \t]|$)))|```|~~~|<[A-Za-z/!?]|\$(?:[^0-9]|\z)|\[\^[^\]]*\]:",
    )
    .expect("pattern")
});

fn plain(paragraph: &str) -> bool {
    PLAIN.is_match(paragraph) && !REFERENCE.is_match(paragraph) && !LINE_TRIGGER.is_match(paragraph)
}

/// A text, its line endings made LF, as the preserve check reads it: its
/// frozen paragraphs in order, and the stretches of plain text before,
/// between and after them, each read with the frozen paragraphs on both
/// sides, so a figure that ends a paragraph keeps the unit word that opens
/// the next. A paragraph is a run of lines that are not blank (spaces and tabs
/// only); it is frozen unless it is plain prose (see `PLAIN`) with no
/// character reference (see `REFERENCE`) or structural line trigger (see
/// `LINE_TRIGGER`).
fn split(text: &str) -> (Vec<&str>, Vec<&str>) {
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let (mut at, mut open) = (0, false);
    for line in text.split_inclusive('\n') {
        let end = at + line.trim_end_matches('\n').len();
        if line.trim_matches([' ', '\t', '\n']).is_empty() {
            open = false;
        } else if let Some(span) = spans.last_mut().filter(|_| open) {
            span.1 = end;
        } else {
            spans.push((at, end));
            open = true;
        }
        at += line.len();
    }
    let (mut kept, mut plain_runs, mut from) = (Vec::new(), Vec::new(), 0);
    for &(start, end) in spans.iter().filter(|&&(s, e)| !plain(&text[s..e])) {
        kept.push(&text[start..end]);
        plain_runs.push(&text[from..end]);
        from = start;
    }
    plain_runs.push(&text[from..]);
    (kept, plain_runs)
}
/// What the preserve check trims from the end of a word: sentence punctuation.
const SENTENCE_END: [char; 6] = ['.', ',', ';', ':', '!', '?'];
/// What it trims from either edge of a word: quotation marks and the Markdown
/// emphasis and code marks.
const QUOTE_MARKS: [char; 9] = ['"', '\'', '‘', '’', '“', '”', '*', '_', '`'];
/// Bracket pairs. A bracket at an edge of a word with no partner in the word
/// is trimmed, so `(1,200)` keeps both and `($500` loses its `(`; see
/// `unpaired` for the one bracket rule.
const BRACKETS: [(char, char); 3] = [('(', ')'), ('[', ']'), ('{', '}')];
/// The marks skipped before a unit word's letters and allowed between the
/// words a figure joins: the quotation, emphasis and code marks, each bracket,
/// `~` and `|`.
const MARKS: [char; 17] = [
    '"', '\'', '‘', '’', '“', '”', '*', '_', '`', '(', ')', '[', ']', '{', '}', '~', '|',
];
/// The characters a figure may hold besides printable ASCII; a figure with
/// any other asks for review.
const ALSO_KNOWN: [char; 8] = ['€', '£', '¥', '§', '‘', '’', '“', '”'];
/// The unit words, in lower case, that belong to the figure before them (see
/// `unit_at`): scale, per cent and point, currency, debit and credit, period
/// and month words, and a period after `per` or `a`.
const UNIT_WORDS: &[&str] = &[
    "hundred",
    "hundreds",
    "thousand",
    "thousands",
    "k",
    "million",
    "millions",
    "m",
    "mm",
    "mn",
    "mil",
    "mill",
    "mln",
    "billion",
    "billions",
    "b",
    "bn",
    "bil",
    "bill",
    "bln",
    "trillion",
    "trillions",
    "tn",
    "trn",
    "%",
    "per cent",
    "percent",
    "pct",
    "percentage point",
    "percentage points",
    "pp",
    "ppt",
    "ppts",
    "basis point",
    "basis points",
    "bp",
    "bps",
    "point",
    "points",
    "dollar",
    "dollars",
    "cent",
    "cents",
    "cr",
    "dr",
    "hour",
    "hours",
    "day",
    "days",
    "week",
    "weeks",
    "fortnight",
    "fortnights",
    "month",
    "months",
    "quarter",
    "quarters",
    "year",
    "years",
    "per hour",
    "per day",
    "per week",
    "per fortnight",
    "per month",
    "per quarter",
    "per year",
    "per annum",
    "an hour",
    "a day",
    "a week",
    "a fortnight",
    "a month",
    "a quarter",
    "a year",
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
    "jan",
    "feb",
    "mar",
    "apr",
    "jun",
    "jul",
    "aug",
    "sep",
    "sept",
    "oct",
    "nov",
    "dec",
];

/// A Division, Subdivision, Part or Schedule, in full or abbreviated, singular
/// or plural and in any case (`Div 7A`, `divisions 40 and 43`, `Pt IVA`).
static PART_LIST: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(&format!(
        r"(?i)\b(?P<word>sub-?div(?:ision)?s?|div(?:ision)?s?|parts?|pts?|schedules?|schs?)\.? (?P<ids>{PART_ID}(?:(?:, | and | or | to |-){PART_ID})*)"
    ))
    .expect("pattern")
});
/// One id in a `PART_LIST` list: digits or a Roman numeral, with letters and a
/// hyphenated part (`7A`, `IVA`, `iv`, `328-D`, `3-1`). Lower- and mixed-case
/// Roman numerals follow standard Roman form so words such as `in`, `is`,
/// `via` or `ill` after `part` do not match.
const PART_ID: &str = r"(?:\d+[A-Za-z]*|(?-i:[IVXLC]+[A-Z]*)|(?i:(?:c{1,3}(?:xc|xl|l?x{0,3})?|xc|xl|l?x{1,3}|l)(?:ix|iv|vi{0,3}|i{1,3})?|(?:ix|iv|vi{0,3}|i{1,3}))(?-i:[A-Z]*))(?:-(?:[A-Za-z]+|\d+[A-Za-z]*))?\b";
static ONE_PART_ID: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(PART_ID).expect("pattern"));

/// How many more of a bracket pair's opener than its closer `text` holds.
/// The one bracket rule: a bracket at an edge is kept only when its partner
/// is on the other side, counted over a figure's own word (see `edges`) and,
/// for `(` and `)`, over the figure with its unit words (see `figures`). So
/// `(1,200)` and `($1.5 million)` keep both brackets, whilst `($500` and
/// `($20,000 for 2025-26)` lose their `(`.
fn unpaired(text: &str, (open, close): (char, char)) -> isize {
    text.chars()
        .map(|c| isize::from(c == open) - isize::from(c == close))
        .sum()
}

/// A word split into what the preserve check trims from its start, the rest
/// and what it trims from its end: `SENTENCE_END` at the end, `QUOTE_MARKS`
/// at either edge and a bracket that `unpaired` does not keep.
fn edges(word: &str) -> (&str, &str, &str) {
    let mut open = BRACKETS.map(|pair| unpaired(word, pair));
    let (mut start, mut end) = (0, word.len());
    loop {
        let text = &word[start..end];
        let last = text.chars().next_back().unwrap_or(' ');
        let first = text.chars().next().unwrap_or(' ');
        let closer = BRACKETS
            .iter()
            .position(|&(_, close)| close == last)
            .filter(|&i| open[i] < 0);
        let opener = BRACKETS
            .iter()
            .position(|&(start, _)| start == first)
            .filter(|&i| open[i] > 0);
        if SENTENCE_END.contains(&last) || QUOTE_MARKS.contains(&last) || closer.is_some() {
            if let Some(i) = closer {
                open[i] += 1;
            }
            end -= last.len_utf8();
        } else if QUOTE_MARKS.contains(&first) || opener.is_some() {
            if let Some(i) = opener {
                open[i] -= 1;
            }
            start += first.len_utf8();
        } else {
            return (&word[..start], text, &word[end..]);
        }
    }
}

/// Whether `text` holds only `MARKS` and Markdown link targets (`](url)`), so
/// a figure joins across it.
fn marks_only(text: &str) -> bool {
    // Past the last `)` no target can close, so each search is bounded.
    let closes = text.rfind(')').unwrap_or(0);
    let mut rest = text;
    loop {
        let target = rest
            .strip_prefix("](")
            .filter(|_| text.len() - rest.len() < closes)
            .and_then(|r| r.split_once(')'));
        match target
            .map(|(_, after)| after)
            .or_else(|| rest.strip_prefix(MARKS))
        {
            Some(after) => rest = after,
            None => return rest.is_empty(),
        }
    }
}

/// Whether `text` opens a LaTeX command (`\text`) or `&` and a letter, which
/// the preserve check does not read.
fn escape(text: &str) -> bool {
    let letter = |rest: &str| rest.starts_with(|c: char| c.is_ascii_alphabetic());
    text.strip_prefix(['\\', '&']).is_some_and(letter)
}

/// Whether `unit` is on `UNIT_WORDS`, in any case.
fn listed(unit: &str) -> bool {
    UNIT_WORDS.contains(&unit.to_ascii_lowercase().as_str())
}

/// Whether `word` is a word of `UNIT_WORDS`, alone or in a 2-word unit, in
/// any case.
fn unit_part(word: &str) -> bool {
    UNIT_WORDS
        .iter()
        .any(|unit| unit.split(' ').any(|p| p.eq_ignore_ascii_case(word)))
}

/// A word after a figure, read as a unit word: past each `MARKS` character
/// and other ASCII punctuation but `%` at its start, its run of ASCII letters
/// (or one `%`), and what follows that run. A hyphen inside the run joins its
/// letters when they then make a word of `UNIT_WORDS` and the 2 parts are not
/// a 2-word unit (`thou-sand` is `thousand`, `per-cent` stays 2 words). `None`
/// when a character the check does not know (see `known`), a LaTeX command
/// or `&` and a letter (see `escape`) starts or ends the run.
fn read(word: &str) -> Option<(String, &str)> {
    let skipped = |c: char| MARKS.contains(&c) || (c.is_ascii_punctuation() && c != '%');
    let mut rest = word;
    while let Some(after) = rest.strip_prefix(skipped).filter(|_| !escape(rest)) {
        rest = after;
    }
    let letters = |text: &str| {
        text.find(|c: char| !c.is_ascii_alphabetic())
            .unwrap_or(text.len())
    };
    let length = if rest.starts_with('%') {
        1
    } else {
        letters(rest)
    };
    let (mut run, mut after) = (rest[..length].to_string(), &rest[length..]);
    if let Some(next) = after.strip_prefix('-') {
        let (more, tail) = next.split_at(letters(next));
        let joined = format!("{run}{more}");
        if !more.is_empty() && unit_part(&joined) && !listed(&format!("{run} {more}")) {
            (run, after) = (joined, tail);
        }
    }
    [rest, after]
        .iter()
        .all(|text| text.chars().next().is_none_or(known_char) && !escape(text))
        .then_some((run, after))
}

/// The unit (see `UNIT_WORDS`) that opens `words`, each word read with
/// `read`: as written with its letters only, how many words it takes and what
/// follows its last letters. A 2-word unit's second word follows a hyphen in
/// the first or, when only marks follow the first word's letters, is the next
/// word. A word with a character the check does not know is taken as written,
/// with nothing after it, so the figure asks for review.
fn unit_at<'a>(words: &[&'a str]) -> Option<(String, usize, Option<&'a str>)> {
    let first = *words.first()?;
    let Some((run, after)) = read(first) else {
        return Some((first.to_string(), 1, None));
    };
    let opens_pair = UNIT_WORDS.iter().any(|unit| {
        unit.split_once(' ')
            .is_some_and(|(head, _)| head.eq_ignore_ascii_case(&run))
    });
    let (second, used, gap) = match after.strip_prefix('-') {
        Some(rest) => (Some(rest), 1, "-"),
        None if marks_only(after) => (words.get(1).copied(), 2, " "),
        None => (None, 1, ""),
    };
    if let Some(second) = second.filter(|_| opens_pair) {
        match read(second) {
            None => return Some((words[..used].join(" "), used, None)),
            Some((next, rest)) if listed(&format!("{run} {next}")) => {
                return Some((format!("{run}{gap}{next}"), used, Some(rest)));
            }
            Some(_) => {}
        }
    }
    listed(&run).then_some((run, 1, Some(after)))
}

/// Each figure a plain text (see `split`) writes, in order and as
/// often as it appears: a word, split at whitespace, that holds a number
/// character of any script, as written once its edges are trimmed (see
/// `edges`), then each unit word after it (see `unit_at`) whilst only marks
/// lie between them (see `marks_only`), with `(` and `)` kept when they pair
/// across the figure and its unit words (see `unpaired`). So `$5 million`,
/// `**$5** million` and `$5 [million](url)` are one figure, `$5 million`;
/// `($1.5 million)` is another; and `$5, million` is `$5`.
fn figures(text: &str) -> Vec<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut found = Vec::new();
    let mut at = 0;
    while at < words.len() {
        let written = words[at];
        let (lead, word, end) = edges(written);
        at += 1;
        if !word.contains(char::is_numeric) {
            continue;
        }
        let mut figure = word.to_string();
        let (mut after, mut closes) = (Some(end), 0isize);
        while after.is_some_and(marks_only) {
            let Some((unit, used, next)) = unit_at(&words[at..]) else {
                break;
            };
            figure.push(' ');
            figure.push_str(&unit);
            // A unit word with a number after its letters (`years/60`) ends
            // the figure and is also read as a word of its own.
            let again = next.is_some_and(|rest| rest.contains(char::is_numeric));
            at += used - usize::from(again);
            closes += next.map_or(0, |next| unpaired(next, BRACKETS[0]));
            after = next.filter(|_| !again);
        }
        let pairs = unpaired(written, BRACKETS[0]).min(closes.saturating_neg());
        if pairs > 0 {
            if lead.contains('(') {
                figure.insert_str(0, &"(".repeat(pairs as usize));
            }
            figure.push_str(&")".repeat(pairs as usize));
        }
        found.push(figure);
    }
    found
}

/// Whether the preserve check knows a character: printable ASCII and
/// `ALSO_KNOWN`.
fn known_char(c: char) -> bool {
    c.is_ascii_graphic() || ALSO_KNOWN.contains(&c)
}

/// Whether the preserve check knows every character of a figure (see
/// `known_char`) or it is the space before a unit word.
fn known(figure: &str) -> bool {
    figure.chars().all(|c| c == ' ' || known_char(c))
}

/// Each Division, Subdivision, Part or Schedule a text names, one per id and
/// in one form (`Div 7A` and `division 7a` are `Division 7A`), with no read
/// value, so it compares as written.
fn parts(text: &str) -> Vec<(String, Option<Authority>)> {
    let text = spaced(&ANY_DASH.replace_all(text, "-"));
    let mut found = Vec::new();
    for c in PART_LIST.captures_iter(&text) {
        let word = c["word"].to_lowercase();
        let word = match word.as_bytes()[0] {
            _ if word.starts_with("sub") => "Subdivision",
            b'd' => "Division",
            b'p' => "Part",
            _ => "Schedule",
        };
        for id in ONE_PART_ID.find_iter(&c["ids"]) {
            found.push((format!("{word} {}", id.as_str().to_uppercase()), None));
        }
    }
    found
}

/// Each section of a named Act or ruling id a text cites, with any part that
/// opens it, as written and as often as it appears, with its normalised form
/// where the gate can read it.
fn stated_citations(text: &str) -> Vec<(String, Option<Authority>)> {
    cited(text, true)
        .into_iter()
        .map(|w| {
            let read = Authority::read(&w);
            (w, read)
        })
        .collect()
}

/// What a citation compares by: its read form where the gate reads it, else
/// its text as written with the letters that open it in lower case, so
/// `Section 8-1` at a sentence's start keeps `section 8-1`.
fn citation_key((written, read): &(String, Option<Authority>)) -> (bool, String) {
    read.as_ref().map_or_else(
        || {
            let word = written
                .find(|c: char| !c.is_ascii_alphabetic())
                .unwrap_or(written.len());
            let (word, rest) = written.split_at(word);
            (false, format!("{}{rest}", word.to_ascii_lowercase()))
        },
        |a| (true, a.0.clone()),
    )
}

/// The items of `from` that `to` does not hold, by `key` and counting each as
/// often as it appears, in one pass over each.
fn not_stated<'a, T, K: std::hash::Hash + Eq>(
    from: &'a [T],
    to: &'a [T],
    key: impl Fn(&'a T) -> K,
) -> Vec<&'a T> {
    let mut left: std::collections::HashMap<K, usize> = std::collections::HashMap::new();
    for item in to {
        *left.entry(key(item)).or_default() += 1;
    }
    from.iter()
        .filter(|&item| match left.get_mut(&key(item)) {
            Some(n) if *n > 0 => {
                *n -= 1;
                false
            }
            _ => true,
        })
        .collect()
}

/// Block any change to a text that matches `FROZEN_TEXT` (a line opening with
/// whitespace or an ordered-list marker, a code fence, an HTML tag, comment or
/// autolink, `$` maths or a footnote definition), as each can carry, hide,
/// renumber or move text beyond its own paragraph. Block a rewrite that
/// changes, adds, removes or moves a frozen paragraph (see `split`), which the
/// check does not read. Then, over each stretch of plain text between frozen
/// paragraphs (see `split`), block one that drops, changes or adds a figure
/// (see `figures`), counting repeats, or drops or changes a section of a named
/// Act, a ruling id or a Division, Subdivision, Part or Schedule the original
/// names; ask for review of each such citation it adds, of each citation either
/// text holds that the gate cannot read whole (`s 8-1 ITAA 1997`,
/// `tr 2021/1`), as the scanner may hold only a fragment of it, and of each
/// figure with a character it does not know (see `known`). Citations compare by
/// their normalised form, so `section 8-1 of the Income Tax Assessment Act
/// 1997` keeps `s 8-1` of that Act but `s 8-1(1)` does not.
pub fn check_preserved(response: &str, original: &str, report: &mut Report) {
    report.notes.push(
        "preserve check: it compares each word with a digit as written, with any unit word after it, each Act section, ruling id, Division, Part and Schedule, and closed-set polarity/negation terms, by how often each appears; not other words before a figure, figures in words or which figure belongs to which noun"
            .into(),
    );
    let lf = |text: &str| text.replace("\r\n", "\n").replace('\r', "\n");
    let (response, original) = (lf(response), lf(original));
    if response != original && (FROZEN_TEXT.is_match(&response) || FROZEN_TEXT.is_match(&original))
    {
        report.blocks.push(
            "preserve check: a text holds a line opening with whitespace, an ordered-list marker, a code fence, an HTML tag, comment or autolink, `$` maths or a footnote definition, which can carry, hide, renumber or move other blocks, so the rewrite must leave the whole text exactly as it is; edit it by hand"
                .into(),
        );
        report.record_error(ErrorClass::FactMismatch);
        return;
    }
    let ((kept, plain), (rekept, replain)) = (split(&original), split(&response));
    if kept != rekept {
        report.blocks.push(
            "preserve check: the rewrite changes, adds, removes or moves a paragraph outside plain prose (letters, ASCII digits, spaces, line breaks, `.`, `,`, `;`, `:`, `'`, `\"`, `(`, `)`, `-`, `/`, `%`, `&` and `$` before a digit, opening with a letter, digit, `(` or `$` before a digit, with no character reference, underline or delimiter row), which the check does not read; leave those paragraphs as they are and edit them by hand"
                .into(),
        );
        report.record_error(ErrorClass::FactMismatch);
        return;
    }
    compare(plain.into_iter().zip(replain), report);
}

/// The preserve check over plain text (see `check_preserved`), each pair an
/// original and its rewrite compared on their own.
fn compare<'a>(pairs: impl Iterator<Item = (&'a str, &'a str)>, report: &mut Report) {
    let soft = |text: &str| {
        SOFT_BREAK
            .replace_all(&ANY_DASH.replace_all(text, "-"), "${1}${2}${3}")
            .into_owned()
    };
    let (mut dropped, mut added, mut named, mut unread, mut polarity) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (original, response) in pairs {
        let (was, now) = (figures(&soft(original)), figures(&soft(response)));
        let (mut cited, mut recited) = (stated_citations(original), stated_citations(response));
        unread.extend(
            cited
                .iter()
                .chain(&recited)
                .filter(|(_, a)| a.is_none())
                .map(|(w, _)| w)
                .chain(was.iter().chain(&now).filter(|f| !known(f)))
                .cloned(),
        );
        cited.extend(parts(original));
        recited.extend(parts(response));
        dropped.extend(not_stated(&was, &now, String::as_str).into_iter().cloned());
        dropped.extend(
            not_stated(&cited, &recited, citation_key)
                .into_iter()
                .map(|(w, _)| w.clone()),
        );
        added.extend(not_stated(&now, &was, String::as_str).into_iter().cloned());
        named.extend(
            not_stated(&recited, &cited, citation_key)
                .into_iter()
                .map(|(w, _)| w.clone()),
        );
        for term in crate::gate_polarity::changed_terms(original, response) {
            if !polarity.contains(&term) {
                polarity.push(term);
            }
        }
    }
    let mut seen = std::collections::HashSet::new();
    unread.retain(|w| seen.insert(w.clone()));
    if !dropped.is_empty() {
        report.blocks.push(format!(
            "preserve check: the rewrite drops or changes {} from the original",
            dropped.join(", ")
        ));
    }
    if !added.is_empty() {
        report.blocks.push(format!(
            "preserve check: the rewrite adds {} that the original does not have",
            added.join(", ")
        ));
    }
    if !named.is_empty() {
        report.reviews.push(format!(
            "preserve check: {} not in the original; a person must check each",
            named.join(", ")
        ));
    }
    if !polarity.is_empty() {
        report.reviews.push(format!(
            "preserve check: polarity or negation wording changed ({}); a person must verify meaning was not reversed",
            polarity.join(", ")
        ));
    }
    if !dropped.is_empty() || !added.is_empty() || !named.is_empty() || !polarity.is_empty() {
        report.record_error(ErrorClass::FactMismatch);
    }
    if !unread.is_empty() {
        report.reviews.push(format!(
            "preserve check: could not read {} whole; a person must compare each with the original",
            unread.join(", ")
        ));
        report.record_error(ErrorClass::RouteError);
    }
}

fn report_json(report: &Report) -> Json {
    let list = |items: &[String]| Json::Array(items.iter().map(|s| Json::str_obj(s)).collect());
    let (verdict, _) = report.verdict();
    Json::Object(vec![
        ("verdict".into(), Json::str_obj(verdict)),
        (
            "status".into(),
            report.status.as_deref().map_or(Json::Null, Json::str_obj),
        ),
        ("blocks".into(), list(&report.blocks)),
        ("reviews".into(), list(&report.reviews)),
        ("notes".into(), list(&report.notes)),
        (
            "calculations".into(),
            Json::Array(
                report
                    .calculations
                    .iter()
                    .map(|c| {
                        Json::Object(vec![
                            ("text".into(), Json::str_obj(&c.text)),
                            ("computed".into(), Json::str_obj(&c.computed)),
                            ("matches".into(), Json::Bool(c.matches)),
                            ("exact".into(), Json::Bool(c.exact)),
                        ])
                    })
                    .collect(),
            ),
        ),
        (
            "error_classes".into(),
            Json::Array(
                report
                    .error_classes
                    .iter()
                    .map(|c| Json::str_obj(c.as_str()))
                    .collect(),
            ),
        ),
    ])
}

#[derive(clap::Args)]
pub struct Args {
    /// The model response to check, or - for standard input.
    response: String,
    /// Print the findings as JSON.
    #[arg(long)]
    json: bool,
    /// A JSON facts file; each dollar amount or percentage in the draft that
    /// is neither a fact nor a shown calculation's result asks for review.
    #[arg(long)]
    facts: Option<String>,
    /// A Claude Code or Codex JSONL transcript; harvests exact dollar amounts
    /// and percentages from recorded successful canonical read-only and exact
    /// shell command (`Bash`, `exec`, `command_execution`) tool results
    /// (accepting exact canonical read-only names on `mcp_tool_call`, rejecting
    /// duplicate call IDs, mutating, namespaced or unrecognised tools, user or
    /// assistant prose, tool inputs and errors) and combines cleanly with
    /// `--facts` when both are supplied.
    #[arg(long = "facts-from")]
    facts_from: Option<String>,
    /// A JSON authorities file; each section of a named Act or ruling id the
    /// draft cites that is not listed asks for review. Other citations are
    /// not checked.
    #[arg(long)]
    authorities: Option<String>,
    /// A UTF-8 text file the draft may quote; repeat for each source. Each
    /// quoted span not found verbatim in one asks for review.
    #[arg(long = "source")]
    sources: Vec<String>,
    /// A JSON client-context file with `other_clients` figures and `joint`
    /// ownership shares; cross-client matches, missing or undocumented share
    /// changes, and calculations applying another share ask for review.
    #[arg(long = "client-context")]
    client_context: Option<String>,
    /// The UTF-8 text the response rewrites. Each word with a digit, as
    /// written, with any unit word after it, and each Act section, ruling id,
    /// Division, Part and Schedule it holds must appear in the response as
    /// often, and the response may add no word with a digit, or the gate
    /// blocks (exit 1). Only plain-prose paragraphs without character
    /// references or Markdown line triggers may change; every other paragraph
    /// must stay unchanged and in place, and a text holding a line opening with
    /// whitespace or an ordered-list marker, a code fence, an HTML tag, comment
    /// or autolink, `$` maths or a footnote definition may not change at all,
    /// or the gate blocks (exit 1). A citation the response adds, a citation the
    /// gate cannot read whole and a figure with a character it does not know
    /// ask for review (exit 3). A file it cannot read stops the gate (exit 2).
    /// Otherwise this check passes (exit 0, unless another check finds
    /// something).
    #[arg(long = "preserve-from")]
    preserve_from: Option<String>,
    /// Write a deterministic unsigned SHA-256 integrity receipt JSON file to
    /// PATH before emitting the report and returning PASS (0), BLOCK (1) or
    /// REVIEW (3). Returns exit 2 if writing fails or PATH aliases the
    /// response, any supplied input file or any loaded repository source file.
    /// Marks `signed: false` and `integrity_kind: "unsigned_sha256_digest"`;
    /// provides deterministic integrity checking, not a digital signature.
    #[arg(long, value_name = "PATH", conflicts_with = "verify_receipt")]
    receipt: Option<String>,
    /// Verify a saved unsigned SHA-256 integrity receipt at PATH against the
    /// supplied response, inputs, guide and freshly recomputed report. Exits 0
    /// on match, 1 on digest/field mismatch or tampering, and 2 if an input or
    /// receipt file cannot be read or parsed.
    #[arg(
        long = "verify-receipt",
        value_name = "PATH",
        conflicts_with = "receipt"
    )]
    verify_receipt: Option<String>,
}

const RECEIPT_DOMAIN: &[u8] = b"drdebits.gate.receipt.v1\0";

#[cfg(windows)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct FileId {
    volume: u32,
    index_high: u32,
    index_low: u32,
}

#[cfg(unix)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct FileId {
    dev: u64,
    ino: u64,
}

#[cfg(windows)]
fn file_id_from_handle(handle: std::os::windows::io::RawHandle) -> std::io::Result<FileId> {
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    if unsafe { GetFileInformationByHandle(handle, &mut info) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(FileId {
        volume: info.dwVolumeSerialNumber,
        index_high: info.nFileIndexHigh,
        index_low: info.nFileIndexLow,
    })
}

#[cfg(windows)]
pub(crate) fn file_id_from_file(file: &std::fs::File) -> std::io::Result<FileId> {
    use std::os::windows::io::AsRawHandle;
    file_id_from_handle(file.as_raw_handle())
}

#[cfg(unix)]
pub(crate) fn file_id_from_file(file: &std::fs::File) -> std::io::Result<FileId> {
    use std::os::unix::fs::MetadataExt;
    let meta = file.metadata()?;
    Ok(FileId {
        dev: meta.dev(),
        ino: meta.ino(),
    })
}

#[cfg(windows)]
fn stdin_file_id() -> Option<FileId> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{FILE_TYPE_DISK, GetFileType};
    let handle = std::io::stdin().as_raw_handle();
    if unsafe { GetFileType(handle) } == FILE_TYPE_DISK {
        file_id_from_handle(handle).ok()
    } else {
        None
    }
}

#[cfg(unix)]
fn stdin_file_id() -> Option<FileId> {
    use std::os::fd::AsRawFd;
    let fd = std::io::stdin().as_raw_fd();
    let mut stat: libc::stat = unsafe { std::mem::zeroed() };
    if unsafe { libc::fstat(fd, &mut stat) } == 0 && (stat.st_mode & libc::S_IFMT) == libc::S_IFREG
    {
        Some(FileId {
            dev: stat.st_dev as u64,
            ino: stat.st_ino as u64,
        })
    } else {
        None
    }
}

/// Inspect the destination path without blocking on named pipes (FIFOs) and
/// reject non-regular existing file types (directories, FIFOs, sockets, devices).
#[cfg(unix)]
fn file_id_at_path(path: &std::path::Path) -> std::io::Result<Option<FileId>> {
    use std::os::unix::fs::MetadataExt;
    match std::fs::metadata(path) {
        Ok(meta) => {
            if !meta.file_type().is_file() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "receipt destination must be a regular file",
                ));
            }
            Ok(Some(FileId {
                dev: meta.dev(),
                ino: meta.ino(),
            }))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Inspect the destination path, rejecting non-regular existing file types
/// before opening to extract the Windows volume/file-index identity.
#[cfg(windows)]
fn file_id_at_path(path: &std::path::Path) -> std::io::Result<Option<FileId>> {
    match std::fs::metadata(path) {
        Ok(meta) => {
            if !meta.file_type().is_file() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "receipt destination must be a regular file",
                ));
            }
            let file = std::fs::File::open(path)?;
            file_id_from_file(&file).map(Some)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Raw-byte snapshot of an input read once: the SHA-256 binds the original
/// unmodified bytes whilst `text` holds the UTF-8 newline-normalised view used
/// for evaluation, and `file_id` retains the underlying file identity.
struct LoadedInput {
    text: String,
    raw_sha256: String,
    file_id: Option<FileId>,
}

fn decode_normalised(bytes: &[u8]) -> Result<String, Fail> {
    let text = crate::py::decode_utf8(bytes).map_err(|e| Fail::Decode(e.to_string()))?;
    Ok(text.replace("\r\n", "\n").replace('\r', "\n"))
}

fn read_file_snapshot(path: &str) -> Result<LoadedInput, Fail> {
    let py_path = PyPath::new(path);
    let os_err = |e: std::io::Error| {
        Fail::Os(crate::py::oserror_str(
            &e,
            &py_path.display(),
            crate::py::OsStyle::Errno,
        ))
    };
    let mut file = std::fs::File::open(py_path.fs()).map_err(os_err)?;
    let file_id = file_id_from_file(&file).map_err(os_err)?;
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut file, &mut bytes).map_err(os_err)?;
    let text = decode_normalised(&bytes)?;
    let raw_sha256 = builder::sha256_hex(&bytes);
    Ok(LoadedInput {
        text,
        raw_sha256,
        file_id: Some(file_id),
    })
}

fn read_stream(mut reader: impl std::io::Read) -> Result<Vec<u8>, Fail> {
    let mut bytes = Vec::new();
    reader
        .read_to_end(&mut bytes)
        .map_err(|e| Fail::Os(e.to_string()))?;
    Ok(bytes)
}

fn read_response_snapshot(path: &str) -> Result<LoadedInput, Fail> {
    if path == "-" {
        let file_id = stdin_file_id();
        let bytes = read_stream(std::io::stdin())?;
        let raw_sha256 = builder::sha256_hex(&bytes);
        let text = String::from_utf8(bytes)
            .map_err(|_| Fail::Os("stream did not contain valid UTF-8".into()))?
            .replace("\r\n", "\n")
            .replace('\r', "\n");
        Ok(LoadedInput {
            text,
            raw_sha256,
            file_id,
        })
    } else {
        read_file_snapshot(path)
    }
}

fn read_optional_input(
    path: Option<&str>,
    what: &str,
    protected: &mut ProtectedInputs,
) -> Result<Option<LoadedInput>, String> {
    let Some(p) = path else {
        return Ok(None);
    };
    let input = read_file_snapshot(p).map_err(|e| format!("{what} file: {e}"))?;
    protected.protect_path(
        std::path::Path::new(p),
        input.file_id.expect("input snapshot carries FileId"),
    );
    Ok(Some(input))
}

fn canonical_or_parent_path(path: &std::path::Path) -> std::path::PathBuf {
    if let Ok(canon) = std::fs::canonicalize(path) {
        return canon;
    }
    let Some(name) = path.file_name() else {
        return path.to_path_buf();
    };
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    std::fs::canonicalize(dir).map_or_else(|_| path.to_path_buf(), |d| d.join(name))
}

/// Protected input set retaining BOTH captured file identities (for hard-link
/// and redirected-stdin alias detection) AND canonicalised input paths (so an
/// editor's atomic replacement of an input file at the same path is still
/// refused).
#[derive(Default)]
struct ProtectedInputs {
    ids: std::collections::HashSet<FileId>,
    paths: std::collections::HashSet<std::path::PathBuf>,
}

impl ProtectedInputs {
    fn protect_path(&mut self, path: &std::path::Path, id: FileId) {
        self.paths.insert(canonical_or_parent_path(path));
        self.ids.insert(id);
    }

    fn protect_id(&mut self, id: FileId) {
        self.ids.insert(id);
    }
}

fn check_receipt_destination(path: &str, protected: &ProtectedInputs) -> Result<(), String> {
    let dest = std::path::Path::new(path);
    if protected.paths.contains(&canonical_or_parent_path(dest)) {
        return Err(format!(
            "receipt path {path} aliases a protected input or repository file"
        ));
    }
    match file_id_at_path(dest) {
        Ok(Some(id)) if protected.ids.contains(&id) => Err(format!(
            "receipt path {path} aliases a protected input or repository file"
        )),
        Ok(_) => Ok(()),
        Err(e) => Err(format!("receipt file {path}: {e}")),
    }
}

/// SHA-256 digest of the canonical JSON manifest over all optional gate inputs.
/// Absent flags serialize as `null` (or `[]` for `--source`), distinct from
/// present empty files which serialize as the SHA-256 of empty bytes. Each
/// digest is computed over the exact original raw bytes before decoding.
pub fn inputs_manifest_sha256(
    facts: Option<&str>,
    facts_from: Option<&str>,
    authorities: Option<&str>,
    sources: &[String],
    client_context: Option<&str>,
    preserve_from: Option<&str>,
) -> String {
    let opt = |hash: Option<&str>| hash.map_or(Json::Null, Json::str_obj);
    let manifest = Json::Object(vec![
        ("authorities".into(), opt(authorities)),
        ("client_context".into(), opt(client_context)),
        ("facts".into(), opt(facts)),
        ("facts_from".into(), opt(facts_from)),
        ("preserve_from".into(), opt(preserve_from)),
        (
            "sources".into(),
            Json::Array(sources.iter().map(|h| Json::str_obj(h)).collect()),
        ),
    ]);
    let canonical = pyjson::dumps(&manifest, true);
    builder::sha256_hex(canonical.as_bytes())
}

/// SHA-256 digest of the effective whole-response prohibited-conclusion policy
/// loaded from `src/data/behaviour-tests.yaml`.
pub fn policy_sha256(conclusions: &[crate::model::Conclusion]) -> String {
    let items = conclusions
        .iter()
        .map(|c| {
            Json::Object(vec![
                ("definition".into(), Json::str_obj(&c.definition)),
                ("label".into(), Json::str_obj(&c.label)),
                (
                    "markers".into(),
                    Json::Array(c.markers.iter().map(|m| Json::str_obj(m)).collect()),
                ),
            ])
        })
        .collect();
    let policy = Json::Object(vec![("prohibited_conclusions".into(), Json::Array(items))]);
    let canonical = pyjson::dumps(&policy, true);
    builder::sha256_hex(canonical.as_bytes())
}

/// Compute `SHA256(b"drdebits.gate.receipt.v1\0" || canonical_json(fields))`.
pub fn receipt_self_hash(fields: &[(String, Json)]) -> String {
    let canonical_without_hash = pyjson::dumps(&Json::Object(fields.to_vec()), true);
    let mut preimage = RECEIPT_DOMAIN.to_vec();
    preimage.extend_from_slice(canonical_without_hash.as_bytes());
    builder::sha256_hex(&preimage)
}

#[allow(clippy::too_many_arguments)]
fn receipt_fields(
    sources: &crate::builder::Sources,
    response_sha256: &str,
    inputs_sha256: &str,
    report: &Report,
    report_val: &Json,
    verdict: &str,
    code: u8,
) -> Vec<(String, Json)> {
    let guide_sha256 = builder::build_digests(sources)
        .into_iter()
        .find(|(k, _)| *k == "guide_sha256")
        .expect("build_digests includes guide_sha256")
        .1;
    let policy_hash = policy_sha256(&sources.whole_response.prohibited_conclusions);
    let canonical_report = pyjson::dumps(report_val, true);
    let report_sha256 = builder::sha256_hex(canonical_report.as_bytes());
    vec![
        ("schema_version".into(), Json::Int(BigInt::from(1))),
        (
            "tool_version".into(),
            Json::str_obj(env!("CARGO_PKG_VERSION")),
        ),
        ("signed".into(), Json::Bool(false)),
        (
            "integrity_kind".into(),
            Json::str_obj("unsigned_sha256_digest"),
        ),
        ("verdict".into(), Json::str_obj(verdict)),
        ("exit_code".into(), Json::Int(BigInt::from(code))),
        (
            "status".into(),
            report.status.as_deref().map_or(Json::Null, Json::str_obj),
        ),
        ("guide_sha256".into(), Json::Str(guide_sha256)),
        ("policy_sha256".into(), Json::Str(policy_hash)),
        ("response_sha256".into(), Json::str_obj(response_sha256)),
        ("inputs_sha256".into(), Json::str_obj(inputs_sha256)),
        ("report_sha256".into(), Json::Str(report_sha256)),
    ]
}

#[allow(clippy::too_many_arguments)]
fn build_receipt(
    sources: &crate::builder::Sources,
    response_sha256: &str,
    inputs_sha256: &str,
    report: &Report,
    report_val: &Json,
    verdict: &str,
    code: u8,
) -> String {
    let mut fields = receipt_fields(
        sources,
        response_sha256,
        inputs_sha256,
        report,
        report_val,
        verdict,
        code,
    );
    let receipt_sha256 = receipt_self_hash(&fields);
    fields.push(("receipt_sha256".into(), Json::Str(receipt_sha256)));
    format!("{}\n", pyjson::dumps(&Json::Object(fields), true))
}

/// Ownership-tracked temporary file created exclusively via `create_new(true)`.
/// Only files created by this invocation are removed on drop; a pre-existing
/// path that collides with `create_new(true)` is never deleted.
struct OwnedTemp(Option<std::path::PathBuf>);

impl OwnedTemp {
    fn write_new(path: std::path::PathBuf, body: &[u8]) -> std::io::Result<Self> {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        let owned = Self(Some(path));
        file.write_all(body)?;
        file.flush()?;
        Ok(owned)
    }

    fn path(&self) -> &std::path::Path {
        self.0.as_deref().expect("active temp path")
    }

    fn disarm(&mut self) {
        self.0 = None;
    }
}

impl Drop for OwnedTemp {
    fn drop(&mut self) {
        if let Some(path) = &self.0 {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Atomically publish a receipt to `path`, verifying `path` does not alias any
/// protected input or repository file both before creation and immediately
/// before publication.
///
/// Filesystem trust assumption: re-validating destination identity immediately
/// before `rename` narrows the race window to the final rename syscall, but
/// assumes the destination parent directory is not concurrently manipulated by
/// an adversarial writer.
fn publish_receipt_with(
    path: &str,
    body: &[u8],
    protected: &ProtectedInputs,
    fill_nonce: &mut dyn FnMut(&mut [u8]) -> Result<(), String>,
    before_publish: Option<&mut dyn FnMut()>,
) -> Result<(), String> {
    check_receipt_destination(path, protected)?;
    let dest = std::path::Path::new(path);
    let parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    let mut nonce = [0u8; 8];
    fill_nonce(&mut nonce).map_err(|e| format!("receipt file {path}: {e}"))?;
    let suffix = nonce.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let tmp_path = parent.join(format!(".drdebits-receipt-{suffix}.tmp"));
    let mut owned =
        OwnedTemp::write_new(tmp_path, body).map_err(|e| format!("receipt file {path}: {e}"))?;
    if let Some(hook) = before_publish {
        hook();
    }
    check_receipt_destination(path, protected)?;
    std::fs::rename(owned.path(), dest).map_err(|e| format!("receipt file {path}: {e}"))?;
    owned.disarm();
    Ok(())
}

fn write_receipt_atomic(
    path: &str,
    body: &[u8],
    protected: &ProtectedInputs,
) -> Result<(), String> {
    publish_receipt_with(
        path,
        body,
        protected,
        &mut |buf| getrandom::fill(buf).map_err(|e| format!("os entropy failed: {e}")),
        None,
    )
}

/// Read and parse the `--facts` or `--authorities` file, when one is given.
pub(crate) fn load_list<T>(
    path: Option<&str>,
    what: &str,
    parse: fn(&str) -> Result<T, String>,
) -> Result<Option<T>, String> {
    path.map(|path| {
        builder::read_text(&PyPath::new(path))
            .map_err(|e| format!("{what} file: {e}"))
            .and_then(|text| parse(&text))
    })
    .transpose()
}

pub fn main(root: Option<&str>, args: Args) -> u8 {
    let loaded = crate::root_for(root).and_then(|root| {
        let sources = builder::load_sources(&root)?;
        let response = read_response_snapshot(&args.response)?;
        Ok((sources, response))
    });
    let (sources, response) = match loaded {
        Ok(found) => found,
        Err(e) => {
            errln!("gate: {e}");
            return EXIT_COULD_NOT_RUN;
        }
    };
    let loaded_inputs = (|| -> Result<_, String> {
        let mut protected = ProtectedInputs::default();
        for (path, id) in &sources.loaded_files {
            protected.protect_path(path, *id);
        }
        if args.response == "-" {
            if let Some(id) = response.file_id {
                protected.protect_id(id);
            }
        } else {
            protected.protect_path(
                std::path::Path::new(&args.response),
                response.file_id.expect("file response carries FileId"),
            );
        }
        let raw_facts = read_optional_input(args.facts.as_deref(), "facts", &mut protected)?;
        let facts = raw_facts
            .as_ref()
            .map(|i| load_facts(&i.text))
            .transpose()?;
        let raw_facts_from =
            read_optional_input(args.facts_from.as_deref(), "facts-from", &mut protected)?;
        let from_transcript = raw_facts_from
            .as_ref()
            .map(|i| load_facts_from(&i.text))
            .transpose()?;
        let facts = merge_facts(facts, from_transcript);
        let raw_authorities =
            read_optional_input(args.authorities.as_deref(), "authorities", &mut protected)?;
        let authorities = raw_authorities
            .as_ref()
            .map(|i| load_authorities(&i.text))
            .transpose()?;
        let raw_client_context = read_optional_input(
            args.client_context.as_deref(),
            "client-context",
            &mut protected,
        )?;
        let client_context = raw_client_context
            .as_ref()
            .map(|i| load_client_context(&i.text))
            .transpose()?;
        let source_snaps = args
            .sources
            .iter()
            .map(|path| read_file_snapshot(path).map_err(|e| format!("source file: {e}")))
            .collect::<Result<Vec<LoadedInput>, String>>()?;
        for (p, snap) in args.sources.iter().zip(&source_snaps) {
            protected.protect_path(
                std::path::Path::new(p),
                snap.file_id.expect("input snapshot carries FileId"),
            );
        }
        let quoted: Vec<String> = source_snaps.iter().map(|s| s.text.clone()).collect();
        let source_hashes: Vec<String> =
            source_snaps.iter().map(|s| s.raw_sha256.clone()).collect();
        let raw_original = read_optional_input(
            args.preserve_from.as_deref(),
            "preserve-from",
            &mut protected,
        )?;
        let inputs_sha256 = inputs_manifest_sha256(
            raw_facts.as_ref().map(|i| i.raw_sha256.as_str()),
            raw_facts_from.as_ref().map(|i| i.raw_sha256.as_str()),
            raw_authorities.as_ref().map(|i| i.raw_sha256.as_str()),
            &source_hashes,
            raw_client_context.as_ref().map(|i| i.raw_sha256.as_str()),
            raw_original.as_ref().map(|i| i.raw_sha256.as_str()),
        );
        let original = raw_original.map(|i| i.text);
        Ok((
            facts,
            authorities,
            client_context,
            quoted,
            original,
            inputs_sha256,
            protected,
        ))
    })();
    let (facts, authorities, client_context, quoted, original, inputs_sha256, protected) =
        match loaded_inputs {
            Ok(lists) => lists,
            Err(e) => {
                errln!("gate: {e}");
                return EXIT_COULD_NOT_RUN;
            }
        };
    if let Some(receipt_path) = &args.receipt
        && let Err(e) = check_receipt_destination(receipt_path, &protected)
    {
        errln!("gate: {e}");
        return EXIT_COULD_NOT_RUN;
    }
    let mut report = check(
        &response.text,
        &sources.whole_response.prohibited_conclusions,
    );
    if let Some(facts) = &facts {
        check_facts(&response.text, facts, &mut report);
    } else {
        report.notes.push(
            "No facts supplied. Dollar amounts and percentages were not traced. Use --facts or --facts-from."
                .into(),
        );
    }
    if let Some(authorities) = &authorities {
        check_authorities(&response.text, authorities, &mut report);
    }
    if let Some(context) = &client_context {
        check_client_context(&response.text, facts.as_deref(), context, &mut report);
    }
    if !quoted.is_empty() {
        check_quotes(&response.text, &quoted, &mut report);
    }
    if let Some(original) = &original {
        check_preserved(&response.text, original, &mut report);
    }
    let (verdict, code) = report.verdict();
    let report_val = report_json(&report);
    if let Some(verify_path) = &args.verify_receipt {
        let expected = receipt_fields(
            &sources,
            &response.raw_sha256,
            &inputs_sha256,
            &report,
            &report_val,
            verdict,
            code,
        );
        return crate::gate_receipt::run_verify_receipt(verify_path, &expected, args.json);
    }
    if let Some(receipt_path) = &args.receipt {
        let receipt_body = build_receipt(
            &sources,
            &response.raw_sha256,
            &inputs_sha256,
            &report,
            &report_val,
            verdict,
            code,
        );
        if let Err(e) = write_receipt_atomic(receipt_path, receipt_body.as_bytes(), &protected) {
            errln!("gate: {e}");
            return EXIT_COULD_NOT_RUN;
        }
    }
    if args.json {
        outln!("{}", pyjson::dumps(&report_val, false));
        return code;
    }
    outln!(
        "gate: {verdict}{}",
        report
            .status
            .as_deref()
            .map_or(String::new(), |s| format!(" ({s})"))
    );
    for (label, items) in [
        ("block", &report.blocks),
        ("review", &report.reviews),
        ("note", &report.notes),
    ] {
        for item in items {
            outln!("  {label}: {item}");
        }
    }
    if !report.error_classes.is_empty() {
        let classes: Vec<&str> = report.error_classes.iter().map(|c| c.as_str()).collect();
        outln!("  error classes: {}", classes.join(", "));
    }
    for c in report.calculations.iter().filter(|c| c.matches) {
        outln!("  reperformed: {}", c.text);
    }
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arithmetic_rejects_unknown_operators_and_missing_operands() {
        for expression in ["2 ^ 3", "2 + )"] {
            assert!(
                tokens(expression)
                    .and_then(|toks| parse_tokens(&toks, None))
                    .is_none(),
                "{expression}"
            );
        }
    }

    #[test]
    fn a_ruling_has_no_subsection_to_strip() {
        let authority = Authority::read("TR 2020/1").unwrap();
        assert_eq!(authority.section(), "TR 2020/1");
    }

    /// Integer division truncates towards zero, so a negative fraction needs
    /// the step down that a positive one does not.
    #[test]
    fn floor_rounds_down_on_both_sides_of_zero() {
        let q = |n: i64, d: i64| Q::new(BigInt::from(n), BigInt::from(d));
        for ((n, d), floor) in [((7, 2), 3), ((-7, 2), -4), ((-6, 2), -3), ((6, 2), 3)] {
            assert!(q(n, d).floor().equals(&q(floor, 1)), "{n}/{d}");
        }
        assert!(q(1, 3).less_than(&q(1, 2)) && !q(1, 2).less_than(&q(1, 2)));
    }

    /// Over 5,000 seeded pairs of plain-prose texts matching `PLAIN` with no
    /// leading whitespace or line triggers, the preserve check finds what the
    /// plain comparison finds on the whole texts, whatever their paragraphs and
    /// line endings.
    #[test]
    fn a_text_without_markup_is_compared_as_plain_prose() {
        let words = [
            "$5",
            "million",
            "per",
            "year",
            "10%",
            "s",
            "8-1",
            "of",
            "the",
            "Income",
            "Tax",
            "Assessment",
            "Act",
            "1997",
            "R&D",
            "P&L",
            "AT&T",
            "thou-",
            "sand",
            "A$1,200",
            "(250)",
            "2026-27",
            "cap",
            "Div",
            "7A",
        ];
        let gaps = [" ", "\n", "\n\n", "\r\n", "\r\n\r\n", "\r"];
        let mut seed = 0x5eed_340a_u64;
        let mut below = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            usize::try_from(seed % n as u64).unwrap()
        };
        for case in 0..5_000 {
            let mut picked: Vec<&str> = (0..below(14)).map(|_| words[below(words.len())]).collect();
            let [original, mut rewrite] = [(); 2].map(|_| {
                let mut text = String::new();
                for (i, word) in picked.iter().enumerate() {
                    if i > 0 {
                        text.push_str(gaps[below(gaps.len())]);
                    }
                    text.push_str(word);
                }
                text
            });
            if below(2) == 0 {
                picked.push(words[below(words.len())]);
                if !rewrite.is_empty() {
                    rewrite.push(' ');
                }
                rewrite.push_str(&picked.join(" "));
            }
            let (mut split, mut whole) = (Report::default(), Report::default());
            check_preserved(&rewrite, &original, &mut split);
            let lf = |text: &str| text.replace("\r\n", "\n").replace('\r', "\n");
            compare(
                std::iter::once((lf(&original).as_str(), lf(&rewrite).as_str())),
                &mut whole,
            );
            assert_eq!(
                (split.blocks, split.reviews),
                (whole.blocks, whole.reviews),
                "{case}: {original:?} -> {rewrite:?}"
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn invalid_windows_handle_returns_os_error() {
        assert!(file_id_from_handle(std::ptr::null_mut()).is_err());
    }

    #[test]
    fn publish_receipt_fault_paths_preserve_ownership_and_clean_up_temps() {
        let dir = tempfile::tempdir().unwrap();
        let protected_file = dir.path().join("input.txt");
        std::fs::write(&protected_file, "keep me").unwrap();
        let protected_id = file_id_at_path(&protected_file).unwrap().unwrap();
        let mut protected = ProtectedInputs::default();
        protected.protect_path(&protected_file, protected_id);

        let count_temps = || {
            std::fs::read_dir(dir.path())
                .unwrap()
                .filter_map(Result::ok)
                .filter(|e| {
                    e.file_name()
                        .to_string_lossy()
                        .starts_with(".drdebits-receipt-")
                })
                .count()
        };

        // 1. Entropy acquisition failure returns Err without creating any file.
        let dest1 = dir.path().join("entropy.json");
        let err = publish_receipt_with(
            dest1.to_str().unwrap(),
            b"{}\n",
            &protected,
            &mut |_| Err("entropy unavailable".into()),
            None,
        )
        .unwrap_err();
        assert!(err.contains("entropy unavailable"), "{err}");
        assert!(!dest1.exists());
        assert_eq!(count_temps(), 0);

        // 2. Temp-file collision fails closed WITHOUT deleting the pre-existing unowned file.
        let fixed_nonce = [0xab; 8];
        let pre_existing_tmp = dir.path().join(".drdebits-receipt-abababababababab.tmp");
        std::fs::write(&pre_existing_tmp, "unowned sentinel").unwrap();
        let dest2 = dir.path().join("collision.json");
        let err = publish_receipt_with(
            dest2.to_str().unwrap(),
            b"{}\n",
            &protected,
            &mut |buf| {
                buf.copy_from_slice(&fixed_nonce);
                Ok(())
            },
            None,
        )
        .unwrap_err();
        assert!(err.contains("receipt file"), "{err}");
        assert_eq!(
            std::fs::read_to_string(&pre_existing_tmp).unwrap(),
            "unowned sentinel",
            "pre-existing colliding temp file must never be deleted"
        );
        std::fs::remove_file(&pre_existing_tmp).unwrap();

        // 3. Destination identity changes between validation and publication (hard link to protected input).
        let dest3 = dir.path().join("toctou.json");
        let dest3_clone = dest3.clone();
        let protected_clone = protected_file.clone();
        let err = publish_receipt_with(
            dest3.to_str().unwrap(),
            b"{}\n",
            &protected,
            &mut |buf| {
                buf.copy_from_slice(&[0xcd; 8]);
                Ok(())
            },
            Some(&mut || {
                std::fs::hard_link(&protected_clone, &dest3_clone).unwrap();
            }),
        )
        .unwrap_err();
        assert!(err.contains("aliases a protected"), "{err}");
        assert_eq!(std::fs::read_to_string(&protected_file).unwrap(), "keep me");
        assert_eq!(count_temps(), 0, "owned temp file must be cleaned up");

        // 4. Rename failure (directory created at dest before rename) cleans up owned temp file.
        let dest4 = dir.path().join("becomes-dir");
        let dest4_clone = dest4.clone();
        let err = publish_receipt_with(
            dest4.to_str().unwrap(),
            b"{}\n",
            &protected,
            &mut |buf| {
                buf.copy_from_slice(&[0xef; 8]);
                Ok(())
            },
            Some(&mut || {
                std::fs::create_dir(&dest4_clone).unwrap();
            }),
        )
        .unwrap_err();
        assert!(err.contains("receipt file"), "{err}");
        assert_eq!(
            count_temps(),
            0,
            "owned temp file must be cleaned up on rename failure"
        );

        // 5. Atomic replacement of an input file (new identity B at same protected path) is still refused.
        let replacement = dir.path().join("replacement.tmp");
        std::fs::write(&replacement, "edited by user").unwrap();
        std::fs::rename(&replacement, &protected_file).unwrap();
        let err = write_receipt_atomic(protected_file.to_str().unwrap(), b"{}\n", &protected)
            .unwrap_err();
        assert!(err.contains("aliases a protected"), "{err}");
        assert_eq!(
            std::fs::read_to_string(&protected_file).unwrap(),
            "edited by user"
        );

        // 6. Repository source loaded via load_sources records its FileId during load,
        //    protecting both the original identity (via hard link) and the path after atomic replacement.
        let repo_copy = tempfile::tempdir().unwrap();
        let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..");
        for sub in ["src/data", "src/guide"] {
            let dst_sub = repo_copy.path().join(sub);
            std::fs::create_dir_all(&dst_sub).unwrap();
            for entry in std::fs::read_dir(repo_root.join(sub)).unwrap() {
                let entry = entry.unwrap();
                std::fs::copy(entry.path(), dst_sub.join(entry.file_name())).unwrap();
            }
        }
        let loaded_sources =
            builder::load_sources(&PyPath::new(&repo_copy.path().to_string_lossy())).unwrap();
        let mut repo_protected = ProtectedInputs::default();
        for (p, id) in &loaded_sources.loaded_files {
            repo_protected.protect_path(p, *id);
        }
        let bt = repo_copy.path().join("src/data/behaviour-tests.yaml");
        let bt_old_link = repo_copy.path().join("old-bt-link.yaml");
        std::fs::hard_link(&bt, &bt_old_link).unwrap();
        let bt_new = repo_copy.path().join("new-bt.yaml");
        std::fs::write(&bt_new, "replaced repo file").unwrap();
        std::fs::rename(&bt_new, &bt).unwrap();
        // Both the replaced path AND the hard link to the original loaded FileId are refused.
        assert!(check_receipt_destination(bt.to_str().unwrap(), &repo_protected).is_err());
        assert!(check_receipt_destination(bt_old_link.to_str().unwrap(), &repo_protected).is_err());

        // 7. Non-regular/invalid destination paths and failing stream reads fail cleanly.
        assert!(file_id_at_path(std::path::Path::new("bad\0path")).is_err());
        assert_eq!(
            canonical_or_parent_path(std::path::Path::new("")),
            std::path::PathBuf::from("")
        );
        assert_eq!(
            canonical_or_parent_path(std::path::Path::new("nonexistent-dir-xyz/file.json")),
            std::path::PathBuf::from("nonexistent-dir-xyz/file.json")
        );
        struct FailingReader;
        impl std::io::Read for FailingReader {
            fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("broken pipe"))
            }
        }
        assert!(read_stream(FailingReader).is_err());
    }

    #[test]
    fn amount_key_matches_same_across_edge_cases() {
        let big: BigInt = "12345678901234567890123456789012345678901234567890"
            .parse()
            .expect("big int");
        let scale: BigInt = BigInt::from(10).pow(20);
        let samples = [
            Amount::new(Q::new(BigInt::from(0), BigInt::from(1)), false),
            Amount::new(Q::new(BigInt::from(0), BigInt::from(100)), false),
            Amount::new(Q::new(BigInt::from(0), BigInt::from(-7)), false),
            Amount::new(Q::new(BigInt::from(0), BigInt::from(1)), true),
            Amount::new(Q::new(BigInt::from(0), BigInt::from(100)), true),
            Amount::new(Q::new(BigInt::from(1), BigInt::from(2)), false),
            Amount::new(Q::new(BigInt::from(2), BigInt::from(4)), false),
            Amount::new(Q::new(BigInt::from(-50), BigInt::from(100)), false),
            Amount::new(Q::new(BigInt::from(2), BigInt::from(-4)), false),
            Amount::new(Q::new(BigInt::from(1), BigInt::from(2)), true),
            Amount::new(Q::new(BigInt::from(50), BigInt::from(100)), true),
            Amount::new(Q::new(BigInt::from(1), BigInt::from(10)), false),
            Amount::new(Q::new(BigInt::from(1), BigInt::from(10)), true),
            Amount::new(Q::new(BigInt::from(10), BigInt::from(100)), true),
            Amount::new(Q::new(BigInt::from(100), BigInt::from(1)), false),
            Amount::new(Q::new(BigInt::from(-10000), BigInt::from(100)), false),
            Amount::new(Q::new(big.clone(), scale.clone()), false),
            Amount::new(Q::new(&big * 3, &scale * 3), false),
            Amount::new(Q::new(&big + 1, scale), false),
        ];
        let text_samples = [
            "$0", "$0.00", "-$0.00", "0%", "0.00%", "$100", "100.00", "-$100", "−$100", "10%",
            "10.00%", "$0.10", "0.1",
        ];
        let by_text: Vec<Amount> = text_samples.into_iter().filter_map(Amount::read).collect();
        let all: Vec<&Amount> = samples.iter().chain(by_text.iter()).collect();
        for a in &all {
            let ka = amount_key(a);
            for b in &all {
                let kb = amount_key(b);
                assert_eq!(ka == kb, a.same(b), "key mismatch for {ka:?} vs {kb:?}");
            }
        }
        let subset: Vec<&Amount> = all.iter().step_by(2).copied().collect();
        let set: std::collections::HashSet<AmountKey> =
            subset.iter().map(|a| amount_key(a)).collect();
        for a in &all {
            assert_eq!(
                set.contains(&amount_key(a)),
                subset.iter().any(|k| k.same(a))
            );
        }
    }

    #[test]
    fn check_facts_hash_index_handles_duplicates_derived_and_failed_calcs() {
        let big = "12345678901234567890123456789012345678901234567890";
        let json = format!(
            r#"{{"facts": {{"a": "$100", "b": "$100.00", "c": "-$100.00",
                "gst": "10.00%", "nil": "$0.00", "big": "${big}.50"}}}}"#
        );
        let facts = load_facts(&json).expect("valid facts");
        let text = format!(
            "$100 + $0 = $100\n\
             $100 × 10% = $10.00\n\
             $100 × 10% = $12.00\n\
             0% and ${big}.5\n\
             ${big}.51\n",
        );
        let mut report = Report {
            calculations: calculations(&text),
            ..Report::default()
        };
        check_facts(&text, &facts, &mut report);
        let big_note = format!("${big}.5 is equal in amount to fact 'big'");
        assert!(report.notes.iter().any(|n| {
            n.contains("$100 is equal in amount to 3 facts, 'a', 'b' and 'c'; ambiguous")
        }));
        assert!(
            report
                .notes
                .iter()
                .any(|n| n.contains("10% is equal in amount to fact 'gst'"))
        );
        assert!(
            report
                .notes
                .iter()
                .any(|n| n.contains("$0 is equal in amount to fact 'nil'"))
        );
        assert!(report.notes.iter().any(|n| n.contains(&big_note)));
        let joined_reviews = report.reviews.join("\n");
        assert!(!joined_reviews.contains("$10.00"), "{joined_reviews}");
        assert!(joined_reviews.contains("$12.00"), "{joined_reviews}");
        assert!(joined_reviews.contains("0%"), "{joined_reviews}");
        assert!(
            joined_reviews.contains(&format!("{big}.51")),
            "{joined_reviews}"
        );
    }
}
