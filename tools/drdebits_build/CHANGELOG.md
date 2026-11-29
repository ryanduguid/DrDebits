# Unreleased

- Relicensed Ryan Duguid's original work under Apache-2.0. Earlier releases keep their original terms.
- `docs-only select` and `docs-only gate` replace `.github/ci/docs_only.py`
  in `verify.yml`: the same selection, reasons, gate messages and exit codes,
  checked against the Python script on recorded trees. Usage errors now come
  from the argument parser (still exit 2), a `RESULTS` document with a
  repeated key is refused, a changed path that is not UTF-8 runs every job
  instead of failing, and a reason line escapes control characters in a path.

# drdebits_build changes

## 1.0.0 (unreleased)

The builder is licensed under FSL-1.1-ALv2 (Functional Source License, with
Apache-2.0 as the future licence) instead of MIT. Its port of PyYAML stays
under PyYAML's MIT licence, reproduced in `NOTICE`. Released versions keep
their licence.

The builder is now a Rust program. It replaces the Python package
`drdebits-build` 0.1.0, whose import package and Python API are removed. Build
and test it with the toolchain pinned in `rust-toolchain.toml`:

```bash
cargo run --manifest-path tools/drdebits_build/Cargo.toml --locked --release -- verify --root .
```

Every generated file, `SHA256SUMS` and the guide and case digests are byte for
byte what the Python builder wrote, and every finding, status line and exit
code is unchanged, except as listed below. A differential harness ran the
Python builder at llm-tax-guardrails 588784e and this binary over thousands of
generated source trees, records, responses files and bundles, and again over
2,500 source trees at 228dc40 after the port took in that revision's builder
changes; the only differences it found are the documented ones. `tests/data/python_readers.json`
pins how the Python builder read 878 YAML and 41 JSON texts, and the test
suite replays it on every platform.

### Command line

- `python -m drdebits_build build|verify|digests` becomes
  `drdebits_build build|verify|digests`. The module commands become
  subcommands: `compare`, `bundle`, `linkcheck` and `sources`, with the same
  arguments and exit codes.
- The Python library calls become subcommands: `score_from_file` is `score`,
  `assessment_lines` is `assess`, `read_source` is `read-source` and
  `assess_quote` is `quote`. They print what the function returned and exit 1,
  with `<command>: <reason>`, where the function raised.
- Usage and help text come from the Rust argument parser. A usage error still
  exits 2.
- `read-source --mode live` without approval names the
  `--live-retrieval-approved` flag instead of the Python keyword, and the
  result-record digest hint names `drdebits_build digests`.
