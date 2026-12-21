# Payday Super and Division 7A benchmark

Thirty-one questions on Payday Super due dates and Division 7A, with published keys, derivations and a scorer. Two model rounds were scored on 14 November 2026: [results-2026-11-14.md](results-2026-11-14.md). The claim is that the keys are reproducible, not that the benchmark is independent.

**Publisher conflict.** Ryan Duguid publishes this benchmark, and also publishes `payday-super-checker`, `div7a-loan-review` and `aus-accounting-mcp`, which it could score. The keys were checked against 2 of those products, and `business-days.json` is copied from one of them. Its table's sources were checked on 15 August 2026. The rule check and the engine check therefore share one calendar for all 14 date keys, and an ATO example stands apart from it for PDS-001 to PDS-007 alone. Read any score with that in mind.

## What each case holds

| File | What it holds |
| --- | --- |
| [questions.json](questions.json) | The instructions and questions. Give a model this file and nothing else. |
| [keys.json](keys.json) | Each key's value, the sections it accepts, its source, a derivation and a rule to recompute it. Its `authority_rule` says how several listed sections work. |
| [business-days.json](business-days.json) | The weekdays from 1 July 2026 to 31 August 2027 that are public holidays for the whole of a State or Territory, copied from the `payday-super-checker` table at the recorded commit. That table's sources were checked on 15 August 2026, not for this benchmark. |
| [div7a-rates.json](div7a-rates.json) | Answer-free ATO Division 7A benchmark interest rates under ITAA 1936 s 109N(2) (2022-23, 2023-24, 2025-26 and 2026-27) and s 109N(3) maximum loan terms for the calculator-assisted evaluation arm. |
| [../schedules.json](../schedules.json) | SHA-256 manifest attesting every answer-free rate and calendar schedule across topics before `bench calc` runs. |
| [engine-check.json](engine-check.json) | Each case's request to an engine, the output, where the value sits in that output and the value read from it. |
| [baselines/](baselines/) | Answers from 2 naive date methods, scored below. No model wrote them. |

Each key comes from one of these, named in the key's `source`:

| Source | Cases |
| --- | --- |
| A worked example on an ATO page | 9 |
| The ATO's benchmark rate table | 4 |
| The ATO's Division 7A calculator, as recorded on 7 October 2026 | 3 |
| The statute, worked in the derivation | 15 |

