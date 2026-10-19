# 06 – AI translation providers

Only these providers are in scope: **openai, anthropic, gemini, deepseek, localai** (“OpenAI-compatible API (Custom)”). Non-AI services (DeepL, LibreTranslate, Google/Bing/Microsoft/Yandex) are out of scope; their settings, language JSON files (`google|bing|microsoft|yandex_languages.json`) and factory entries are dropped.

Implementation: `crates/providers` (wire protocols, prompts, retry, batch) behind the `TranslationService`/`BatchTranslationService` traits in `crates/core`.

## Common abstraction

```
trait TranslationService {
  model_name() -> Option<String>                    // async in Rust: providers read settings lazily
  translate(text, src, tgt, context_before?, context_after?, translated_before?, cancel) -> String
  get_language_pair(requested_src, requested_tgt) -> Option<LanguagePair{source,target,tier}>   // see 05 §8
  get_models() -> ModelsResponse { options: [{label,value}], message? }
}
trait BatchTranslationService { translate_batch(items:[{position,line}], src, tgt, cancel) -> Map<position,String> }
```
Batch-capable: **openai, anthropic, gemini, localai**. **deepseek: no batch.**

A service instance is created per job (per request) and lazily initialised once on first call (thread-safe): settings are read once; the `{sourceLanguage}`/`{targetLanguage}` substitutions are fixed from the *first* call’s language pair for that instance. Unknown service names in the chain are skipped with a warning; a failing constructor is not an error at creation time—errors surface on first use. Calls without a language pair (model discovery) freeze nothing.

### Shared settings
`ai_prompt` (system prompt), `ai_context_prompt_enabled`, `ai_context_prompt`, `language_code_format`, `request_timeout` (minutes, default 5), `max_retries` (default 5), `retry_delay` (seconds, default 1), `retry_delay_multiplier` (default 2; integer), per-provider `*_model`, `*_api_key` (encrypted), `*_request_template`.

### Prompt building
1. `replacements = {sourceLanguage, targetLanguage}`: language **codes** if `language_code_format=="true"`, else the English **names** (05 §8; falls back to the raw code).
2. `systemPrompt` = `ai_prompt` with `{sourceLanguage}`/`{targetLanguage}` replaced (plain textual replace of every `{key}`).
3. **Context** (only if `ai_context_prompt_enabled=="true"` and prompt non-empty; individual mode only): `userMessage` = `ai_context_prompt` with `{contextBefore}` (lines joined `\n`), `{lineToTranslate}` (the text), `{contextAfter}` (joined `\n`), `{translatedBefore}` (joined `\n`), plus `{sourceLanguage}`/`{targetLanguage}`. Otherwise `userMessage` = the raw text.
4. **Request body** (per-line mode): take the provider’s request template (setting, or the built-in default if empty), replace `{model}`, `{systemPrompt}`, `{userMessage}`, `{sourceLanguage}`, `{targetLanguage}` where each value is **JSON-string-escaped** (no surrounding quotes), then verify the result parses as JSON (error otherwise). The result is POSTed as `application/json`.

### Retry policy (per call)
`attempts = max_retries` (≥1; the loop runs `max_retries` times, the last failure raises). Retried only on **HTTP 429 and 503** (and, for LocalAI chat/per-line, any non-2xx or network error/timeouts — see below). Delay starts at `retry_delay` seconds and is multiplied by `retry_delay_multiplier` after each wait (capped at one year so pathological settings cannot overflow). Cancellation aborts waits and requests immediately. Exhaustion → `TranslationException("Retry limit reached after <status>")` (LocalAI malformed 2xx: `"Retry limit reached after invalid response: …"`; network: `"after network error"`). Any other failure → `TranslationException` (wrapped, message logged; Q19: the log line carries provider and status only, never the URL, headers or body). HTTP timeout = `request_timeout` minutes. **DeepSeek (09 Q16 FIX)** uses this shared policy and timeout like OpenAI (the original had a single attempt and no custom timeout).

