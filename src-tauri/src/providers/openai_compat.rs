use crate::agent::AgentAction;
use crate::providers::prompts::{build_user_prompt, parse_action_json, SYSTEM_PROMPT};
use crate::providers::{
    backoff_delay, failure_advice, http_failure, is_local_host, sensitive_header_value, BoxFuture,
    ModelRequest, VisionProvider,
};
use reqwest::StatusCode;
use serde_json::{json, Value};
use std::fmt;
use std::time::{Duration, Instant};

const MAX_ATTEMPTS: u32 = 3;
const REQUEST_TIMEOUT_SECS: u64 = 60;

pub struct OpenAiCompatProvider {
    base_url: String,
    api_key: Option<String>,
    auth_header: Option<reqwest::header::HeaderValue>,
    model: String,
    client: reqwest::Client,
}

impl fmt::Debug for OpenAiCompatProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenAiCompatProvider")
            .field("base_url", &self.base_url)
            .field(
                "api_key",
                &self.api_key.as_ref().map(|_| "[REDACTED]"),
            )
            .field("model", &self.model)
            .finish()
    }
}

pub(crate) fn validate_base_url(base_url: &str) -> Result<reqwest::Url, String> {
    let url = reqwest::Url::parse(base_url)
        .map_err(|_| "Enter a valid provider base URL in Settings.")?;
    if !url.username().is_empty() || url.password().is_some()
        || url.query().is_some() || url.fragment().is_some()
    {
        return Err("Remove credentials, query parameters and fragments from the base URL. Use the API key field.".into());
    }
    if !matches!(url.scheme(), "http" | "https") || !url.has_host() {
        return Err("Enter an HTTP or HTTPS provider URL in Settings.".into());
    }
    Ok(url)
}

pub(crate) fn validate_endpoint(base_url: &str, has_key: bool) -> Result<(), String> {
    let url = validate_base_url(base_url)?;
    let local = is_local_host(&url);
    if url.scheme() != "https" && !(url.scheme() == "http" && (local || !has_key)) {
        return Err("Use HTTPS for remote providers with API keys. HTTP with a key is limited to localhost.".into());
    }
    Ok(())
}

impl OpenAiCompatProvider {
    pub fn new(
        base_url: impl Into<String>,
        api_key: Option<String>,
        model: impl Into<String>,
    ) -> Result<Self, String> {
        let base_url = base_url.into().trim().trim_end_matches('/').to_string();
        if base_url.is_empty() {
            return Err("OpenAI-compatible base_url must not be empty".to_string());
        }
        let model = model.into().trim().to_string();
        if model.is_empty() {
            return Err("OpenAI-compatible model must not be empty".to_string());
        }
        let api_key = api_key
            .map(|k| k.trim().to_string())
            .filter(|k| !k.is_empty());

        validate_endpoint(&base_url, api_key.is_some())?;

        let auth_header = match api_key.as_deref() {
            Some(key) => Some(sensitive_header_value(&format!("Bearer {key}"), "provider API key")?),
            None => None,
        };

        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(REQUEST_TIMEOUT_SECS))
            .build()
            .map_err(|e| format!("Failed to build HTTP client: {e}"))?;

        Ok(Self {
            base_url,
            api_key,
            auth_header,
            model,
            client,
        })
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn model(&self) -> &str {
        &self.model
    }

    fn endpoint(&self) -> String {
        format!("{}/chat/completions", self.base_url)
    }

    async fn post_chat_completions_json(&self, payload: &Value) -> Result<Value, String> {
        let url = self.endpoint();
        let mut last_error = String::new();

        for attempt in 0..MAX_ATTEMPTS {
            let mut req = self.client.post(&url).json(payload);
            if let Some(ref auth) = self.auth_header {
                req = req.header(reqwest::header::AUTHORIZATION, auth);
            }

            let response = match req.send().await {
                Ok(resp) => resp,
                Err(err) => {
                    let transient = !err.is_timeout() && !err.is_builder();
                    last_error = if err.is_timeout() {
                        format!("Provider request timed out after {REQUEST_TIMEOUT_SECS}s.")
                    } else {
                        format!("Provider request failed: {}", err.without_url())
                    };
                    if transient && attempt + 1 < MAX_ATTEMPTS {
                        tokio::time::sleep(backoff_delay(attempt)).await;
                        continue;
                    }
                    return Err(last_error);
                }
            };

            let status = response.status();
            if status.is_success() {
                let body: Value = response.json().await.map_err(|e| {
                    format!("Failed to decode provider JSON response: {}", e.without_url())
                })?;
                if let Some(err_msg) = extract_inline_error(&body) {
                    return Err(err_msg);
                }
                return Ok(body);
            }

            let (message, delay) = http_failure(response, attempt).await;
            last_error = message;
            if let Some(delay) = delay.filter(|_| attempt + 1 < MAX_ATTEMPTS) {
                tokio::time::sleep(delay).await;
                continue;
            }
            return Err(last_error);
        }

        Err(last_error)
    }

