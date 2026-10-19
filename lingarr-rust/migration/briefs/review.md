# Review brief

You are reviewing one task of the Lingarr Rust migration. Your working directory is the project root (`lingarr-rust/`) inside the task's worktree. **Do not edit any source file.** Your only output is the review report. Stay in the project root (don't `cd` into a crate): the permission rules are relative to it, so edits and `./ci.sh` are denied elsewhere. Run one command per call (no `cd … &&` or `a && b` chains): the permission rules match single commands.

## Inputs
- Task id: given in the prompt (`<task-id>`).
- The task brief: `migration/briefs/<task-id>.md`.
- The implementer's report: `migration/reports/<task-id>.md`.
- The spec sections the brief lists under "Read first" (in `docs/specs/`).
- The original implementation, for behavioural reference: `../Lingarr.Server`, `../Lingarr.Core`, `../Lingarr.Client` (read-only).
- The diff: `git diff rust-migration...HEAD`.

## What to check
1. Every id under "Implement" and every quirk under "Quirks" is implemented as the brief and the 09 decision log say (PRESERVE vs FIX), and has a test citing it (`UC: <id>` or `Q<n>`).
2. Behaviour matches the spec; where the spec is silent, it matches the original code.
3. Frozen interfaces (`crates/types`, `crates/core`, workspace `Cargo.toml`) were not changed unless the brief allows it.
4. No new dependencies beyond `DEPENDENCIES.md`.
5. Error handling: no `unwrap()`/`expect()` on fallible I/O or user input outside tests; errors carry useful messages.
6. Obvious correctness bugs, races, security problems (auth, path handling, secrets in logs).

Run `./ci.sh` if it exists (it may take a while); report whether it passes.

## Output
Write `migration/reports/<task-id>.review.md`:

```
# <task-id> review
Verdict: approve | changes-required
CI: pass | fail (<summary>)
## Findings
- [blocking|should-fix|nit] <file>:<line> — <problem>. Spec: <ref>. Failure scenario: <inputs → wrong result>.
```

Only list findings that need action. No praise, no summaries of what the code does. Then stop.
