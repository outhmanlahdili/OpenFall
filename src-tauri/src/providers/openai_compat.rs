use crate::agent::AgentAction;
use crate::providers::prompts::{build_rest_system_prompt, build_user_prompt, parse_action_json};
use crate::providers::{
    backoff_delay, failure_advice, http_failure, is_local_host, is_local_url, prompt_cache_key,
    redact_secret, request_timeout_for, sensitive_header_value, shared_http_client, BoxFuture,
    ModelRequest, UsageStats, VisionProvider,
};
use reqwest::StatusCode;
use serde_json::{json, Value};
use std::fmt;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const MAX_ATTEMPTS: u32 = 3;

pub struct OpenAiCompatProvider {
    base_url: String,
    api_key: Option<String>,
    auth_header: Option<reqwest::header::HeaderValue>,
    model: String,
    timeout: Duration,
    last_usage: Mutex<Option<UsageStats>>,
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
    let local = is_local_url(&url);
    if url.scheme() != "https" && !(url.scheme() == "http" && (local || !has_key)) {
        return Err("Use HTTPS for remote providers with API keys. HTTP with a key is limited to localhost.".into());
    }
    Ok(())
}

fn is_ollama_endpoint(base_url: &str) -> bool {
    is_local_host(base_url) || base_url.to_ascii_lowercase().contains("ollama")
}

fn is_openrouter_endpoint(base_url: &str) -> bool {
    base_url.to_ascii_lowercase().contains("openrouter.ai")
}

fn is_kimi_model(model: &str) -> bool {
    let lower = model.to_ascii_lowercase();
    lower.contains("kimi") || lower.contains("k2")
}

fn supports_prompt_cache_key(base_url: &str) -> bool {
    let lower = base_url.to_ascii_lowercase();
    lower.contains("openai.com") || lower.contains("openrouter.ai")
}