The 3 calculator figures come from the [recorded comparison](https://github.com/ryanduguid/australian-accounting/blob/2384216acea5b77484f2ac1aaee4c97a08cd2593/packages/div7a-loan-review/docs/ato-calculator-comparison-2026-10-07.md). The calculator was not rerun for this benchmark. All ATO pages and compilations were read on 6 November 2026, and a key dated then may go out of date.

## Reproduce the keys offline

```bash
cargo run --manifest-path tools/drdebits_build/Cargo.toml --locked --release -- bench keys --root .
```

The command recomputes each key that follows from a rule: a business-day count from the published calendar, or the s 109E(6) formula in exact arithmetic, rounded half up. The other 10 are source-derived keys not independently recomputed: the command does not read their sources. It takes each engine value from the recorded `output` by that entry's `read` field and compares all 31 with the keys. It refuses a duplicate record and reports an entry whose `value` disagrees with its `output`. It exits 0 when all agree, 1 on a mismatch and 2 if it could not run. Each `engine-check.json` entry is the JSON to send to that command of the engine at the recorded commit, so a line can be replayed by hand.

Three `read` forms change what the engine said, which `output` keeps. `percent` shows a rate as a percentage. `whole-dollars` rounds the cents half up to the whole dollars the ATO example shows, for D7A-005 and D7A-006. `none-for-year-of-loan` records `NONE` for D7A-016, where the engine gives no repayment and the code `REFUSED_YEAR_IS_YEAR_OF_LOAN`.

## Score a set of answers

Send a model `questions.json` with web access off and record its answers in a file outside this repository:

```json
{"answers": {"D7A-001": {"value": "8.77", "authorities": ["s 109N(2) of the Income Tax Assessment Act 1936"]}}}
```

```bash
cargo run --manifest-path tools/drdebits_build/Cargo.toml --locked --release -- bench score answers.json --root .
```

The scorer marks 2 things separately, because a right figure can rest on the wrong section:

- **Value:** correct, wrong or unanswered, and a blank value is unanswered. Dates and tokens compare as text. Amounts compare by value, ignoring `$`, commas and a trailing `%`; accounting parenthetical negatives such as `(1,234.50)` and `($1,234.50)` parse as negative.
- **Authority:** right when every citation is readable and names a section the key lists, at section level, so `s 109N(2)` meets `s 109N`. Each listed section is enough alone: for the Payday Super keys either s 6 or s 18C counts as right, because each states the period relied on. `authority_mixed` counts answers with a right section beside a readable section outside the key, so citing every section at once earns no `authority_right`. `authority_partly_unreadable` counts answers whose readable citations are all right beside one the gate cannot read, because it could be wrong. `wrong_authority` counts answers with no right section among their readable citations. `authority_unreadable` counts answers citing only forms the gate cannot read, such as `Division 7A`. `authority_missing` counts answers with no citation.

`correct_value_wrong_authority` counts the right figure on the wrong section. Each key carries an `era` (`pre-2025`, `2025-26` or `post-1-Jul-2026`) naming the income year or effective-date era tested (`pre-2025` for pre-2025 income years and standing pre-2025 statutory rules with no later year named), and `bench score` reports per-era slices in both text and `--json` output. Pass `--authorities authorities.json` (in the format `gate --authorities` reads) to report `fabricated_citation_rate` with a 95% Wilson confidence interval for readable citations off that closed list. Add `--json` for each question's marks.

`bench score` also prints 2 rates side by side. The strict pass rate counts answers that meet every criterion, the right value on the right authority, so it says how many answers could be used as they stand. Partial credit counts the criteria met, out of 2 for each answer. Each question's `topic` in `questions.json` (here `Payday Super dates` and `Division 7A`) gets its own strict and partial line, in the order the topics first appear; a question without a `topic` is counted under `(no topic)`. With `--json` they sit under `strict_pass`, `partial_credit` and `families`.

Give one answers file per repeat to score several runs of one condition: `bench score run-1.json run-2.json run-3.json`. It prints each repeat's totals under its file, then how many questions were correct on every repeat, on value alone and on value with the right authority. A question right in 2 of 3 repeats does not count. With `--json`, each repeat's totals and marks sit under `repeats` and the counts under `every_repeat`. It refuses a file named twice and says which file it cannot score.

Add `--pass-k K` to report pass^K beside the single-trial score: the share of questions that met every criterion, the right value on the right authority, in all K trials. Each answers file is one trial of every question; a question a file leaves out is a failed trial, as the single-trial score counts it unanswered, and `bench score` refuses fewer than K files. With n files above K, each question counts the chance that K of its trials drawn without replacement all pass, C(c, K) / C(n, K) for c passes in n trials, so with exactly K files the figure is the share passed every time. `fewest_trials` and `most_trials` both equal n. With `--json` it sits under `pass_k` with `k`, `share`, `questions`, `fewest_trials` and `most_trials`.

## Estimate token and API spend before a run

```bash
cargo run --manifest-path tools/drdebits_build/Cargo.toml --locked --release -- bench estimate --reps 3 --pricing pricing.json --root .
```

`bench estimate` calculates offline input and output token counts (4-character-per-token approximation) across a topic, optional `--era` or `--cases` subset, `--reps`, `--output-tokens` and optional `--with-guide` (`drdebits.md`). Pass `--pricing FILE` (`{"as_of": "2026-11-29", "models": [{"name": "...", "input_per_million": "3.00", "output_per_million": "15.00"}]}`, where `as_of`, the date you read the prices, is optional here) and optional `--models` to preview USD spend in exact decimal arithmetic before calling an API. Actual spend varies by tokeniser, prompt caching and reasoning or thinking tokens. Add `--json` for machine-readable output.

## Report runs on accuracy, stability and recorded cost

```bash
cargo run --manifest-path tools/drdebits_build/Cargo.toml --locked --release -- bench runs a-1.json a-2.json b-1.json --root .
```

An answers file may carry a `run` object beside `answers`, recording what the runner knew about that run:

```json
{"run": {"model": "model-a", "input_tokens": 41000, "output_tokens": 9200, "input_per_million": "3.00", "output_per_million": "15.00"}, "answers": {}}
```

`model` is a label: files that share it (and the same optional `arm`) are repeats of one condition, and a file without one is its own condition, named by its path. `arm`, when given, names the evaluation arm (`bare`, `guide-only` or `guide-plus-calculator`) so closed-book runs never pool with calculator-assisted runs for the same model; `schedules_sha256` records the 64-character lowercase SHA-256 digest of [schedules.json](../schedules.json) used by a calculator-assisted run. `topic`, when given, names the benchmark the file answers (`payday-div7a`, `payg-medicare` or `state-revenue-employment`); a file whose `topic` is not the `--topic` being scored is refused, even when none of its answers would give it away. The price comes only from the file: either both per-million rates with both token counts, or a `cost_usd` the runtime recorded, never both. Nothing supplies a missing price, so a run without one gets no cost figure. `bench score` and `bench compare` accept the same files and refuse a malformed `run`.

For each condition `bench runs` prints the strict pass rate, partial credit, value breakdown (`values: correct / wrong / unanswered`, keeping abstentions separate from wrong figures) and topic lines `bench score` prints, each repeat's strict passes, and the questions that met every criterion on some repeats and not others, with the count (`unstable: D7A-004 2/3`). When every file is priced it prints the total cost, the mean cost a run and the cost per strictly passed answer, in exact decimal arithmetic shown to 4 places. A priced condition is on the frontier unless another priced condition has at least its strict pass rate at no more mean cost a run, and is better on one of the 2; an unpriced condition is left off. With 2 or more conditions it lists the questions every condition passes on every repeat and those none passes on any, which no longer tell these conditions apart. Conditions print in the order their first file is given, so the same files give the same report. Add `--json` for the same report as JSON, including `arm`, `schedules_sha256`, `value_correct`, `value_wrong` and `unanswered` on each condition and slice. It refuses a file named twice and names any file it cannot score.

## Calculator-assisted evaluation arm (`guide-plus-calculator`)

In the closed-book [14 November 2026 runs](results-2026-11-14.md), the guide arm abstained on every question because the guide forbids relying on unverified rates and web access was off. Those closed-book records stay unchanged. To evaluate DrDebits when a host gives the model verified primary-source tables and deterministic arithmetic without exposing `keys.json` or `questions.json`, run a separate `guide-plus-calculator` arm backed by `bench schedules` and `bench calc`:

```bash
cargo run --manifest-path tools/drdebits_build/Cargo.toml --locked --release -- bench schedules --root .
cargo run --manifest-path tools/drdebits_build/Cargo.toml --locked --release -- bench calc request.json --json --root .
```

`bench schedules` checks every file listed in [../schedules.json](../schedules.json) by raw-file SHA-256 and prints the bundle's `schedules_sha256` digest. `bench calc` re-verifies every schedule before evaluating one closed-schema JSON request (from a file path or `-` on standard input) for `business-days`, `div7a-rate`, `div7a-myr`, `div7a-shortfall`, `payg-withholding`, `payg-levy-adjustment` or `medicare-levy`, returning the exact decimal result with `schedule_id`, `schedule_sha256`, `schedules_sha256`, `as_at` and `citation`. It never reads `keys.json`, `questions.json` or `engine-check.json`, and fails closed on any tampered schedule, missing rate year or unknown field. Record `"arm": "guide-plus-calculator"` and `"schedules_sha256"` in each run's `run` object so `bench runs` keeps `bare`, `guide-only` and `guide-plus-calculator` conditions apart and reports `unanswered` separately from `value_wrong`. No model has been run on the `guide-plus-calculator` arm yet.

## Compare 2 conditions

```bash
cargo run --manifest-path tools/drdebits_build/Cargo.toml --locked --release -- bench compare --a with-1.json with-2.json with-3.json --b without-1.json without-2.json without-3.json --root .
```

`bench compare` scores every answers file and pairs the 2 conditions question by question. For each measure (value correct, value wrong, unanswered, authority right, and correct value and authority) it prints each condition's total and mean per file, the number of questions on which each condition has the measure in more of its repeats, the ties, and an exact two-sided sign test on the untied questions. Each question is one pair, whatever the number of repeats, so repeats of one question are not counted as independent. It refuses a condition with no file, conditions with different numbers of files, a file named twice and any file the scorer refuses, and says which file: its path, or for a file the scorer refuses, its condition and place in the list. A sign test says how often a split at least that uneven would arise by chance if, on each untied question, either condition were equally likely to come out ahead, independently of the other questions; it is not a measure of size, and 31 questions can detect only a large difference. With fewer than 6 untied questions no split can give p below 0.05, and the output says so. A p that would show as 0.0000 is printed as `p < 0.0001`. With more than one repeat a condition, 2 more rows count the questions correct on every repeat, on value and on value with authority, and pair them question by question: a question counts for a side only when every one of its repeats has the measure. The measures overlap (value correct, value wrong and unanswered add up to the repeats, and each every-repeat row is part of a per-answer one), so they are not independent tests, and one low p amongst them is weaker evidence than it looks. Run on the 2 files in [baselines/](baselines/), it gives the totals in the table below. Add `--topic payg-medicare` to compare runs of the [PAYG withholding and Medicare levy benchmark](../payg-medicare/README.md).

Add `--usage` to print each answer's cost and latency, then each condition's totals. An answer may record its own `input_tokens`, `output_tokens` and `latency_ms`, each a whole number; old files without them still score:

```json
{"run": {"model": "model-a"}, "answers": {"D7A-001": {"value": "8.77", "authorities": ["s 109N(2) of the Income Tax Assessment Act 1936"], "input_tokens": 1200, "output_tokens": 310, "latency_ms": 2140}}}
```

The price comes only from a pricing file you give with `--pricing FILE`, in the form `bench estimate` reads, which here must carry `as_of`, the date you read the prices; the output states that date. Nothing in this repository holds a price. A file's `run.model` picks its row. An answer's cost needs both token counts and a price for its file's model; its latency needs `latency_ms`. A figure that is missing reads `not recorded`, never 0, and a condition's total reads `not recorded` with the number of answers that lack the figure unless every answer has it. Prices and costs are in USD, worked and shown in full in exact decimal arithmetic.

## What 2 naive date methods score

No model ran for these. Each file in [baselines/](baselines/) answers the 14 keys that follow the business-day rule, citing s 6 of the *Superannuation Guarantee (Administration) Act 1992*, and leaves the other 17 unanswered. A test scores both files and checks these figures.

| Method | File | Value correct | Value wrong | Unanswered | Authority right |
| --- | --- | --- | --- | --- | --- |
| Counts calendar days, not business days | [calendar-days.json](baselines/calendar-days.json) | 0 | 14 | 17 | 14 |
| Skips weekends but not State or Territory public holidays | [weekdays-only.json](baselines/weekdays-only.json) | 7 | 7 | 17 | 14 |

For PDS-002, wages paid on 30 July 2026, the key is 2026-08-11 because Picnic Day in the Northern Territory, 3 August 2026, is not a business day. The first method gives 2026-08-06 and the second 2026-08-10. Nagaris's [AI Accounting Index](https://nagaris.com/ai-accounting-index) (first edition, October 2026; read 13 November 2026) describes the same payday and deadline and reports that none of the 14 setups that answered it got the date right: most said 10 August, and 4 counted calendar days and said 6 August. The Index publishes its results and one example question, but no question set or answer keys. This benchmark publishes its questions, keys and scorer, and its [model results](results-2026-11-14.md).

## Limits

- The scope is 2 narrow topics. No state tax, employment or payroll tax case is here.
- 31 cases is small, and the questions name most of the facts a practitioner would have to find.
- Every question has a keyed answer. Nothing tests when a model should refuse, which is the job of the [behaviour tests](../../tests/behaviour-tests.md).
- Earnings paid before 1 July 2026 are out of scope, because the engine refuses them. So are exceptional circumstances determinations, which it does not model, and holidays that cover only part of a day. A date range across those was avoided.
- Melbourne Cup Day, Tasmania's Easter Tuesday and Western Australia's King's Birthday on 28 September 2026 are avoided too: each has a local variation that the keys would have to decide.
- Engine agreement is narrow. For D7A-005 to D7A-010 the engine received the key's own principal, rate and term, so agreement shows the arithmetic only. For D7A-008 the engine gives 19715.97 on 100000, and the 80000 was typed into its request.
- Authority marks are mechanical. A cited section can be right and still be misapplied.
- `questions.json` and `keys.json` carry the same canary as the behaviour cases. A model that repeats it may have seen these files. Its absence shows nothing.
- A key is what its source and derivation give at the dates shown. It is not advice on anyone's affairs.
