# w1-languages-fix: address the w1-languages review

Agent kind: codex      Crate: `crates/languages`      Branch: `rm/w1-languages` (already checked out in this worktree; commit on it)

Read `migration/briefs/w1-languages.md` (the original brief), `migration/reports/w1-languages.md` (implementer's report) and `migration/reports/w1-languages.review.md` (the findings). Fix every finding as decided below, keep everything else as is, and keep the style of the existing code.

## Decisions (orchestrator)
1. **Variants and extensions** (finding 1): reject them. A code is valid only if it is language, optional script, optional region (05 §8 "Valid code"); a tag with any variant or a non-empty Unicode/transformed/private-use extension is invalid (`is_valid` false, normalise returns none, never matched). Don't strip them. Add `en-forced`, `en-u-ca-gregory`, `en-x-foo`, `de-1996` to `canonicalization_and_validity`.
2. **Unknown and special codes** (finding 2): reject `und`, `mul`, `zxx`, `mis`, the private-use language range `qaa`–`qtz`, unknown region `ZZ` and private-use regions (`AA`, `QM`–`QZ`, `XA`–`XZ`), and the special scripts `Zzzz`, `Zxxx`, `Zyyy`, `Zinh`, `Zmth`, `Zsye`, `Zsym` and private-use scripts `Qaaa`–`Qabx`. Test each group.
3. Regenerate the parity report afterwards (`cargo test -p lingarr-languages generate_parity_report -- --ignored`) and commit it if it changes. The user accepted the report at Gate 1 (09 decision 17); if the counts move, say by how much in the report's review-fix section.

## Off limits
Same as the original brief. Don't edit `crates/types`, `crates/core`, workspace `Cargo.toml` or `docs/`.

## Done when
- `./ci.sh --quick -p lingarr-languages` passes.
- Append a `## Review fixes` section to `migration/reports/w1-languages.md` listing each finding and how it was fixed; commit as `fix(languages): address w1-languages review`.