/// Adjusts or strips optional reasoning/thinking/cache fields on HTTP 400.
/// Returns `true` when the payload was changed and should be retried once.
pub(crate) fn maybe_adjust_payload_on_400(
    payload: &mut Value,
    status: StatusCode,
    error_body: &str,
) -> bool {
    if status != StatusCode::BAD_REQUEST {
        return false;
    }
    let Some(obj) = payload.as_object_mut() else {
        return false;
    };
    let lower = error_body.to_ascii_lowercase();
    let generic_unknown = lower.contains("unknown field")
        || lower.contains("unrecognized")
        || lower.contains("not permitted")
        || lower.contains("extra_forbidden")
        || lower.contains("additional properties");
    let mut changed = false;

    if obj.contains_key("reasoning") {
        if lower.contains("reasoning is mandatory")
            || (lower.contains("reasoning") && lower.contains("mandatory"))
        {
            obj.insert(
                "reasoning".into(),
                json!({ "effort": "low", "exclude": true }),
            );
            let current_max = obj
                .get("max_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(2048);
            obj.insert("max_tokens".into(), json!(current_max.max(4096)));
            changed = true;
        } else if lower.contains("reasoning") || generic_unknown {
            obj.remove("reasoning");
            changed = true;
        }
    }

    if obj.contains_key("think") && (lower.contains("think") || generic_unknown) {
        obj.remove("think");
        changed = true;
    }

    if obj.contains_key("prompt_cache_key")
        && (lower.contains("prompt_cache_key") || generic_unknown)
    {
        obj.remove("prompt_cache_key");
        changed = true;
    }

    changed
}

/// Parses OpenAI-compatible `usage` metadata into [`UsageStats`].
pub(crate) fn extract_openai_usage(body: &Value) -> Option<UsageStats> {
    let usage = body.get("usage")?;
    let input_tokens = usage["prompt_tokens"]
        .as_u64()
        .and_then(|v| u32::try_from(v).ok());
    let output_tokens = usage["completion_tokens"]
        .as_u64()
        .and_then(|v| u32::try_from(v).ok());
    let cached_tokens = usage["prompt_tokens_details"]["cached_tokens"]
        .as_u64()
        .and_then(|v| u32::try_from(v).ok());
    if input_tokens.is_none() && output_tokens.is_none() && cached_tokens.is_none() {
        return None;
    }
    Some(UsageStats {
        input_tokens,
        output_tokens,
        cached_tokens,
    })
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
        let timeout = request_timeout_for(&base_url);

        Ok(Self {
            base_url,
            api_key,
            auth_header,
            model,
            timeout,
            last_usage: Mutex::new(None),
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

    fn redact(&self, text: &str) -> String {
        match self.api_key.as_deref() {
            Some(key) => redact_secret(text, key),
            None => text.to_string(),
        }
    }

    pub(crate) fn build_action_payload(&self, req: &ModelRequest<'_>) -> Value {
        let user_prompt = build_user_prompt(req);
        let system_prompt = build_rest_system_prompt(req.goal, req.foreground_title);
        let data_url = format!("data:image/jpeg;base64,{}", req.screenshot_base64);
        let temperature = if is_kimi_model(&self.model) { 1.0 } else { 0.1 };

        let mut payload = json!({
            "model": self.model,
            "temperature": temperature,
            "max_tokens": 2048,
            "messages": [
                {
                    "role": "system",
                    "content": system_prompt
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

        if is_ollama_endpoint(&self.base_url) {
            payload["think"] = json!(false);
        }
        if is_openrouter_endpoint(&self.base_url) {
            payload["reasoning"] = json!({ "enabled": false });
        }
        if supports_prompt_cache_key(&self.base_url) {
            payload["prompt_cache_key"] =
                json!(prompt_cache_key(&format!("{}|{}", self.model, req.goal)));
        }
        payload
    }

    async fn post_chat_completions_json(&self, initial_payload: &Value) -> Result<Value, String> {
        let url = self.endpoint();
        let client = shared_http_client();
        let mut payload = initial_payload.clone();
        let mut adjusted_on_400 = false;
        let mut last_error = String::new();
        let mut attempt = 0u32;

        while attempt < MAX_ATTEMPTS {
            let mut req = client.post(&url).timeout(self.timeout).json(&payload);
            if let Some(ref auth) = self.auth_header {
                req = req.header(reqwest::header::AUTHORIZATION, auth);
            }

            let response = match req.send().await {
                Ok(resp) => resp,
                Err(err) => {
                    let transient = !err.is_timeout() && !err.is_builder();
                    last_error = if err.is_timeout() {
                        format!(
                            "Provider request timed out after {}s.",
                            self.timeout.as_secs()
                        )
                    } else {
                        self.redact(&format!("Provider request failed: {}", err.without_url()))
                    };
                    if transient && attempt + 1 < MAX_ATTEMPTS {
                        tokio::time::sleep(backoff_delay(attempt)).await;
                        attempt += 1;
                        continue;
                    }
                    return Err(last_error);
                }
            };

            let status = response.status();
            if status.is_success() {
                let body: Value = response.json().await.map_err(|e| {
                    self.redact(&format!(
                        "Failed to decode provider JSON response: {}",
                        e.without_url()
                    ))
                })?;
                if let Some(err_msg) = extract_inline_error(&body) {
                    return Err(self.redact(&err_msg));
                }
                if let Some(usage) = extract_openai_usage(&body) {
                    if let Ok(mut guard) = self.last_usage.lock() {
                        *guard = Some(usage);
                    }
                }
                return Ok(body);
            }

            if status == StatusCode::BAD_REQUEST && !adjusted_on_400 {
                let raw_body = response.text().await.unwrap_or_default();
                if maybe_adjust_payload_on_400(&mut payload, status, &raw_body) {
                    adjusted_on_400 = true;
                    continue;
                }
                let advice = failure_advice(status, &raw_body);
                return Err(self.redact(&format!("Provider HTTP {status}. {advice}")));
            }

            let (message, delay) = http_failure(response, attempt).await;
            last_error = self.redact(&message);
            if let Some(delay) = delay.filter(|_| attempt + 1 < MAX_ATTEMPTS) {
                tokio::time::sleep(delay).await;
                attempt += 1;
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
            let payload = self.build_action_payload(req);
            let raw = self.post_chat_completions(&payload).await?;
            parse_action_json(&raw)
        })
    }

    fn test_connection<'a>(&'a self) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(async move {
            // Send a tiny 1x1 PNG so text-only models fail Test Connection immediately
            // instead of passing and failing later with HTTP 404 during desktop runs.
            let data_url = format!("data:image/png;base64,{TEST_PIXEL_PNG_BASE64}");
            let temperature = if is_kimi_model(&self.model) { 1.0 } else { 0.0 };
            let mut payload = json!({
                "model": self.model,
                "temperature": temperature,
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
            if is_ollama_endpoint(&self.base_url) {
                payload["think"] = json!(false);
            }
            if is_openrouter_endpoint(&self.base_url) {
                payload["reasoning"] = json!({ "enabled": false });
            }

            let started = Instant::now();
            let body = self.post_chat_completions_json(&payload).await?;
            has_openai_connection_reply(&body)?;
            let elapsed_ms = started.elapsed().as_millis();
            Ok(format!("Connected (vision OK) to {} in {elapsed_ms}ms", self.model))
        })
    }

    fn last_usage(&self) -> Option<UsageStats> {
        self.last_usage.lock().ok().and_then(|g| g.clone())
    }
}

#[cfg(test)]
mod usage_and_quirk_tests {
    use super::*;

    #[test]
    fn parses_openai_usage_and_cached_tokens() {
        let body = json!({
            "usage": {
                "prompt_tokens": 1200,
                "completion_tokens": 35,
                "prompt_tokens_details": { "cached_tokens": 768 }
            }
        });
        assert_eq!(
            extract_openai_usage(&body),
            Some(UsageStats {
                input_tokens: Some(1200),
                output_tokens: Some(35),
                cached_tokens: Some(768),
            })
        );
        assert_eq!(extract_openai_usage(&json!({})), None);
    }

    #[test]
    fn adjusts_openrouter_mandatory_reasoning_and_strips_ollama_think() {
        let mut or_payload = json!({
            "model": "x",
            "max_tokens": 2048,
            "reasoning": { "enabled": false },
            "prompt_cache_key": "of-123"
        });
        assert!(maybe_adjust_payload_on_400(
            &mut or_payload,
            StatusCode::BAD_REQUEST,
            "Reasoning is mandatory for this endpoint"
        ));
        assert_eq!(or_payload["reasoning"]["effort"], "low");
        assert_eq!(or_payload["reasoning"]["exclude"], true);
        assert_eq!(or_payload["max_tokens"], 4096);

        let mut ollama_payload = json!({
            "model": "qwen2.5vl:7b",
            "think": false
        });
        assert!(maybe_adjust_payload_on_400(
            &mut ollama_payload,
            StatusCode::BAD_REQUEST,
            "unknown field: think"
        ));
        assert!(ollama_payload.get("think").is_none());
    }

    #[test]
    fn applies_kimi_temperature_and_cache_key_rules() {
        let kimi = OpenAiCompatProvider::new(
            "https://openrouter.ai/api/v1",
            Some("sk-test".into()),
            "moonshotai/kimi-k2-vl",
        )
        .unwrap();
        let req = ModelRequest {
            goal: "Open Notepad",
            screenshot_base64: "abc",
            screen_width: 1920,
            screen_height: 1080,
            foreground_title: "Desktop",
            elements: &[],
            history: &[],
            stuck_hint: None,
        };
        let payload = kimi.build_action_payload(&req);
        assert_eq!(payload["temperature"], 1.0);
        assert_eq!(payload["reasoning"]["enabled"], false);
        assert!(payload["prompt_cache_key"]
            .as_str()
            .is_some_and(|k| k.starts_with("of-")));
        assert!(payload.get("think").is_none());

        let ollama = OpenAiCompatProvider::new(
            "http://localhost:11434/v1",
            None,
            "qwen2.5vl:7b",
        )
        .unwrap();
        let local_payload = ollama.build_action_payload(&req);
        assert_eq!(local_payload["temperature"], 0.1);
        assert_eq!(local_payload["think"], false);
        assert!(local_payload.get("reasoning").is_none());
        assert!(local_payload.get("prompt_cache_key").is_none());
    }
}
