# Translated Context + Sequential Translation — Design

**Date:** 2026-06-13
**Status:** Approved (pending spec review)

## Problem

When translating subtitles line-by-line through an AI service (OpenAI-compatible and
other LLM providers), the model receives the source-language lines *before* and *after*
the target line (`{contextBefore}` / `{contextAfter}`), but it has no view of what it has
**already translated**. This causes two failure modes observed in practice:

- Repeating a beat of information already rendered in a previous translated line.
- Dropping information from the current line because the model "re-uses" a prior line's content.

Example (reverse display order):

| line | source_line | result_line |
|------|-------------|-------------|
| 216 | `<i>How she becomes grumpy when she's hungry,</i>` | `<i>Cómo se vuelve gruñona cuando tiene hambre,</i>` |
| 215 | `likes and dislikes every chance he got.` | `aprovechaba cualquier oportunidad para hablar de lo que le gustaba y disgustaba a Fern.` |
| 214 | `Heiter would talk about Fern's` | `Heiter hablaba de los gustos y disgustos de Fern` |

Line 215's translation repeats line 214's "likes and dislikes" and omits "every chance he got."

## Goal

Give the AI a **translated context**: the previously translated lines (target language)
preceding the current line, exposed as a new prompt placeholder `{translatedBefore}`,
analogous to `{contextBefore}` / `{contextAfter}`. The number of translated lines to
include is user-configurable.

## Key constraint discovered

Providing translated context requires the *preceding* lines to already be translated when
a given line is processed. The codebase had recently gained a concurrent dispatch/drain
architecture (`max_concurrent_requests`) that fires line requests in parallel and out of
order — fundamentally incompatible with translated context.

**Decision:** Remove the concurrency feature entirely and return to strictly sequential,
in-order translation. This was added in a clean, contiguous cluster of 12 commits
(`18d08b8` → `850a56f`); `SubtitleTranslationService.cs` was touched by nothing else since,
so the pre-concurrency commit `4f6033c` is the exact sequential baseline to restore.

With sequential in-order translation, at subtitle index N every prior subtitle already has
`TranslatedLines` populated (freshly translated, resumed/persisted from a prior run, or
filled from the duplicate-timestamp cache). The translated context is therefore trivially
available with no new ordering machinery.

## Decisions (confirmed)

| Topic | Decision |
|-------|----------|
| Ordering | Force strictly sequential; remove concurrency entirely. |
| Service scope | All AI services (they share `ApplyContextIfEnabled`). |
| Context source | Whatever is translated so far — naturally includes resumed/persisted lines. |
| Batch mode | Individual (non-batch) only; batch path untouched. |
| Concurrency removal scope | Remove everything: code, setting key, frontend control + type, plus a migration deleting the persisted setting row. |
| Placeholder name | `{translatedBefore}` |
| Setting key | `ai_translated_before` (frontend const `AI_TRANSLATED_BEFORE`) |
| Default count | `2` |

`MAX_CONCURRENT_JOBS` (Hangfire job concurrency, in `ServiceCollectionExtensions.cs`) is a
separate, unrelated setting and is **not** touched.

---

## Part 1 — Remove the "max concurrent requests" feature

Restore the `4f6033c` sequential baseline and remove the surrounding wiring.

### `Lingarr.Server/Services/SubtitleTranslationService.cs`
- Remove `SemaphoreSlim _semaphore`, the `maxConcurrentRequests` constructor parameter,
  the `IDisposable` implementation, and `ConcurrentDictionary` usage (revert to plain
  `Dictionary` / `HashSet`).
- Replace the dispatch/drain phases in `TranslateSubtitles` with the ordered sequential
  loop from the baseline.
- Replace `DispatchBatchChunkTask` + concurrent chunk dispatch in `TranslateSubtitlesBatch`
  with the sequential per-chunk loop from the baseline. `DispatchSubtitleTask` and
  `DispatchBatchChunkTask` helpers are removed.

### `Lingarr.Server/Jobs/TranslationJob.cs`
- Remove `SettingKeys.Translation.MaxConcurrentRequests` from the settings fetch.
- Remove the `maxConcurrentRequests` parse block.
- Construct `SubtitleTranslationService` without the concurrency argument; drop the
  `using var` disposal (back to a plain local).

### `Lingarr.Core/Configuration/SettingKeys.cs`
- Remove `public const string MaxConcurrentRequests = "max_concurrent_requests";`

### `Lingarr.Client/src/ts/setting.ts`
- Remove the `MAX_CONCURRENT_REQUESTS: 'max_concurrent_requests'` const.
- Remove the `max_concurrent_requests: string` type field.

### `Lingarr.Client/src/components/features/settings/TranslationSettings.vue`
- Remove the max-concurrent-requests `InputComponent`, its `computed`, and its entry in the
  `isValid` reactive object.

### Migration
- Add `M0014_RemoveMaxConcurrentRequests`:
  - `Up()` — delete the `max_concurrent_requests` settings row (guarded for existence as
    other migrations do), so existing installs are cleaned up.
  - `Down()` — re-insert `max_concurrent_requests = "1"`.