### Structured batch protocol (all batch providers)
Request payload = JSON array `[{"position":int,"line":string}]` serialised as the **user message**; system prompt = the resolved `ai_prompt` (no context). The model must answer with `{position,line}` entries; results with the same `position` are merged by joining their `line` values (non-blank) with `\n`. Missing positions are handled by the caller (original text kept).

## Per-provider wire protocol

### OpenAI (`openai`)
- Base `https://api.openai.com/v1/`. Header `Authorization: Bearer <key>`, `Accept: application/json`. Requires non-empty model **and** key else `OpenAI API key or model is not configured.`
- Per line: `POST {base}chat/completions` with the template body; response `choices[0].message.content` (no trim). Empty `choices` → error.
- Batch: same URL, body `{model, messages:[{system,prompt},{user,<batch json>}], response_format:{type:"json_schema", json_schema:{name:"batch_translation_response", schema:{type:object, properties:{translations:{type:array, items:{type:object, properties:{position:integer,line:string}, required:[position,line], additionalProperties:false}}}, required:[translations], additionalProperties:false}}}}`; content is JSON `{translations:[…]}`.
- Models: `GET {base}models` (Bearer) → `data[].id` → `[{label:id,value:id}]`; if key missing → `message:"OpenAI API key is not configured."`; HTTP failure → message `Failed to fetch models. Status: <code>`; no data → message.
- Languages: restricted to the bundled `data/ai_languages.json` list (see 05 §8).

### Anthropic (`anthropic`)
- Base `https://api.anthropic.com/v1`. Headers `x-api-key: <key>`, `anthropic-version: <anthropic_version setting>`. Accepts any language pair.
- Per line: `POST {base}/messages` with template (default has `max_tokens:1024`, `system`, `messages:[{role:user,content}]`). Parse `content[]`: use the first block with `type=="text"` → `.text`; no content / no text block → error mentioning `stop_reason`.
- Batch: `POST {base}/messages` body `{model, max_tokens:1024, system:<prompt>, tools:[{name:"record_translation_batch", description:"Record batch translation results using well-structured JSON.", input_schema:{type:object, properties:{translations:{type:array, items:{type:object, properties:{position:integer,line:string}, required:[position,line], description…}}}, required:[translations]}}], tool_choice:{type:"tool", name:"record_translation_batch"}, messages:[{role:user, content:<batch json>}]}`; result = the `tool_use` block’s `input.translations`; missing → error with `stop_reason`. The tool-schema descriptions match the original (`translations` → “Array of translated subtitle items with their positions”, `position` → “Position/index of the subtitle item”, `line` → “Translated subtitle text”). The 1024 `max_tokens` cap stays, marked `TODO(Q18)`.
- Models: `GET {base}/models` with the two headers → `data[].id`; messages when key or version missing (`Anthropic API key is not configured.` / `Anthropic version is not configured.`).

### Gemini (`gemini`)
- Base `https://generativelanguage.googleapis.com/v1beta`; API key in the **query string** `?key=<key>`. Accepts any language pair.
- Per line: `POST {base}/models/{model}:generateContent?key=…` with the template body (default `{systemInstruction:{parts:[{text}]}, contents:[{parts:[{text}]}]}`); response `candidates[0].content.parts[0].text`. Non-2xx throws an HTTP error carrying the status (so 429/503 are retried).
- Batch: same URL, body `{systemInstruction:{parts:[{text:<prompt>}]}, contents:[{parts:[{text:<batch json>}]}], generationConfig:{response_mime_type:"application/json", response_schema:{type:array, items:{type:object, properties:{position:integer,line:string}, required:[position,line]}}}}`. **No output-token cap is set**, matching the original and 06 (Q18 only keeps existing caps; `TODO(Q18)` on the branch marks the field as configurable). Response text is a bare JSON **array**. If JSON parsing fails, try to repair a truncated array: if text starts with `[` and doesn’t end with `]`, cut after the last `}` and append `]`; log a warning when the repaired JSON parses. A per-line response with an empty `parts[0].text` is returned as `""`, like the original’s `Text ?? ""`; missing candidates/parts still fail.
- Models: `GET {base}/models?key=…` → `models[]` filtered to those whose `supportedGenerationMethods` contains `generateMessage`, `generateContent` or `generateText`; `label` = `name` as returned (e.g. `models/gemini-2.0-flash`), `value` = `name` with the `models/` prefix removed.

