# w3-e2e review: validate the final browser evidence

Agent kind: codex (light). Claude has exhausted its quota; a fresh Codex reviewer is used and recorded in the ledger. Own only `migration/reports/w3-e2e.review.md`.

Read `migration/briefs/review.md`, `w3-e2e.md`, `w3-e2e-continuation.md`, and the final `migration/reports/w3-e2e.md`. Review against specs 01, 03, and the relevant 09 decisions. No application edits or new browser session. No podman, push, or external browsing.

## Review focus
- Check that mandatory original flows 1–5 have evidence and honest outcomes; distinguish inherited Claude observations from Codex continuation checks. A button being present does not prove its action passed.
- Inspect the referenced screenshots where they substantiate a result; verify every claimed screenshot exists and no disposable credentials have been committed.
- Verify each Broken use cases entry against the cited spec and targeted source if needed. Separate real violations, unconfirmed intermittent observations, and discretionary cosmetic improvements. Do not infer a UI violation solely from an API omission rule.
- Make gaps explicit: optional additional cases may remain Not tested with reasons, but mandatory main-flow failures or missing evidence need a finding. Note any important residual uncertainty for the user smoke gate.
- Confirm the diff is report/screenshots only relative to rust-migration; configuration notes and briefs are orchestrator-owned. Do not rerun the full CI for report-only changes: the orchestrator has run all native/WASM gates and contract replay on the application revision. State this attribution in the CI field.

Use the review output format from `review.md`, and commit the review. Return actionable findings only with severity, exact report/source location, spec reference, and scenario. Stop after the committed report.
