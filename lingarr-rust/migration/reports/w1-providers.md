# w1-providers

## Status

Complete. All five providers are implemented in `crates/providers`; the required quick CI checks pass. No real provider requests, container commands, or pushes were made.

## Implemented

- `ProviderFactory` implements the core factory contract and creates independent, lazy instances of `OpenAiProvider`, `AnthropicProvider`, `GeminiProvider`, `DeepSeekProvider`, and `LocalAiProvider`. Only the four batch-capable types implement the batch trait. Unknown/removed ids are handled by the caller's existing core parser.
- Thread-safe settings snapshots, decrypted key reads, cached initialization failures, per-instance model reporting, and language substitutions fixed by the first individual or batch translation. Discovery/model-name calls can initialize settings without inventing a language pair.
- System/context prompts, English display names or literal codes, newline joining, six public compact default request templates and their settings-key map, JSON-string escaping, and JSON validation before sending. Substitution preserves placeholder-like text inside user data.
- Provider-specific endpoints, authentication, per-line requests and parsing, OpenAI whitespace preservation, DeepSeek trimming, Anthropic text/tool selection and stop-reason errors, and Gemini query-key encoding.
- Structured batches, duplicate-position merging with nonblank lines, strict LocalAI output and plain-chat fallback, generate-mode bracket extraction, case-insensitive LocalAI response keys, and Gemini truncated-array repair. Missing positions remain absent for caller handling.
- Shared 429/503 retry policy, growing delays, minimum one attempt, timeout in minutes, prompt cancellation of requests/waits, and the distinct LocalAI per-line and batch retry rules. DeepSeek uses the shared policy under Q16.
- Model discovery options and user-facing messages for empty, malformed, HTTP, network, and missing-configuration outcomes. LocalAI returns empty options with a message. Model discovery does not require a configured translation model.
- User-visible missing-configuration messages and translation errors containing HTTP status/body. Provider logs contain operation/status metadata rather than response bodies, headers, or request URLs. Reqwest URL data is removed from network error messages and is not retained as an error source (Q19).
- Embedded `data/ai_languages.json`, copied unchanged from the original server. Any-language providers validate codes with the injected catalog; OpenAI delegates matching and tier selection to `LanguageCatalog::best_match` over that list.
- Workspace-version dependencies only, with the generated lockfile update. Tokio's existing workspace dependency enables `test-util` only for tests; no additional dependency is needed.

## Not implemented

None within this brief's crate scope. HTTP routes, UI model-panel selection, caller-side chain warnings, and fallback handling of missing batch positions belong to the caller's waves and were not edited.

## Spec gaps

- Q18 and the brief explicitly require a 1024-token batch cap for both Anthropic and Gemini, but 06's Gemini payload and the original Gemini implementation omit a token-limit property. This implementation follows Q18 and sends Gemini `generationConfig.maxOutputTokens: 1024`; both providers carry `TODO(Q18): make configurable`.
- Model-name/discovery calls have no source/target parameters. They freeze settings on first use; the first translation (individual or batch) freezes the language replacements. Language-pair lookup itself stays synchronous and uses only the catalog/list.
- Empty-list discovery messages are not prescribed for every provider. All use a nonempty explanatory message; HTTP model-list failures use the specified numeric status message. LocalAI reports that discovery is unsupported.
- The embedded list contains no script-specific language codes. Language fixtures exercise exact, alias-equivalent, and neutral-equivalent outcomes available in that list; tier aggregation uses the catalog's returned tier without narrowing it.

## Requested changes

No blocking decisions or extra dependencies. Clarify the Gemini batch token-limit field in 06 to match Q18, and explicitly document the no-language initialization behavior for model-name/discovery calls.

## Tests

`./ci.sh --quick -p lingarr-providers` passes formatting, Clippy with warnings denied, and all 23 integration tests (21 provider tests and 2 lifecycle tests), plus doc tests.

The parameterized wiremock fixtures cover all five providers and both LocalAI modes: exact default request bytes, custom templates, escaping/context/names/codes, response parsing and whitespace, batch payload/schema equality and merging, malformed batches and Anthropic stop reasons, Gemini repair, LocalAI fallback, model discovery success/empty/malformed/failure/missing configuration, HTTP error text, retry/exhaustion status matrices, actual 1s/2s backoff growth, cancellation during HTTP/retry waits, optional LocalAI authentication, and language matching. Virtual-clock timeout tests cover every provider/mode and the different network retry rules without minute-long real waits. Lifecycle tests verify lazy construction, concurrent initialization with one settings/key read, frozen language pairs across individual/batch calls, cached settings-read failures, and independent fresh instances.