- New `gate` command, with no Python counterpart: checks one high-impact
  draft against the output contract and recomputes each written `a op b = c`
  calculation in exact decimal arithmetic. A claimed result passes when it is
  within one unit of its last decimal place; each link of a chain must equal
  the next expression or, as in a running total, its leading number; division
  by zero, a lone bracketed amount such as `(120)`, which may be an
  accounting negative, a bracket that does not pair within its step, whose
  extent the gate cannot tell, and a sum that a word interrupts, such as
  `$100 + wages $200 + $50 = $250`, block, the last 2 even in a correct sum
  such as `(salary $1,000 - $200) = $800` or `$100 + wages $200 + $50 = $350`.
  A correct sum after a label that follows an amount and an operator, as in
  `Item 3 - Deductions $100 + $50 = $150`, blocks for the same reason, as
  does any other text but whitespace on either side of the operator, as in
  `FY2025 wages`, `2`, `...`, `$500 wages + ` or, with a dollar amount in it,
  `$20 wages `, since only `=` ends the look-back, not even a table cell
  boundary. So does an `=` followed by an amount after such text where no
  calculation the gate reads ends, right or wrong, as in
  `Wages $500 + super $50 = $600`, `Salary $80,000 + $5,000 bonus = $95,000`,
  `$100 + $50 (GST) = $160`, `2 + (3) ) = 6`, `| Rent | $500 × 52 | = $26,000 |`
  and `(95,000 + 20,000 - 10,000) / 480,000 = 105,000 / 480,000`, and a sum
  before a date read as prose, as in
  `Rent $500 × 52 weeks to 30/6/2026 = $26,001`; a label with a spaced hyphen
  after a number, as in `Year 1 - Depreciation = $2,000`, blocks too. A
  calculation does not start inside a hyphenated number, so
  `Rent 2025-07-01 + 2 + 2 = 5` and `FY 2025-26 + 1 = 27` block as such sums,
  and nor after a sign written after `$`, so `$-150 + 200 = 350` blocks, and
  so does the correct `$-150 + 200 = 50`. Every
  dash, such as an en dash or em dash, reads as a hyphen and every space,
  such as a no-break space, as a space, so `$1,000 – $200 = $800` is
  reperformed, and a spaced `X` multiplies as `x` does, so a spaced `X` that
  is a word, as in `2 + 3 = 5 X Factor`, blocks. A result the gate
  cannot read whole blocks, right or wrong: an `=` followed by a digit
  before the next `=`, other than one starting a calculation the gate
  reads after a `,` or `;`, after an amount and an operator, where no
  calculation the gate reads ends, as in `$100 + $50 = $ 150`,
  `$100 + $50 = A$150`, `$100 + $50 = approx. $150`, `$100 - $150 = $-50`,
  `2 + 3 == 5` and `$100 + $50 = $150k`, and other text with a digit, such as
  the formula in `Price $100 + 10% GST; in Excel use =A1*1.1`. Before a
  calculation the gate reads, a minus between 2 amounts with space on one
  side only also blocks, as in `$1,000- 200 + 50 = 250` or
  `$1,000 -200 + 50 = -150`. A continuation after a result also blocks
  when its next amount puts the sign after the dollar sign, as in
  `$1 + $1 = $2- $-1 = $4`. An unread subtraction can also follow a bracket
  or percent sign, as in `($1,000)- $200 = $900` and `20%- 5% = 16%`.
  The amount before such a minus is any word that holds a digit, as in
  `1,000)- 5 + 2 = 7` and `Net-1000- 5 + 2 = 7`, unless it is a code such as
  `A1` or `INV-1042`, a clock time, an ordinal, a compound such as `3-year`,
  a provision such as `7A`, a list marker, an explicit reference or closed
  by punctuation. A provision of an Act is such a reference, alone or
  closing a bracket: `s 104-10`, `ss 8-1`, `s. 6D(4)`, `§ 8-1`,
  `subsection 9-5(1)`, `para 45` and `(see s 8-1)`. The pattern is not the
  authorities check: it takes `para 45` with no bracketed part, and is
  otherwise narrower, so `S 1000`, `SEC 30` and `s 1,000` stay amounts.
  A period label before a bracket-opening minus, or before a minus in the
  middle of the text, no longer hides an amount earlier in its clause, as in
  `$1,000 in 2025-(200 + 50 = 250)`.
  Words or a date after the amount do not hide it, as in
  `$1,000 (GST exclusive) -5 + 2 = -3` and
  `$1,000 as at 30/6/2026 -5 + 2 = -3`, up to the punctuation that closes
  its clause. A minus with a space before it only and a number after it
  is an operator mid sentence too, as in `$1,000 -200 adjustment 5 + 2 = 7`.
  Otherwise a minus, `x` or `/` counts as an
  operator only with spaces round it, so
  dates such as `1/7/2025` and fractions such as `1/11` are not read as one,
  and nor is `$100/wages`, which reads as a rate such as `$2,000/month`.
  Before an `=` that no read calculation ends, a `/`, `x` or `X` between
  numbers outside a date is one with or without spaces, and so is an
  unspaced minus before `$`, so `$12,000/4 bonus = $3,000`, `100/4 = 25 x 1`,
  `GST is 1/11 of the price = $100`, `2x3 = 6` and `$1,000-$200 = $800`
  block, and so do a minus spaced on one side only and a minus, `/`, `x` or
  `X` joined to the next number but not to the text before it, as in
  `$1,000 -200 = $800` and `per quarter, x4 = $12,000`. A math symbol the
  gate does not read, any but `+`, `×`, `÷`, `=`, `−`, `|`, `<` and `>`, and
  also `·` and `^`, counts as an operator and as an `=`, so `5 · 3 = 15`,
  `2 + 3 ≈ 5` and `2 + 3 ＝ 5` block; operator symbols outside `\p{Sm}` (`•`,
  `⁎`, `✕`, `✖`, `✱`, `➕`, `➖`, `➗`, `﹡`, `＊`, `／`) and LaTeX operator
  commands such as `\times`, `\cdot` and `\div`
  count as operators before an `=` or calculation only, so `5 • 3 = 16`,
  `5 ✕ 3 = 16`, `5 ➕ 3 = 9`, `5 ＊ 3 = 16`, `10 ／ 2 = 4` and
  `5 \times 3 = 16` block. Text joined to a calculation that may
  belong to it blocks it: a hyphen joined to a word, or a dash after any
  non-word, non-space character or the start of the line, before the first
  amount, as in `AUD-150 + 200 = 50`, `Quarterly-$12,000/4 = $3,000`,
  `Net: – 150 + 200 = 50`, `| – 150 + 200 = 350 |` and
  `Net, – 150 + 200 = 350` (a list marker's `- ` aside), a number and a space
  before a first amount without `$`, as in `1 000 + 1 = 1 001`, and, after
  the result, a space and a digit, a minus and an amount, a spaced `%`, a scale word
  (including `bln`, `mln`, `mill`, `tn` and hyphenated forms) or such a
  symbol, as in `$150 000`, `5-1`, `5 -1`, `$150-$10`, `2 + 3 = 5 %`,
  `$150 k`, `$150 bln`, `$150 million`, `$150-million` and `5^2`. A dash and
  a word after a result are prose, as in `$150—the total` and `$150-ish`,
  and so is a dash after a word and a space, as in `Net — 150 + 200 = 350`.
  Arrows are math symbols, so `FY2025 → FY2026: $500 × 2 = $1,000` blocks,
  and `m` and `b` are scale words, so `5 × 20 = 100 m` and
  `$100 + $50 = $150 b/f` block.
  Write the calculation on a line of its own. A
  date among a sum's operands, as in `1/7/2025 + 2 + 2 = 5`, digits other
  than 0 to 9, such as Arabic-Indic `٥`, and a numeric character beside a
  calculation, such as `²` in `2 + 3 = 5²`, block too; a date alone before
  `=`, bracketed or not, as in `1/7/2026 = 2026`, is prose, and a number with a
  digit or letter beside it, as in `123/4/2025`, is not a date. The scan runs
  in time linear in the line. A mandatory section must have
  content. Exit 0 is a mechanical pass, 1 a contract or arithmetic breach, 2
  a gate that could not run and 3, for human review, a prohibited-conclusion
  screen match or a recorded state-changing action. An `ESCALATE` or
  `HARD_STOP` draft may be the abbreviated record the Output contract allows;
  its other mandatory sections are reported as notes.
- `gate --facts FILE` reads a JSON facts file and asks for review (exit 3),
  never a block, for each dollar amount or percentage in the draft that is
  neither a supplied fact nor the written result of a reperformed
  calculation whose dollar and percentage inputs are facts or earlier
  results, and for each such figure it cannot read. A malformed facts file
  exits 2. The check flags amounts it cannot trace and cannot certify one
  it can; without `--facts` the gate is unchanged. For each amount equal to
  a fact, a note names that fact, a match in value rather than a source; an
  amount equal to 2 or more facts is noted as ambiguous with every name.
- `gate --authorities FILE` reads a JSON list of accepted authorities and asks
  for review (exit 3), never a block, for each section of an Act named in full,
  or subsection, paragraph or subparagraph of one, or ruling id the draft cites
  that the list does not hold, itself or within a listed provision, and for each
  section-like or ruling-like text it cannot read whole. A malformed
  authorities file exits 2; without `--authorities` the gate is unchanged.
  Other citations are not checked, so a pass does not establish that every
  cited authority was checked.

Standard streams now preserve the Python release's failure behaviour: pending
stdout that cannot flush exits 120, `PYTHONUNBUFFERED` fails at the print and
an unwritable diagnostic cannot leave a successful status. Usage messages keep
argparse's ignored-write behaviour.

### Documented divergences

- **Unhandled errors.** Where the Python builder let an exception escape, it
  printed a traceback. The binary prints one `<command>: unexpected error: …`
  line instead, with the same exit code: `verify` still exits 2 and prints its
  `VERIFIER ERROR` line; `build` and `digests` exit 1. For a `guide_version`
  that is an invalid `re.sub` replacement template, the line omits Python's
  ` at position N`, and a malformed `\g<…>` group reference can name another
  exception or reason.
- **Nesting depth.** Python's recursion limit made the deepest readable YAML
  nesting depend on the syntax and the command: 489 to 492 levels in
  measurement. The binary reads up to 490 composed levels and refuses deeper
  documents with the same `is nested too deeply to read` finding. `verify`
  reports a deeper `CITATION.cff` as `cannot parse YAML (maximum recursion
  depth exceeded)`.
- **Lone surrogates.** A double-quoted YAML escape or a JSON `\u` escape for a
  lone UTF-16 surrogate (U+D800 to U+DFFF) is refused when read. Python kept
  the character and failed later, when a generated file was written, except
  where the value never reached an output.
- **Set order.** A `!!set` value quoted in a finding lists its members in
  source order. Python listed them in hash order, which varied between runs.
- **Network classification.** `linkcheck` maps transport failures to the
  nearest Python exception names (`ConnectionRefusedError`,
  `ConnectionResetError`, `timeout`, `SSLError`, `SSLCertVerificationError`,
  `RemoteDisconnected`, otherwise `OSError`). Certificates are checked with the
  platform verifier, and a redirect target is joined with WHATWG URL rules
  before it is checked. Dead, unreachable and manual classifications, the
  destination guard and the exit codes are unchanged.
- **Unparsable links.** `linkcheck` reports a URL whose IPv6 host bracket is
  unclosed, such as `https://[::1/`, as `UNREACHABLE unparsable-url` without
  requesting it, and the run exits 2. Python's `urlsplit` raised outside the
  request's handler, so the whole run stopped with a traceback and exit 1.
- **Malformed paths.** A path through a missing directory and back with `..`
  (POSIX), a UNC path with no share such as `//server`, or a drive that is not
  a letter such as `1:x` (Windows) is still refused, but the refusal can give
  a different reason from Python's.
- **Response size.** `sources` reads at most 64 MiB of a Federal Register
  API response and reports a larger one as unreachable. Python read the whole
  response.
- **Operating-system messages.** File errors are rendered as Python rendered
  them for the common cases (missing file, permission, existing target);
  unusual error codes may be worded differently.

### Checks

- CI runs `cargo fmt --check`, `cargo clippy -- -D warnings`, the test suite on
  Ubuntu and Windows, and line coverage with a 92% floor (92.9% on Ubuntu and
  92.8% on Windows at release). The Python builder was held at 100% branch
  coverage; stable Rust has no branch coverage measure.
- Fuzzing moves from Atheris to cargo-fuzz on a pinned nightly toolchain.
- CodeQL analyses Rust instead of Python. Dependabot updates the Cargo
  dependencies. Snyk tests the Cargo dependencies through a CycloneDX SBOM with
  `snyk sbom test`.
- The link-check and source-currency workflows build the checker in a
  read-only job and run it in the job that may write issues, so that job runs
  no dependency build script.
- `.github/ci/check_gates.py` stays in Python: it is a gate helper shared
  byte for byte with other repositories, run by system Python in CI.
