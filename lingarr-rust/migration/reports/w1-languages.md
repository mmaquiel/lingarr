# W1 languages report

## Status

Blocked before implementation: the permitted dependencies do not expose the types
needed to implement `LanguageCatalog`. This is a dependency/contract decision for
the orchestrator. No off-limits files were changed and no dependencies were added.

The brief says: “If you need an ICU4X feature flag or a companion crate (e.g.
`icu_provider`), ask in the report with the reason instead of adding it; if it
blocks you, stop and say so in the report.” The missing companion crate is
`lingarr-types`, which is absent from the brief's dependency allow-list.

## Implemented

- Read 05 §8, decision 4, Q43, the core contract/fake, the .NET service and every
  original service test, and the culture dump and its generation source.
- Confirmed the contract accessibility problem with an isolated compiler probe
  outside the worktree (Rust 1.94.0).
- Inventoried the parity input and recorded pending coverage in
  `w1-languages.parity.md`.

No runtime implementation is claimed. `crates/languages` remains its original stub.

## Not implemented

- `IcuLanguageCatalog`, canonicalisation, validation, names, parent chains,
  matching and the cached picker.
- Ported .NET tests, additional spec tests and agreement tests against the fake.
- Parity generator and actual comparisons.
- Size examples and linked ICU4X binary-size measurements.

These remain pending the contract/dependency change below. Passing CI on an empty
crate does not meet the implementation acceptance criteria.

## Spec gaps

`crates/core/src/languages.rs` privately imports both
`lingarr_types::translate::LanguageInfo` and `lingarr_types::enums::MatchTier`.
They are not re-exported elsewhere in core. The trait requires
`fn supported_languages(&self) -> Vec<LanguageInfo>`; an external implementation
must be able to name that exact type. A transitive Cargo dependency is not
available as a direct import. A local replacement struct cannot implement this
signature.

The brief's read-first description implies the language contract exposes these
types, while the merged core implementation does not. Editing core is explicitly
off limits, and adding `lingarr-types` would exceed the dependency allow-list.

## Requested changes

Choose either resolution; the first keeps this task's existing dependency list:

1. Have the core owner change the two private imports in
   `crates/core/src/languages.rs` to public re-exports:

   ```rust
   pub use lingarr_types::enums::MatchTier;
   pub use lingarr_types::translate::LanguageInfo;
   ```

2. Alternatively, permit `lingarr-types.workspace = true` in
   `crates/languages/Cargo.toml`, so the implementation and tests can import both
   types directly. The workspace already declares this dependency; no version
   addition is needed.

No ICU4X feature flag or ICU4X companion dependency is requested at this stage.
The published `icu_locale` 2.3.0 and `icu_experimental` 0.6.0 source manifests
were inspected; both enable compiled data by default. Further API requirements
have not been validated by an implementation.

## Tests

`./ci.sh --quick -p lingarr-languages`: **PASS** for formatting, Clippy and tests.
The existing stub runs **0 unit tests and 0 doc tests**.

The isolated contract probe intentionally fails with two `E0603` errors:

```text
error[E0603]: struct `LanguageInfo` is private
error[E0603]: enum `MatchTier` is private
```

Reproduce without changing the workspace (run from the project root):

```sh
probe_dir=$(mktemp -d /tmp/w1-languages-contract.XXXXXX)
mkdir "$probe_dir/src"
cat > "$probe_dir/Cargo.toml" <<EOF
[package]
name = "w1-languages-contract-probe"
version = "0.0.0"
edition = "2024"

[dependencies]
lingarr-core = { path = "$PWD/crates/core" }
EOF
cat > "$probe_dir/src/lib.rs" <<'EOF'
use lingarr_core::languages::{LanguageInfo, MatchTier};
pub fn probe(_: LanguageInfo, _: MatchTier) {}
EOF
cargo check --manifest-path "$probe_dir/Cargo.toml"
```

## Binary size

Not measured. No `size` example or ICU4X implementation exists yet, so no valid
with/without comparison or conclusion about the ~5 MB threshold is possible.
English-only data generation is not requested without those measurements.
