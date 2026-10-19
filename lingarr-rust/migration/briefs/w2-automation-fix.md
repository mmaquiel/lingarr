# w2-automation-fix: address the w2-automation review

Agent kind: codex (light)      Crate: `crates/translation`      Branch: `rm/w2-automation` (checked out in this worktree, updated with `rust-migration`; commit on it)

Stay in the project root (don't `cd`; one command per call). Read `migration/briefs/w2-automation.md`, `migration/reports/w2-automation.md` and `migration/reports/w2-automation.review.md`. Fix every finding as decided below and keep the style of the existing code.

## Decisions (orchestrator)
1. **`reconcile` stops at the first failure** (blocking): register/remove each recurring job independently; collect failures, log each with the job name and the reason (never abort startup for a bad cron), and return a summary (`Vec` of failures or a count) instead of the first error. Test a bad `movie_schedule` with the others still registered.
2. **`recurring_settings_changed`** (should-fix): same isolation per group and per sync kind. Test.
3. **`unwrap()` on constants** (nit): `expect("<what>")` with a clear message.
4. **Untagged-output guard in the processor** (nit): remove it; follow 05 §5 exactly. Drop its tests and say so in the report.
5. **Sonarr episodes with id ≤ 0** (nit): skip those episodes (log), process the rest; 400 only per 02 §Webhooks (missing/bad series, or no valid episodes). Test `[{id:5},{id:0}]`.

## Done when
- `./ci.sh --quick -p lingarr-translation` passes with Postgres exercised.
- Append a `## Review fixes` section to `migration/reports/w2-automation.md`; commit as `fix(translation): address w2-automation review`.
