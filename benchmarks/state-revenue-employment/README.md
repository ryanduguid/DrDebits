# State revenue, employment and Part IVC benchmark

Twelve questions across Australian state land tax (New South Wales, Victoria and Queensland), National Employment Standards termination notice and redundancy pay (*Fair Work Act 2009* (Cth) ss 117 and 119) and Part IVC taxation objection deadlines (*Taxation Administration Act 1953* (Cth) s 14ZW and *Acts Interpretation Act 1901* (Cth) s 36). Each question carries an explicit `difficulty` band (`everyday` or `hard`; 6 of each), and `bench keys` recomputes all 12 keys offline in exact arithmetic. No model has been run on these questions.

## What each case holds

| File | What it holds |
| --- | --- |
| [questions.json](questions.json) | The instructions, 12 questions, topics and `difficulty` bands (`everyday` or `hard`). Give a model this file and nothing else. |
| [keys.json](keys.json) | Each key's value, accepted statutory sections, primary source, derivation and inputs to recompute it offline. |

## Reproduce the keys offline

```bash
cargo run --manifest-path tools/drdebits_build/Cargo.toml --locked --release -- bench keys --topic state-revenue-employment --root .
```

The command recomputes all 12 keys and exits 0 when every value agrees, 1 on a mismatch and 2 if it could not run.

## Score a model's answers

Collect the model's answers into one JSON file shaped like this:

```json
{
  "run": {
    "model": "example-model",
    "topic": "state-revenue-employment",
    "duration_seconds": "18.40"
  },
  "answers": [
    {
      "id": "SRE-001",
      "value": "500.00",
      "authorities": ["s 3AL of the Land Tax Act 1956"]
    }
  ]
}
```

Then run `bench score` or `bench runs`:

```bash
cargo run --manifest-path tools/drdebits_build/Cargo.toml --locked --release -- bench score answers.json --topic state-revenue-employment --root .
cargo run --manifest-path tools/drdebits_build/Cargo.toml --locked --release -- bench runs run1.json run2.json --topic state-revenue-employment --root .
```

Each section listed under a key is enough alone: every cited section must appear in the key's accepted `authorities` list (sections are matched ignoring subsection/paragraph suffixes, whilst unlisted sections fail authority credit). `bench score` and `bench runs` slice results by `topic` and `difficulty` (`everyday` and `hard`). Answers files may also record `run.duration_seconds` so `bench runs` reports elapsed latency alongside strict accuracy, partial credit and recorded USD cost.

## Limits

- 12 cases cover core rate bands, statutory traps (no NSW special-trust threshold, Victorian 4% absentee surcharge on total taxable value, Queensland trustee threshold, the over-45 extra week of notice, the 10-year redundancy step-down from 16 to 12 weeks and Saturday-to-Monday s 36(2) roll-forward) and do not test state exemptions, land aggregation, modern award overrides or public holidays.
- `questions.json` and `keys.json` carry the benchmark canary. A key is what its source and derivation give at the dates shown and is not advice.