- M0013 stays in history (do not delete historical migrations).

### `Lingarr.Server.Tests/Services/SubtitleTranslationServiceTests.cs`
- Remove/adjust the 3 tests constructing the service with `maxConcurrentRequests:` and
  update remaining constructor calls to the no-concurrency signature.

---

## Part 2 — Add `{translatedBefore}` translated context

### `Lingarr.Server/Services/Translation/Base/BaseLanguageService.cs`
- `ApplyContextIfEnabled` gains a `List<string>? translatedLinesBefore` parameter and sets:
  ```csharp
  _replacements["translatedBefore"] = string.Join("\n", translatedLinesBefore ?? []);
  ```
  (alongside the existing `contextBefore` / `lineToTranslate` / `contextAfter`).

### `Lingarr.Server/Interfaces/Services/Translation/ITranslationService.cs`
- `TranslateAsync` gains a `List<string>? translatedLinesBefore` parameter (placed
  consistently with the existing `contextLinesBefore` / `contextLinesAfter`).
- All 8 implementers update their signature. The 5 services that call
  `ApplyContextIfEnabled` today (OpenAi, LocalAi, Anthropic, GoogleGemini, DeepSeek) pass
  the new argument into it. The remaining implementers (DeepL, Libre, GTranslator) accept
  and ignore it, exactly as they already ignore the context parameters.

### `TranslateAbleSubtitleLine` model
- Add a `List<string>? TranslatedLinesBefore` property, threaded from
  `SubtitleTranslationService` through `TranslateSubtitleLine` into `TranslateAsync`.

### `Lingarr.Server/Services/SubtitleTranslationService.cs`
- `TranslateSubtitles` gains a `translatedBefore` (int count) parameter.
- New helper `BuildTranslatedContext(subtitles, index, count)`:
  - Collects the prior `count` subtitles (`index - count` .. `index - 1`, clamped at 0).
  - For each, joins `TranslatedLines` with a space; skips entries whose joined text is
    null/whitespace.
  - Returns chronological order (oldest → newest), matching `{contextBefore}`.
  - Returns an empty list when `count <= 0`.
- The result is attached to the `TranslateAbleSubtitleLine` and flows to the service.
- Batch methods are unchanged (individual-only feature).

### `Lingarr.Server/Jobs/TranslationJob.cs`
- Add `SettingKeys.Translation.AiTranslatedBefore` to the settings fetch.
- When `contextPromptEnabled`, parse the count (default `0` if unparsable at runtime) and
  pass it into `TranslateSubtitles`.

---

## Part 3 — Settings, UI, defaults

### `Lingarr.Core/Configuration/SettingKeys.cs`
- Add `public const string AiTranslatedBefore = "ai_translated_before";` near the other
  `AiContext*` keys.

### Migration (same `M0014` or paired)
- Seed `ai_translated_before = "2"` in `Up()` (guarded for existence); remove in `Down()`.
- Do **not** alter the existing `ai_context_prompt` default text — users add the
  `{translatedBefore}` placeholder themselves.

### `Lingarr.Client/src/ts/setting.ts`
- Add `AI_TRANSLATED_BEFORE: 'ai_translated_before'` const and the
  `ai_translated_before: string` type field.

### `Lingarr.Client/src/components/features/settings/ContextPrompt.vue`
- Add a "Translated lines before" number `InputComponent` (shown when context prompt
  enabled), bound to a new `translatedBefore` computed over `AI_TRANSLATED_BEFORE`, with a
  matching `isValid.translatedBefore` entry — mirroring the existing context-before/after
  inputs.

### `Lingarr.Client/src/components/features/settings/services/AiContextPrompt.vue`
- Add a `{translatedBefore}` entry to the `:placeholders` list (title e.g.
  "Translated context", description: "Previously translated lines preceding the current
  line, in the target language", `required: false`).

---

## Behavior summary

At subtitle index N, with `ai_translated_before = K` and the context prompt enabled and
containing `{translatedBefore}`:

- The model receives the source `{contextBefore}` / `{contextAfter}` as today, **plus**
  `{translatedBefore}` = the joined target-language text of subtitles `N-K` .. `N-1`
  (those already translated, in chronological order).
- With `K = 0`, or when the placeholder is absent from the prompt, behavior is unchanged
  (the replacement value is just an empty string / unused).

## Testing (TDD)

- `ApplyContextIfEnabled` substitutes `{translatedBefore}` from the supplied lines (and
  yields empty string when none supplied).
- `SubtitleTranslationService.TranslateSubtitles`:
  - With count > 0, the Nth line's `TranslateAsync` receives the prior K translated lines
    in chronological order (verified via a fake translation service capturing the arg).
  - With count = 0, it receives no translated context.
  - Sequential, in-order processing is preserved after concurrency removal.
- `BuildTranslatedContext` clamps at the start of the list and skips empty translations.

## Out of scope

- Batch translation mode (no translated context).
- Any change to `MAX_CONCURRENT_JOBS` (Hangfire).
- Re-seeding or rewriting users' existing `ai_context_prompt`.
