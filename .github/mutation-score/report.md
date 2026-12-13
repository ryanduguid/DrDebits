# Mutation score (guide builder)

Measured locally on 2026-12-13 UTC at [8250e3439b7b36bc92043b5d084416e8735d8134](https://github.com/ryanduguid/DrDebits/commit/8250e3439b7b36bc92043b5d084416e8735d8134) · [tools/drdebits_build/src/builder.rs](https://github.com/ryanduguid/DrDebits/blob/8250e3439b7b36bc92043b5d084416e8735d8134/tools/drdebits_build/src/builder.rs).

**40.0%** from 54 caught, 78 missed and 3 timed out. Excluded for compilation errors in the mutated source · 27.

Selected tests passed in both the clean run and the baseline · 3.

| Mutation | Outcome |
| --- | --- |
| `src/builder.rs:19:5: replace sha256_hex -> String with String::new()` | MissedMutant |
| `src/builder.rs:19:5: replace sha256_hex -> String with "xyzzy".into()` | MissedMutant |
| `src/builder.rs:26:5: replace format_named -> String with String::new()` | MissedMutant |
| `src/builder.rs:26:5: replace format_named -> String with "xyzzy".into()` | MissedMutant |
| `src/builder.rs:30:75: replace + with - in format_named` | MissedMutant |
| `src/builder.rs:30:75: replace + with * in format_named` | MissedMutant |
| `src/builder.rs:31:31: replace + with - in format_named` | MissedMutant |
| `src/builder.rs:31:31: replace + with * in format_named` | MissedMutant |
| `src/builder.rs:34:31: replace == with != in format_named` | MissedMutant |
| `src/builder.rs:38:28: replace + with - in format_named` | MissedMutant |
| `src/builder.rs:38:28: replace + with * in format_named` | MissedMutant |
| `src/builder.rs:47:5: replace render_frontmatter -> String with String::new()` | MissedMutant |
| `src/builder.rs:47:5: replace render_frontmatter -> String with "xyzzy".into()` | MissedMutant |
| `src/builder.rs:50:22: replace + with - in render_frontmatter` | Unviable |
| `src/builder.rs:50:22: replace + with * in render_frontmatter` | Unviable |
| `src/builder.rs:54:5: replace render_table -> String with String::new()` | MissedMutant |
| `src/builder.rs:54:5: replace render_table -> String with "xyzzy".into()` | MissedMutant |
| `src/builder.rs:60:20: replace + with - in render_table` | Unviable |
| `src/builder.rs:60:20: replace + with * in render_table` | Unviable |
| `src/builder.rs:79:5: replace stamp_matches -> Vec<(usize, usize)> with vec![]` | CaughtMutant |
| `src/builder.rs:79:5: replace stamp_matches -> Vec<(usize, usize)> with vec![(0, 0)]` | CaughtMutant |
| `src/builder.rs:79:5: replace stamp_matches -> Vec<(usize, usize)> with vec![(0, 1)]` | CaughtMutant |
| `src/builder.rs:79:5: replace stamp_matches -> Vec<(usize, usize)> with vec![(1, 0)]` | CaughtMutant |
| `src/builder.rs:79:5: replace stamp_matches -> Vec<(usize, usize)> with vec![(1, 1)]` | CaughtMutant |
| `src/builder.rs:98:5: replace find_root -> Result<PyPath, Fail> with Ok(Default::default())` | Unviable |
| `src/builder.rs:100:52: replace && with \|\| in find_root` | MissedMutant |
| `src/builder.rs:128:9: replace Sources::meta -> &str with ""` | MissedMutant |
| `src/builder.rs:128:9: replace Sources::meta -> &str with "xyzzy"` | MissedMutant |
| `src/builder.rs:134:5: replace markdown_names -> Vec<String> with vec![]` | MissedMutant |
| `src/builder.rs:134:5: replace markdown_names -> Vec<String> with vec![String::new()]` | MissedMutant |
| `src/builder.rs:134:5: replace markdown_names -> Vec<String> with vec!["xyzzy".into()]` | MissedMutant |
| `src/builder.rs:152:5: replace is_markdown_suffix -> bool with true` | MissedMutant |
| `src/builder.rs:152:5: replace is_markdown_suffix -> bool with false` | MissedMutant |
| `src/builder.rs:157:5: replace is_markdown_suffix -> bool with true` | MissedMutant |
| `src/builder.rs:157:5: replace is_markdown_suffix -> bool with false` | MissedMutant |
| `src/builder.rs:157:10: replace == with != in is_markdown_suffix` | MissedMutant |
| `src/builder.rs:164:5: replace read_text -> Result<String, Fail> with Ok(String::new())` | MissedMutant |
| `src/builder.rs:164:5: replace read_text -> Result<String, Fail> with Ok("xyzzy".into())` | MissedMutant |
| `src/builder.rs:173:5: replace read_text_or_reason -> Result<String, String> with Ok(String::new())` | MissedMutant |
| `src/builder.rs:173:5: replace read_text_or_reason -> Result<String, String> with Ok("xyzzy".into())` | MissedMutant |
| `src/builder.rs:177:5: replace read_bytes -> Result<Vec<u8>, Fail> with Ok(vec![])` | MissedMutant |
| `src/builder.rs:177:5: replace read_bytes -> Result<Vec<u8>, Fail> with Ok(vec![0])` | MissedMutant |
| `src/builder.rs:177:5: replace read_bytes -> Result<Vec<u8>, Fail> with Ok(vec![1])` | MissedMutant |
| `src/builder.rs:189:9: replace LoadScope::enter -> Self with Default::default()` | Unviable |
| `src/builder.rs:194:9: replace LoadScope::take -> Vec<(PathBuf, crate::gate::FileId)> with vec![]` | MissedMutant |
| `src/builder.rs:194:9: replace LoadScope::take -> Vec<(PathBuf, crate::gate::FileId)> with vec![(Default::default(), Default::default())]` | Unviable |
| `src/builder.rs:200:9: replace <impl Drop for LoadScope>::drop with ()` | MissedMutant |
| `src/builder.rs:209:5: replace read_bytes_recording -> Result<Vec<u8>, std::io::Error> with Ok(vec![])` | MissedMutant |
| `src/builder.rs:209:5: replace read_bytes_recording -> Result<Vec<u8>, std::io::Error> with Ok(vec![0])` | MissedMutant |
| `src/builder.rs:209:5: replace read_bytes_recording -> Result<Vec<u8>, std::io::Error> with Ok(vec![1])` | MissedMutant |
| `src/builder.rs:222:5: replace load_sources -> Result<Sources, Fail> with Ok(Default::default())` | Unviable |
| `src/builder.rs:258:5: replace build_changelog_section -> String with String::new()` | MissedMutant |
| `src/builder.rs:258:5: replace build_changelog_section -> String with "xyzzy".into()` | MissedMutant |
| `src/builder.rs:268:37: replace + with - in build_changelog_section` | Unviable |
| `src/builder.rs:268:37: replace + with * in build_changelog_section` | Unviable |
| `src/builder.rs:272:5: replace build_guide -> String with String::new()` | MissedMutant |
| `src/builder.rs:272:5: replace build_guide -> String with "xyzzy".into()` | MissedMutant |
| `src/builder.rs:275:28: replace != with == in build_guide` | MissedMutant |
| `src/builder.rs:306:5: replace render_checked_date -> String with String::new()` | MissedMutant |
| `src/builder.rs:306:5: replace render_checked_date -> String with "xyzzy".into()` | MissedMutant |
| `src/builder.rs:312:5: replace build_catalogue_md -> String with String::new()` | MissedMutant |
| `src/builder.rs:312:5: replace build_catalogue_md -> String with "xyzzy".into()` | MissedMutant |
| `src/builder.rs:330:52: replace - with + in build_catalogue_md` | MissedMutant |
| `src/builder.rs:330:52: replace - with / in build_catalogue_md` | MissedMutant |
| `src/builder.rs:334:9: replace + with - in build_catalogue_md` | Unviable |
| `src/builder.rs:334:9: replace + with * in build_catalogue_md` | Unviable |
| `src/builder.rs:342:5: replace build_behaviour_md -> String with String::new()` | MissedMutant |
| `src/builder.rs:342:5: replace build_behaviour_md -> String with "xyzzy".into()` | MissedMutant |
| `src/builder.rs:362:9: replace + with - in build_behaviour_md` | Unviable |
| `src/builder.rs:362:9: replace + with * in build_behaviour_md` | Unviable |
| `src/builder.rs:376:5: replace build_apes_md -> String with String::new()` | MissedMutant |
| `src/builder.rs:376:5: replace build_apes_md -> String with "xyzzy".into()` | MissedMutant |
| `src/builder.rs:395:39: replace + with - in build_apes_md` | Unviable |
| `src/builder.rs:395:39: replace + with * in build_apes_md` | Unviable |
| `src/builder.rs:395:17: replace + with - in build_apes_md` | Unviable |
| `src/builder.rs:395:17: replace + with * in build_apes_md` | Unviable |
| `src/builder.rs:395:12: replace + with - in build_apes_md` | Unviable |
| `src/builder.rs:395:12: replace + with * in build_apes_md` | Unviable |
| `src/builder.rs:412:5: replace sectioned_tables -> String with String::new()` | MissedMutant |
| `src/builder.rs:412:5: replace sectioned_tables -> String with "xyzzy".into()` | MissedMutant |
| `src/builder.rs:416:42: replace == with != in sectioned_tables` | MissedMutant |
| `src/builder.rs:425:44: replace + with - in sectioned_tables` | Unviable |
| `src/builder.rs:425:44: replace + with * in sectioned_tables` | Unviable |
| `src/builder.rs:429:5: replace build_vendor_assurance_md -> String with String::new()` | MissedMutant |
| `src/builder.rs:429:5: replace build_vendor_assurance_md -> String with "xyzzy".into()` | MissedMutant |
| `src/builder.rs:445:5: replace build_concordance_md -> String with String::new()` | MissedMutant |
| `src/builder.rs:445:5: replace build_concordance_md -> String with "xyzzy".into()` | MissedMutant |
| `src/builder.rs:481:5: replace render_generated -> Vec<(String, String)> with vec![]` | MissedMutant |
| `src/builder.rs:481:5: replace render_generated -> Vec<(String, String)> with vec![(String::new(), String::new())]` | MissedMutant |
| `src/builder.rs:481:5: replace render_generated -> Vec<(String, String)> with vec![(String::new(), "xyzzy".into())]` | MissedMutant |
| `src/builder.rs:481:5: replace render_generated -> Vec<(String, String)> with vec![("xyzzy".into(), String::new())]` | MissedMutant |
| `src/builder.rs:481:5: replace render_generated -> Vec<(String, String)> with vec![("xyzzy".into(), "xyzzy".into())]` | MissedMutant |
| `src/builder.rs:492:5: replace build_sha256sums -> Result<String, Fail> with Ok(String::new())` | MissedMutant |
| `src/builder.rs:492:5: replace build_sha256sums -> Result<String, Fail> with Ok("xyzzy".into())` | MissedMutant |
| `src/builder.rs:494:61: replace == with != in build_sha256sums` | MissedMutant |
| `src/builder.rs:500:25: replace + with - in build_sha256sums` | Unviable |
| `src/builder.rs:500:25: replace + with * in build_sha256sums` | Unviable |
| `src/builder.rs:507:5: replace build_digests -> Vec<(&'static str, String)> with vec![]` | MissedMutant |
| `src/builder.rs:507:5: replace build_digests -> Vec<(&'static str, String)> with vec![("", String::new())]` | MissedMutant |
| `src/builder.rs:507:5: replace build_digests -> Vec<(&'static str, String)> with vec![("", "xyzzy".into())]` | MissedMutant |
| `src/builder.rs:507:5: replace build_digests -> Vec<(&'static str, String)> with vec![("xyzzy", String::new())]` | MissedMutant |
| `src/builder.rs:507:5: replace build_digests -> Vec<(&'static str, String)> with vec![("xyzzy", "xyzzy".into())]` | MissedMutant |
| `src/builder.rs:515:5: replace stamp_version -> Result<String, Fail> with Ok(String::new())` | CaughtMutant |
| `src/builder.rs:515:5: replace stamp_version -> Result<String, Fail> with Ok("xyzzy".into())` | CaughtMutant |
| `src/builder.rs:539:5: replace parse_template -> Result<Vec<Piece>, Fail> with Ok(vec![])` | CaughtMutant |
| `src/builder.rs:539:5: replace parse_template -> Result<Vec<Piece>, Fail> with Ok(vec![Default::default()])` | Unviable |
| `src/builder.rs:544:13: replace < with == in parse_template` | CaughtMutant |
| `src/builder.rs:544:13: replace < with > in parse_template` | CaughtMutant |
| `src/builder.rs:544:13: replace < with <= in parse_template` | CaughtMutant |
| `src/builder.rs:546:14: replace != with == in parse_template` | CaughtMutant |
| `src/builder.rs:548:15: replace += with -= in parse_template` | CaughtMutant |
| `src/builder.rs:548:15: replace += with *= in parse_template` | Timeout |
| `src/builder.rs:551:39: replace + with - in parse_template` | CaughtMutant |
| `src/builder.rs:551:39: replace + with * in parse_template` | CaughtMutant |
| `src/builder.rs:554:11: replace += with -= in parse_template` | CaughtMutant |
| `src/builder.rs:554:11: replace += with *= in parse_template` | CaughtMutant |
| `src/builder.rs:556:13: delete match arm 'g' in parse_template` | CaughtMutant |
| `src/builder.rs:577:13: delete match arm '0' in parse_template` | CaughtMutant |
| `src/builder.rs:591:13: delete match arm '1'..= '9' in parse_template` | CaughtMutant |
| `src/builder.rs:617:13: delete match arm 'a' in parse_template` | CaughtMutant |
| `src/builder.rs:618:13: delete match arm 'b' in parse_template` | CaughtMutant |
| `src/builder.rs:619:13: delete match arm 'f' in parse_template` | CaughtMutant |
| `src/builder.rs:620:13: delete match arm 'n' in parse_template` | CaughtMutant |
| `src/builder.rs:621:13: delete match arm 'r' in parse_template` | CaughtMutant |
| `src/builder.rs:622:13: delete match arm 't' in parse_template` | CaughtMutant |
| `src/builder.rs:623:13: delete match arm 'v' in parse_template` | CaughtMutant |
| `src/builder.rs:624:13: delete match arm '\\' in parse_template` | CaughtMutant |
| `src/builder.rs:625:18: replace match guard next.is_ascii_alphabetic() with true in parse_template` | CaughtMutant |
| `src/builder.rs:625:18: replace match guard next.is_ascii_alphabetic() with false in parse_template` | CaughtMutant |
| `src/builder.rs:557:33: replace != with == in parse_template` | CaughtMutant |
| `src/builder.rs:562:38: replace == with != in parse_template` | CaughtMutant |
| `src/builder.rs:564:44: replace + with - in parse_template` | CaughtMutant |
| `src/builder.rs:564:44: replace + with * in parse_template` | CaughtMutant |
| `src/builder.rs:564:51: replace + with - in parse_template` | CaughtMutant |
| `src/builder.rs:564:51: replace + with * in parse_template` | CaughtMutant |
| `src/builder.rs:565:19: replace += with -= in parse_template` | Timeout |
| `src/builder.rs:565:19: replace += with *= in parse_template` | MissedMutant |
| `src/builder.rs:565:28: replace + with - in parse_template` | CaughtMutant |
| `src/builder.rs:565:28: replace + with * in parse_template` | CaughtMutant |
| `src/builder.rs:567:21: replace \|\| with && in parse_template` | CaughtMutant |
| `src/builder.rs:566:25: replace == with != in parse_template` | CaughtMutant |
| `src/builder.rs:569:25: replace && with \|\| in parse_template` | CaughtMutant |
| `src/builder.rs:568:25: replace && with \|\| in parse_template` | CaughtMutant |
| `src/builder.rs:568:28: delete ! in parse_template` | CaughtMutant |
| `src/builder.rs:581:36: replace match guard ('0'..='7').contains(d) with true in parse_template` | CaughtMutant |
| `src/builder.rs:581:36: replace match guard ('0'..='7').contains(d) with false in parse_template` | CaughtMutant |
| `src/builder.rs:583:31: replace += with -= in parse_template` | Timeout |
| `src/builder.rs:583:31: replace += with *= in parse_template` | CaughtMutant |
| `src/builder.rs:588:76: replace & with \| in parse_template` | CaughtMutant |
| `src/builder.rs:588:76: replace & with ^ in parse_template` | CaughtMutant |
| `src/builder.rs:595:23: replace += with -= in parse_template` | CaughtMutant |
| `src/builder.rs:595:23: replace += with *= in parse_template` | CaughtMutant |
| `src/builder.rs:598:25: replace && with \|\| in parse_template` | Unviable |
| `src/builder.rs:597:25: replace && with \|\| in parse_template` | Unviable |
| `src/builder.rs:601:27: replace += with -= in parse_template` | CaughtMutant |
| `src/builder.rs:601:27: replace += with *= in parse_template` | CaughtMutant |
| `src/builder.rs:603:33: replace > with == in parse_template` | CaughtMutant |
| `src/builder.rs:603:33: replace > with < in parse_template` | CaughtMutant |
| `src/builder.rs:603:33: replace > with >= in parse_template` | MissedMutant |
| `src/builder.rs:638:5: replace write_outputs -> Result<Vec<String>, Fail> with Ok(vec![])` | MissedMutant |
| `src/builder.rs:638:5: replace write_outputs -> Result<Vec<String>, Fail> with Ok(vec![String::new()])` | MissedMutant |
| `src/builder.rs:638:5: replace write_outputs -> Result<Vec<String>, Fail> with Ok(vec!["xyzzy".into()])` | MissedMutant |

Rust mutation score v1 uses 100 × caught / (caught + missed + timed out), rounded down to one decimal place. No viable mutants gives N/A. Only the named production file is in scope. No extra exclusions.

## Reproduce the measurement

Use a disposable checkout of the measured commit on Linux x86-64 with Rust 1.100.1 and cargo-mutants 27.1.0. The run used default features and offline dependencies. The command temporarily changes the selected source file.

~~~sh
export CARGO_PROFILE_TEST_DEBUG=0 CARGO_TERM_COLOR=never RUST_TEST_THREADS=1 CARGO_PROFILE_TEST_OPT_LEVEL=0
cd tools/drdebits_build
cargo test --locked -p drdebits-build --test=build stamp_version
cargo mutants --no-config --no-shuffle --package drdebits-build --file src/builder.rs --cargo-arg=--locked --cargo-arg=--test=build --cargo-test-arg=stamp_version --in-place --timeout 90
~~~

## Updates

This is the last verified result for the scope above. To refresh it, run the manual mutation workflow on the default branch, check the evidence and submit the report and badge together for review. A failed run leaves the last verified result in place.
