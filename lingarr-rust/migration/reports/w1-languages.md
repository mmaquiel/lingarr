# W1 languages report

## Status

Implemented. The orchestrator approved adding `lingarr-types.workspace = true`,
resolving the earlier contract blocker. The catalog, tests, release size probes
and generated parity report are complete. No off-limits source files were edited
and nothing was pushed.

## Implemented

- `IcuLanguageCatalog` implements `LanguageCatalog`: BCP-47 parsing, case and
  underscore handling, CLDR canonicalisation, ISO overlong and bibliographic
  aliases, English-name-based validity, canonical lowercase normalization,
  standard English names, all four best-match tiers and the five legacy Chinese
  aliases. No likely subtags are added during normalization. Unknown languages,
  scripts and regions, `und`, private use, empty and malformed inputs are rejected.
- Matching uses CLDR parentLocales through `icu_locale::LocaleFallbacker`,
  including `es-AR → es-419 → es`. Legacy Chinese aliases expand only for matching.
  A public `parent_chain` method exposes the same chain for parity inspection.
- Construction is a zero-sized, allocation-free operation. The catalog is
  `Send + Sync`. ICU lookup tables are immutable compiled data shared by the
  process. Their lightweight handles initialize once per thread because ICU's
  default payload handle contains `Rc`; this avoids adding a provider feature or
  dependency. The picker is constructed once in a process-wide `LazyLock` and
  returned as an owned copy.
- Picker: **164 entries**, comprising **112 language-only modern/moderate coverage
  languages** and the **52 specific allow-list codes**, which include all five
  legacy aliases. Entries are valid, de-duplicated case-insensitively, sorted by
  English name and have empty targets.
