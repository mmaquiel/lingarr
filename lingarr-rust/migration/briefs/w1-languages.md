# w1-languages: `LanguageCatalog` on ICU4X + parity report

Agent kind: codex      Crate you own: `crates/languages` (package `lingarr-languages`)      Base branch: rust-migration

Your working directory is the project root `lingarr-rust/` of your own git worktree. Commit on your branch (`rm/w1-languages`) with conventional-commit messages. Don't push.

## Read first
- `docs/specs/05-domain-logic.md` §8 (whole, incl. "Implementation with ICU4X")
- `docs/specs/09-quirks-and-open-decisions.md` decision 4 and Q43
- `crates/core` (merged): `languages` (the `LanguageCatalog` trait, `LanguageMatch`, tiers, `LanguageInfo`, and `FakeLanguageCatalog` whose behaviour your implementation should agree with on its small table)
- `migration/data/dotnet-cultures.json`: the .NET culture dump (`{icu, cultures: [{name, englishName, twoLetter, threeLetter, parent, isNeutral}]}`, 1062 entries) and `migration/data/dotnet-cultures.dump.cs` (how it was made)
- Reference: `../Lingarr.Server/Services/LanguageCodeService.cs` (or wherever `GetBestMatch`/`IsValid` live), `../Lingarr.Server.Tests/Services/LanguageCodeServiceTests.cs`

## Implement
1. `IcuLanguageCatalog` implementing `lingarr_core::languages::LanguageCatalog` exactly per 05 §8 "Implementation with ICU4X": parsing (`_` → `-`), CLDR canonicalisation incl. ISO 639-2/B aliases (Q43), validity (language, script and region must have English display names; `und`/private use invalid), normalised code (lower-cased canonical tag, no likely-subtag expansion), legacy Chinese aliases, English display name in "Language (Script, Region)" form, parent chain via the `icu_locale` fallbacker, best-match tiers, and the picker list (modern/moderate coverage languages + the 05 §8 allow-list + legacy aliases; de-duplicated; sorted by English name).
2. Construction is cheap and `Send + Sync`; build lookup tables once (e.g. `std::sync::LazyLock`).
3. **Data size check**: build `cargo build --release -p lingarr-languages --example size` (a tiny example that calls every method) and record the binary size with and without the crate in the report. If the ICU4X compiled data adds more than ~5 MB, say so in the report with numbers (the orchestrator decides about generating English-only data; don't add `icu4x-datagen` yourself).
4. **Parity report** `migration/reports/w1-languages.parity.md`: for every culture in the dump (plus its `twoLetter`/`threeLetter` codes), compare with your implementation: validity, normalised code, English name, parent chain. Generate it with a test-only tool (an `#[ignore]` test or an example that writes the file, documented at the top of the report). Group differences by kind with counts, list every case under each kind, and call out the ones that affect real users (common subtitle languages: en, es, es-419, pt, pt-BR, fr, de, it, nl, ja, zh-Hans/zh-Hant/zh-TW/zh-CN, ko, ru, ar, pl, tr, sv, da, no/nb, fi, he, hi, cs, el, hu, ro).

Dependencies (workspace versions only): `lingarr-core`, `icu_locale`, `icu_experimental`, `tracing`; dev: `serde`, `serde_json` (to read the dump). If you need an ICU4X feature flag or a companion crate (e.g. `icu_provider`), ask in the report with the reason instead of adding it; if it blocks you, stop and say so in the report.

## Quirks
- Q43: `ger`, `fre`, `dut`, `chi`, `cze`, `gre` are valid and normalise to `de`, `fr`, `nl`, `zh`, `cs`, `el`.

## Tests required
- Port every case of `LanguageCodeServiceTests.cs`. Where an expectation changes, keep the test, update the value and cite the parity-report line (`// parity: <kind> <code>`).
- Each tier of best match, the legacy aliases (`zh-TW` vs `zh-Hant-TW` → `AliasEquivalent`), `es-AR` → `es-419` → `es` chain, `_` input, invalid inputs (`und`, `x-foo`, `zz`, empty), English names for `pt-BR`, `zh-Hant-TW`, `es-419`, picker list contains every allow-list entry exactly once and is sorted.
- Agreement with `FakeLanguageCatalog` on its table (validity, normalised code, best-match tier).
- Each test cites its spec (`// 05 §8`).

## Off limits
- Don't edit: workspace `Cargo.toml`, `crates/types`, `crates/core`, other crates, `docs/`, other `migration/` files (except your report and parity report).
- Don't run podman.

## Done when
- `./ci.sh --quick -p lingarr-languages` passes.
- Report `migration/reports/w1-languages.md` (Status / Implemented / Not implemented / Spec gaps / Requested changes / Tests / Binary size) and the parity report, committed.