    async fn post_chat_completions(&self, payload: &Value) -> Result<String, String> {
        let body = self.post_chat_completions_json(payload).await?;
        extract_openai_message_content(&body)
    }
}

/// Detects proxy-returned error envelopes inside HTTP 200 OK JSON bodies (e.g. OpenRouter).
fn extract_inline_error(body: &Value) -> Option<String> {
    let err = body.get("error")?;
    if err.is_null() {
        return None;
    }
    let code = err["code"]
        .as_u64()
        .and_then(|c| u16::try_from(c).ok())
        .and_then(|c| StatusCode::from_u16(c).ok())
        .unwrap_or(StatusCode::BAD_GATEWAY);
    let advice = failure_advice(code, &err.to_string());
    Some(format!("Provider returned error ({code}). {advice}"))
}

fn extract_openai_message_content(body: &Value) -> Result<String, String> {
    let choice = &body["choices"][0];
    let message = &choice["message"];
    if let Some(refusal) = message["refusal"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        return Err(format!("Provider refused this request: {refusal}"));
    }
    let content = &message["content"];
    if let Some(text) = content.as_str() {
        if !text.trim().is_empty() {
            return Ok(text.to_string());
        }
    }
    if let Some(parts) = content.as_array() {
        let mut out = String::new();
        for part in parts {
            if part["type"].as_str() == Some("text") {
                if let Some(t) = part["text"].as_str() {
                    out.push_str(t);
                }
            }
        }
        if !out.trim().is_empty() {
            return Ok(out);
        }
    }
    let finish_reason = choice["finish_reason"].as_str();
    if finish_reason == Some("content_filter") {
        return Err("Provider blocked this response due to content filtering.".to_string());
    }
    let has_reasoning = ["reasoning", "reasoning_content"].iter().any(|field| {
        message[*field]
            .as_str()
            .is_some_and(|s| !s.trim().is_empty())
    });
    if has_reasoning && finish_reason == Some("length") {
        return Err(
            "Failed to parse valid AgentAction JSON: OpenAI-compatible model hit max_tokens during reasoning before emitting message.content text"
                .to_string(),
        );
    }
    if finish_reason == Some("length") {
        return Err(
            "Failed to parse valid AgentAction JSON: OpenAI-compatible model hit max_tokens before emitting message.content text"
                .to_string(),
        );
    }
    Err(
        "Failed to parse valid AgentAction JSON: OpenAI-compatible response did not contain choices[0].message.content text"
            .to_string(),
    )
}

fn has_openai_connection_reply(body: &Value) -> Result<(), String> {
    if extract_openai_message_content(body).is_ok() {
        return Ok(());
    }
    let message = &body["choices"][0]["message"];
    if let Some(refusal) = message["refusal"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        return Err(format!("Provider refused this request: {refusal}"));
    }
    // Reasoning models (e.g. Nemotron, DeepSeek-R1, Qwen3) may verify connectivity
    // by emitting reasoning/reasoning_content before finishing a short test prompt.
    let has_reasoning = ["reasoning", "reasoning_content"].iter().any(|field| {
        message[*field]
            .as_str()
            .is_some_and(|s| !s.trim().is_empty())
    });
    if has_reasoning {
        return Ok(());
    }
    extract_openai_message_content(body).map(|_| ())
}