- Runtime ICU4X has no coverage-level enumeration API. `src/picker.rs` contains a
  small, attributed coverage-code snapshot from
  [CLDR JSON 48.2.1](https://github.com/unicode-org/cldr-json/blob/48.2.1/cldr-json/cldr-core/coverageLevels.json),
  matching ICU4X 2.3's tested CLDR source version. The source and regeneration
  transformation are documented beside it. Names and validity come from ICU4X,
  never from the .NET dump.
- The test-only ignored generator compares **1,228 unique inputs**: all **1,062
  dumped cultures** and their ISO aliases (**1,216 unique codes**), all five legacy
  Chinese aliases, six Q43 bibliographic aliases and the original invalid-code
  example. It writes `w1-languages.parity.md`, listing every difference under its
  kind and calling out all required common subtitle languages.

## Not implemented

No runtime requirements remain outstanding. English-only data generation was not
needed: the measured binary increase is below the brief's threshold.

Four original parent chains have an unknown suffix because the supplied dump
omits their intermediate parent records. The parity report compares their known
parents and explicitly marks the missing remainder rather than inventing it.

## Spec gaps

- ICU **data inheritance** omits default scripts and terminates some script
  locales at `und`. The domain spec and fake explicitly require chains such as
  `zh-Hans-CN → zh-Hans → zh` and `zh-Hant-TW → zh-Hant → zh`. The implementation
  keeps ICU's parentLocales and adds the explicit script/neutral ancestors needed
  by that contract. Explicit cross-language parents (for example `hi-Latn` to
  `en-IN`) are preserved without appending an unrelated language root.
- The newer language-only coverage rule supersedes the original picker tests'
  script-neutral expectations. The tests remain and now verify omission of
  `zh-Hans`, `zh-Hant`, `sr-Cyrl`, with `// parity: Picker <code>` references.
  These codes remain valid for settings and discovery. The picker shrinks from
  393 original entries to 164; all 229 membership differences are listed.
- English names use the unexpanded canonical tag, consistent with the fake:
  `zh-TW` is “Chinese (Taiwan)” and `zh-Hant-TW` is “Chinese (Traditional, Taiwan)”.
  Originally skipped Chinese-name cases now run with parity references.
- Rust's trait takes `&str`, so the original null validation/request tests are
  represented by the empty-input cases. Original throwing name/normalization
  tests are retained using the trait's raw-code/`None` contract and cited in the
  parity report.
- The dump names its .NET `Environment.Version` field `icu`; it is **10.0.7**, not
  the native ICU version. It omits `ks-Aran`, `pa-Aran`, `ur-Aran`, leaving unknown
  suffixes for `ks-Aran-IN`, `pa-Aran-PK`, `ur-Aran-IN`, `ur-Aran-PK`. It also sorts
  records rather than retaining the original culture enumeration order. The
  generator gives names precedence, then chooses the first alias in dump order,
  and documents that reconstruction limit.

## Requested changes

None required to integrate the catalog. If exact parity for the four incomplete
original parent chains is desired, extend a future dump to include recursive
parent records. No ICU4X companion crate, feature change or datagen installation
was added.

The added `lingarr-types` dependency follows the orchestrator's explicit decision.
All dependency versions come from the existing workspace declarations. Cargo.lock
records the resolved ICU4X dependency graph.

## Tests

**PASS** `./ci.sh --quick -p lingarr-languages`: formatting, Clippy across all
package targets with warnings denied, and **12 passing unit tests**. The report
writer is ignored during routine CI because it writes a tracked artifact.

**PASS** `cargo test -p lingarr-languages -- --include-ignored`: **13 tests**,
including the generator. All tests cite 05 §8. Coverage includes every original
`LanguageCodeServiceTests.cs` case, all match tiers, symmetric legacy aliases,
CLDR Latin America and cross-language parents, underscores, invalid inputs,
English names, the complete picker allow-list, sorting, uniqueness, empty targets,
thread sharing, and validity/normalization/all pairwise matching over the entire
18-entry fake table.

**PASS** release probes built and executed. Regenerate parity separately with:

```sh
cargo test -p lingarr-languages generate_parity_report -- --ignored
```

Parity difference counts (inputs may appear in multiple kinds):

| Kind | Inputs |
| --- | ---: |
| Validity | 30 (24 rejected original codes, 6 newly accepted Q43 aliases) |
| Normalized | 31 |
| EnglishName | 107 |
| ParentChain | 190 (includes the 4 explicitly incomplete original chains) |
| Picker | 229 |

All required common subtitle languages remain valid with the expected normalized
codes. Chinese script/alias display names change. Norwegian `nb` has the CLDR
parent `no`; the language-only coverage picker includes `no` and omits `nb`.
Regional Spanish locales acquire the `es-419` parent. Full per-input details are
in the generated parity report.

## Binary size

Measured on **aarch64-apple-darwin**, rustc **1.94.0**, using the existing workspace
release profile (`lto = true`, `codegen-units = 1`, `strip = true`). Commands:

```sh
cargo build --release -p lingarr-languages --example size
cargo build --release -p lingarr-languages --example size_baseline
stat -f '%N %z bytes' target/release/examples/size target/release/examples/size_baseline
```

| Binary | On-disk bytes |
| --- | ---: |
| `size_baseline` — reads/prints runtime input, no catalog or ICU references | 302,736 |
| `size` — calls every trait method plus `new` and `parent_chain` | 3,825,968 |
| Increase | **3,523,232** (~3.52 MB / 3.36 MiB) |

The baseline example is built in the same package and profile, but references
neither `lingarr-languages` nor ICU, so their code/data is not linked into it. The
increase includes catalog code, formatting and output as well as compiled data;
it is an upper bound on the data contribution, below **~5 MB**. There is no need
to generate English-only data on this evidence. Sizes are target-specific.

## Review fixes

- **Finding 1 — variants and extensions:** the shared parser now rejects any
  variant or non-empty extension (Unicode, transformed, private-use or other),
  before canonicalization can change it. Added the required `en-forced`,
  `en-u-ca-gregory`, `en-x-foo` and `de-1996` cases to
  `canonicalization_and_validity`, plus transformed, Unicode-attribute, other
  extension and mixed-case/underscore cases. Rejected codes have no normalized
  code or parent chain, retain the raw English-name fallback, and cannot match
  as either a request or candidate, including an otherwise exact match.
- **Finding 2 — unknown, special and private-use subtags:** explicitly reject
  `und`, `mul`, `zxx`, `mis`, languages `qaa`–`qtz`, regions `ZZ`, `AA`, `QM`–`QZ`
  and `XA`–`XZ` except `XK` (Kosovo), scripts `Zzzz`, `Zxxx`, `Zyyy`, `Zinh`,
  `Zmth`, `Zsye`, `Zsym` and scripts `Qaaa`–`Qabx`. Check both before and after
  canonicalization, including the deprecated `Qaai` alias to `Zinh`. Dedicated
  tests cover every rejected value in the private-use ranges, every listed
  special subtag, case/underscore handling, script-plus-region combinations and
  matching exclusion. Ordinary `qu`, `en-QA` and `en-Latn-US` remain valid.
  Following the orchestrator's
  correction, `XK` is exempt because CLDR uses it for Kosovo. A dedicated test
  verifies validity, normalization, English names, parent availability and
  matching for `sq-XK`, `sr-Cyrl-XK` and `sr-Latn-XK`, including lowercase and
  underscore input.
- **Parity regeneration:** regenerated with
  `cargo test -p lingarr-languages generate_parity_report -- --ignored` (PASS).
  Relative to the Gate 1 report, only `en-US-POSIX` (variant) is newly rejected.
  The three Kosovo locales remain valid. Counts change as follows:

  | Kind | Before | After | Change |
  | --- | ---: | ---: | ---: |
  | Validity | 30 | 31 | +1 |
  | Normalized | 31 | 32 | +1 |
  | EnglishName | 107 | 108 | +1 |
  | ParentChain | 190 | 190 | 0 |
  | Picker | 229 | 229 | 0 |

  `en-US-POSIX` already differed in ParentChain, so that count is unchanged.
  The 1,228-input comparison set, 164-entry picker and required common
  subtitle languages are unchanged.
- **Validation:** PASS `./ci.sh --quick -p lingarr-languages` (formatting,
  Clippy across all package targets with warnings denied, **16 passing unit
  tests**, one ignored parity generator). The explicitly run generator also
  passes. No dependency or off-limits source changes were needed.