### DeepSeek (`deepseek`)
- Base `https://api.deepseek.com`. Header `Authorization: Bearer <key>`. Accepts any language pair. No batch. **Rust (09 Q16 FIX):** uses the shared retry policy and `request_timeout` like OpenAI (the original had a single attempt and no custom timeout).
- Per line: `POST {base}/v1/chat/completions` with the template body; response `choices[0].message.content` **trimmed**. Empty → error.
- Models: `GET {base}/models` (Bearer) → `data[].id`.

### OpenAI-compatible / LocalAI (`localai`)
- Setting `local_ai_endpoint` is the **full URL** posted to. `local_ai_model` and endpoint required (`Local AI service requires both endpoint address and model name…`); `local_ai_api_key` optional (Bearer header only when non-empty). Accepts any language pair; model listing returns an empty list.
- **Mode detection**: chat mode iff endpoint trimmed of trailing `/` ends with `completions` (case-insens.); otherwise Ollama “generate” mode.
- Per line, chat: POST template `local_ai_chat_request_template`; response `choices[0].message.content` (empty/invalid → retryable response error). Generate: POST template `local_ai_generate_request_template` (default `{model,prompt:"{systemPrompt}\n\n{userMessage}",stream:false}`); response JSON `{response:"…"}`; empty → error (not retried).
- **Retry rules (differs from others)**: chat mode retries on **any** non-2xx status and on a malformed/empty response; every mode retries on network errors / client timeouts (`HttpRequestException`, timeouts) with the same backoff; generate-mode HTTP errors are not retried.
- Batch: chat endpoint → first try structured output (same `response_format` json_schema as OpenAI but with `strict:true` and field descriptions; expects `{translations:[…]}`); on **any** failure fall back to plain chat request (same messages, no response_format) and parse the reply by taking the substring from the first `[` to the last `]` as a JSON array (`position`/`line`, case-insensitive). Generate endpoint → `{model, prompt: ai_prompt + "\n\nPlease return the response as a JSON array with objects containing 'position' and 'line' fields. Example: [{\"position\": 1, \"line\": \"translated text\"}]\n\n" + <batch json>, stream:false}`; same bracket extraction. Batch retries only on 429/503.

## Default request templates (seeded when the setting is empty / returned by `/api/requesttemplate/defaults`)

All values are serialised compact JSON of these shapes (placeholders literal):
- `openai_request_template`, `local_ai_chat_request_template`: `{"model":"{model}","messages":[{"role":"system","content":"{systemPrompt}"},{"role":"user","content":"{userMessage}"}]}`
- `deepseek_request_template`: same as above plus `"stream":false`.
- `anthropic_request_template`: `{"model":"{model}","max_tokens":1024,"system":"{systemPrompt}","messages":[{"role":"user","content":"{userMessage}"}]}`
- `local_ai_generate_request_template`: `{"model":"{model}","prompt":"{systemPrompt}\n\n{userMessage}","stream":false}`
- `gemini_request_template`: `{"systemInstruction":{"parts":[{"text":"{systemPrompt}"}]},"contents":[{"parts":[{"text":"{userMessage}"}]}]}`

(Property order as listed; the originals use `JsonPropertyName` attributes.) The seeded setting rows are **empty strings**; empty means “use default”.

## Model discovery endpoint behaviour
`GET /api/translate/models?service=<id>` (09 decision 10; omitted → primary) returns the chosen provider’s `ModelsResponse`; the SPA passes the id of the panel being configured, so a fallback panel lists its own models (09 Q24 FIX). The SPA shows `message` when `options` is empty. An unknown `service` id is 400; a provider whose listing fails answers 500 `"Failed to retrieve available models"`; LocalAI returns empty `options` without a message. See 02 §Translate.

## Error classes (observable)
`TranslationException(message, inner?)` – surfaced to users as `translation_requests.error_message`; missing configuration (e.g. `OpenAI API key or model is not configured.`) is shown verbatim. Provider failure text includes HTTP status and response body.