#[test]
fn protects_custom_provider_keys() {
    for url in ["http://example.org/v1", "https://example.org/v1?key=secret", "https://secret@example.org"] {
        let result = OpenAiCompatProvider::new(url, Some("secret".into()), "model");
        assert!(result.is_err_and(|err| !err.contains("secret")));
    }

    let provider = OpenAiCompatProvider::new(
        "https://api.openai.com/v1",
        Some("sk-super-secret".into()),
        "gpt-4o-mini",
    )
    .expect("valid provider");
    let dbg = format!("{provider:?}");
    assert!(!dbg.contains("sk-super-secret"));
    assert!(dbg.contains("[REDACTED]"));
}

#[test]
fn empty_openai_content_is_recoverable_and_refusal_is_reported() {
    let null_content = json!({"choices": [{"message": {"content": null}}]});
    let err = extract_openai_message_content(&null_content).unwrap_err();
    assert!(err.contains("Failed to parse valid AgentAction JSON"));

    let whitespace_content = json!({"choices": [{"message": {"content": "   "}}]});
    let err_ws = extract_openai_message_content(&whitespace_content).unwrap_err();
    assert!(err_ws.contains("Failed to parse valid AgentAction JSON"));

    let refusal = json!({"choices": [{"message": {"content": null, "refusal": "Policy refusal"}}]});
    let err_ref = extract_openai_message_content(&refusal).unwrap_err();
    assert!(err_ref.contains("Policy refusal"));
    assert!(!err_ref.contains("Failed to parse valid AgentAction JSON"));

    let reasoning_truncated = json!({
        "choices": [{
            "finish_reason": "length",
            "message": { "content": null, "reasoning": "Thinking about OK..." }
        }]
    });
    assert!(extract_openai_message_content(&reasoning_truncated)
        .unwrap_err()
        .contains("max_tokens during reasoning"));
    assert!(has_openai_connection_reply(&reasoning_truncated).is_ok());

    let content_filtered = json!({
        "choices": [{
            "finish_reason": "content_filter",
            "message": { "content": null }
        }]
    });
    let cf_err = extract_openai_message_content(&content_filtered).unwrap_err();
    assert!(cf_err.contains("content filtering"));
    assert!(!cf_err.contains("Failed to parse valid AgentAction JSON"));

    let inline_err = json!({
        "error": { "code": 429, "message": "sk-secret rate limit hit" }
    });
    let msg = extract_inline_error(&inline_err).unwrap();
    assert!(msg.contains("429") && !msg.contains("sk-secret"));
}

const TEST_PIXEL_PNG_BASE64: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";

impl VisionProvider for OpenAiCompatProvider {
    fn next_action<'a>(&'a self, req: &'a ModelRequest<'a>) -> BoxFuture<'a, Result<AgentAction, String>> {
        Box::pin(async move {
            let user_prompt = build_user_prompt(req);
            let data_url = format!("data:image/jpeg;base64,{}", req.screenshot_base64);

            let payload = json!({
                "model": self.model,
                "temperature": 0.1,
                "max_tokens": 2048,
                "messages": [
                    {
                        "role": "system",
                        "content": SYSTEM_PROMPT
                    },
                    {
                        "role": "user",
                        "content": [
                            { "type": "text", "text": user_prompt },
                            {
                                "type": "image_url",
                                "image_url": { "url": data_url }
                            }
                        ]
                    }
                ]
            });

            let raw = self.post_chat_completions(&payload).await?;
            parse_action_json(&raw)
        })
    }

    fn test_connection<'a>(&'a self) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(async move {
            // Send a tiny 1x1 PNG so text-only models fail Test Connection immediately
            // instead of passing and failing later with HTTP 404 during desktop runs.
            let data_url = format!("data:image/png;base64,{TEST_PIXEL_PNG_BASE64}");
            let payload = json!({
                "model": self.model,
                "temperature": 0.0,
                "max_tokens": 256,
                "messages": [
                    {
                        "role": "user",
                        "content": [
                            { "type": "text", "text": "Reply with OK." },
                            {
                                "type": "image_url",
                                "image_url": { "url": data_url }
                            }
                        ]
                    }
                ]
            });

            let started = Instant::now();
            let body = self.post_chat_completions_json(&payload).await?;
            has_openai_connection_reply(&body)?;
            let elapsed_ms = started.elapsed().as_millis();
            Ok(format!("Connected (vision OK) to {} in {elapsed_ms}ms", self.model))
        })
    }
}
