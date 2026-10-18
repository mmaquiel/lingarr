//! OpenAI-compatible chat API mock (06 §OpenAI, §OpenAI-compatible / LocalAI, §Structured batch
//! protocol).
//!
//! `POST /v1/chat/completions`:
//! - The target language is the word after the first `" to "` in the system message, without
//!   trailing punctuation (`"Translate from en to nl."` → `nl`), or `xx` when there is none.
//! - Without `response_format`: the reply is [`translate`] of the last user message.
//! - With `response_format` (structured batch): the last user message is a JSON array of
//!   `{position, line}` (either case); the reply content is
//!   `{"translations":[{"position":p,"line":translate(line)}]}` as a JSON string.
//! - A message containing [`HOLD_MARKER`] is answered after [`HOLD`] (used to keep a job busy).
//!
//! `GET /v1/models` lists [`MODEL`].

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};

use super::{MockServer, RecordedRequest, RequestLog};

/// Model id listed by `/v1/models`; the scenarios configure it.
pub const MODEL: &str = "contract-model";
/// Text that makes the mock delay its answer by [`HOLD`].
pub const HOLD_MARKER: &str = "[hold]";
/// How long a request containing [`HOLD_MARKER`] is held.
pub const HOLD: Duration = Duration::from_secs(15);

struct Mock {
    log: RequestLog,
}

/// Starts the OpenAI-compatible mock. Its chat endpoint is `{base_url}/v1/chat/completions`.
pub async fn start_openai() -> std::io::Result<MockServer> {
    let log = RequestLog::default();
    let state = Arc::new(Mock { log: log.clone() });
    let router = Router::new().fallback(handle).with_state(state);
    MockServer::serve(router, log).await
}

/// The mock's deterministic translation.
pub fn translate(text: &str, target: &str) -> String {
    format!("[{target}] {text}")
}

/// Target language named in a system prompt (see the module docs).
pub fn target_language(system_prompt: &str) -> String {
    system_prompt
        .split_once(" to ")
        .and_then(|(_, rest)| rest.split_whitespace().next())
        .map(|word| word.trim_end_matches(['.', ',', ';', ':', '!']).to_owned())
        .filter(|word| !word.is_empty())
        .unwrap_or_else(|| "xx".to_owned())
}

async fn handle(
    State(mock): State<Arc<Mock>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let request = RecordedRequest::new(&method, &uri, &headers, &body);
    mock.log.push(request.clone());

    match (method.as_str(), request.path.trim_end_matches('/')) {
        ("GET", "/v1/models") => axum::Json(json!({
            "object": "list",
            "data": [{"id": MODEL, "object": "model", "created": 0, "owned_by": "contract"}],
        }))
        .into_response(),
        ("POST", "/v1/chat/completions") => chat(&request.body).await,
        _ => (
            StatusCode::NOT_FOUND,
            axum::Json(json!({"error": {"message": "Not found"}})),
        )
            .into_response(),
    }
}

fn message_content(messages: &[Value], role: &str) -> Option<String> {
    messages
        .iter()
        .rev()
        .find(|m| m["role"] == role)
        .and_then(|m| m["content"].as_str())
        .map(str::to_owned)
}

async fn chat(body: &Value) -> Response {
    let Some(messages) = body["messages"].as_array() else {
        return (
            StatusCode::BAD_REQUEST,
            axum::Json(json!({"error": {"message": "messages is required"}})),
        )
            .into_response();
    };
    let target = target_language(&message_content(messages, "system").unwrap_or_default());
    let user = message_content(messages, "user").unwrap_or_default();
    if messages.iter().any(|m| {
        m["content"]
            .as_str()
            .is_some_and(|c| c.contains(HOLD_MARKER))
    }) {
        tokio::time::sleep(HOLD).await;
    }

    let content = match (body.get("response_format"), batch_items(&user)) {
        (Some(_), Some(items)) => {
            let translations: Vec<Value> = items
                .into_iter()
                .map(|(position, line)| json!({"position": position, "line": translate(&line, &target)}))
                .collect();
            json!({"translations": translations}).to_string()
        }
        _ => translate(&user, &target),
    };
    let model = body["model"].as_str().unwrap_or(MODEL);
    axum::Json(json!({
        "id": "chatcmpl-contract",
        "object": "chat.completion",
        "created": 0,
        "model": model,
        "choices": [{
            "index": 0,
            "message": {"role": "assistant", "content": content},
            "finish_reason": "stop",
        }],
        "usage": {"prompt_tokens": 0, "completion_tokens": 0, "total_tokens": 0},
    }))
    .into_response()
}

/// Parses a structured batch (`[{position, line}]`, camelCase or PascalCase).
fn batch_items(user: &str) -> Option<Vec<(i64, String)>> {
    let items: Vec<Value> = serde_json::from_str(user).ok()?;
    items
        .iter()
        .map(|item| {
            let position = item
                .get("position")
                .or_else(|| item.get("Position"))?
                .as_i64()?;
            let line = item.get("line").or_else(|| item.get("Line"))?.as_str()?;
            Some((position, line.to_owned()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn chat_request(server: &MockServer, body: Value) -> Value {
        reqwest::Client::new()
            .post(format!("{}/v1/chat/completions", server.base_url()))
            .json(&body)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap()
    }

    /// 06 §OpenAI per line: `choices[0].message.content` holds the deterministic translation.
    #[tokio::test]
    async fn translates_single_lines() {
        let server = start_openai().await.unwrap();
        let reply = chat_request(
            &server,
            json!({"model": MODEL, "messages": [
                {"role": "system", "content": "Translate from en to nl."},
                {"role": "user", "content": "Hello"}
            ]}),
        )
        .await;
        assert_eq!(reply["choices"][0]["message"]["content"], "[nl] Hello");
        let requests = server.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].body["messages"][1]["content"], "Hello");
    }

    /// 06 §Structured batch protocol: `response_format` requests get `{translations:[…]}`; the
    /// .NET client sends PascalCase items.
    #[tokio::test]
    async fn answers_structured_batches() {
        let server = start_openai().await.unwrap();
        let reply = chat_request(
            &server,
            json!({"model": MODEL, "response_format": {"type": "json_schema"}, "messages": [
                {"role": "system", "content": "Translate from English to Dutch, keep tone."},
                {"role": "user", "content": "[{\"Position\":1,\"Line\":\"Hi\"},{\"position\":2,\"line\":\"Bye\"}]"}
            ]}),
        )
        .await;
        let content: Value =
            serde_json::from_str(reply["choices"][0]["message"]["content"].as_str().unwrap())
                .unwrap();
        assert_eq!(
            content,
            json!({"translations": [
                {"position": 1, "line": "[Dutch] Hi"},
                {"position": 2, "line": "[Dutch] Bye"}
            ]})
        );
    }

    /// 06 §OpenAI models: `GET /v1/models` → `data[].id`.
    #[tokio::test]
    async fn lists_models() {
        let server = start_openai().await.unwrap();
        let models: Value = reqwest::get(format!("{}/v1/models", server.base_url()))
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(models["data"][0]["id"], MODEL);
    }

    #[test]
    fn target_language_parsing() {
        // Mock contract (module docs): word after " to ", punctuation trimmed, `xx` fallback.
        assert_eq!(target_language("Translate from en to pt-BR."), "pt-BR");
        assert_eq!(target_language("no target here"), "xx");
    }
}
