use crate::agent::AgentAction;
use crate::providers::openai_compat::validate_base_url;
use crate::providers::prompts::{build_rest_system_prompt, build_user_prompt, parse_action_json};
use crate::providers::{
    backoff_delay, http_failure, is_local_url, redact_secret, request_timeout_for,
    sensitive_header_value, shared_http_client, strip_v1beta_suffix, validate_model_id,
    BoxFuture, ModelRequest, UsageStats, VisionProvider,
};
use reqwest::StatusCode;
use serde_json::{json, Value};
use std::fmt;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const MAX_ATTEMPTS: u32 = 3;

pub struct GeminiNativeProvider {
    base_url: String,
    api_key_raw: String,
    api_key: reqwest::header::HeaderValue,
    model: String,
    timeout: Duration,
    last_usage: Mutex<Option<UsageStats>>,
}

impl fmt::Debug for GeminiNativeProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GeminiNativeProvider")
            .field("base_url", &self.base_url)
            .field("api_key", &"[REDACTED]")
            .field("model", &self.model)
            .finish()
    }
}

/// Returns per-model `thinkingConfig` suppression settings for Gemini models that support them.
pub(crate) fn thinking_config_for_model(model: &str) -> Option<Value> {
    let lower = model.trim().to_ascii_lowercase();
    if lower.contains("2.5-flash") || lower.contains("2.5-pro") {
        return Some(json!({ "thinkingBudget": 0 }));
    }
    if (lower.contains("gemini-3") || lower.starts_with("3.")) && lower.contains("flash") {
        return Some(json!({ "thinkingLevel": "minimal" }));
    }
    None
}

/// Strips unsupported `thinkingConfig` or `temperature` from `generationConfig` on HTTP 400.
/// Returns `true` if the payload was modified and should be retried once.
pub(crate) fn maybe_strip_unsupported_config(
    payload: &mut Value,
    status: StatusCode,
    error_body: &str,
) -> bool {
    if status != StatusCode::BAD_REQUEST {
        return false;
    }
    let Some(gen_cfg) = payload
        .get_mut("generationConfig")
        .and_then(Value::as_object_mut)
    else {
        return false;
    };
    let lower = error_body.to_ascii_lowercase();
    let mut changed = false;
    let mentions_thinking = lower.contains("thinkingconfig")
        || lower.contains("thinking_config")
        || lower.contains("thinking budget")
        || lower.contains("thinking level")
        || lower.contains("thinking");
    if mentions_thinking && gen_cfg.remove("thinkingConfig").is_some() {
        changed = true;
    }
    if lower.contains("temperature") && gen_cfg.remove("temperature").is_some() {
        changed = true;
    }
    // Generic unknown-field rejection on thinkingConfig
    if !changed
        && (lower.contains("unknown name") || lower.contains("invalid json payload"))
        && gen_cfg.remove("thinkingConfig").is_some()
    {
        changed = true;
    }
    changed
}

/// Parses Gemini `usageMetadata` into [`UsageStats`].
pub(crate) fn extract_gemini_usage(body: &Value) -> Option<UsageStats> {
    let meta = body.get("usageMetadata")?;
    let input_tokens = meta["promptTokenCount"]
        .as_u64()
        .and_then(|v| u32::try_from(v).ok());
    let output_tokens = meta["candidatesTokenCount"]
        .as_u64()
        .and_then(|v| u32::try_from(v).ok());
    let cached_tokens = meta["cachedContentTokenCount"]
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

impl GeminiNativeProvider {
    pub fn new(
        base_url: impl Into<String>,
        api_key: impl Into<String>,
        model: impl Into<String>,
    ) -> Result<Self, String> {
        let base_url = strip_v1beta_suffix(&base_url.into());
        if base_url.is_empty() {
            return Err("Gemini base_url must not be empty".to_string());
        }
        let url = validate_base_url(&base_url)?;
        if url.scheme() != "https" && !(url.scheme() == "http" && is_local_url(&url)) {
            return Err(
                "Use HTTPS for remote Gemini endpoints. HTTP is limited to localhost.".into(),
            );
        }
        let api_key_raw = api_key.into().trim().to_string();
        if api_key_raw.is_empty() {
            return Err("Gemini API key is required".to_string());
        }
        let api_key = sensitive_header_value(&api_key_raw, "Gemini API key")?;
        let model = model.into().trim().trim_start_matches("models/").to_string();
        validate_model_id(&model, "Gemini")?;
        let timeout = request_timeout_for(&base_url);

        Ok(Self {
            base_url,
            api_key_raw,
            api_key,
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
        format!("{}/v1beta/models/{}:generateContent", self.base_url, self.model)
    }

    pub(crate) fn build_action_payload(&self, req: &ModelRequest<'_>) -> Value {
        let user_prompt = build_user_prompt(req);
        let system_prompt = build_rest_system_prompt(req.goal, req.foreground_title);
        let mut gen_cfg = json!({
            "responseMimeType": "application/json",
            "temperature": 0.0
        });
        if let Some(thinking_cfg) = thinking_config_for_model(&self.model) {
            gen_cfg["thinkingConfig"] = thinking_cfg;
        }
        json!({
            "system_instruction": {
                "parts": [{ "text": system_prompt }]
            },
            "contents": [
                {
                    "role": "user",
                    "parts": [
                        { "text": user_prompt },
                        {
                            "inline_data": {
                                "mime_type": "image/jpeg",
                                "data": req.screenshot_base64
                            }
                        }
                    ]
                }
            ],
            "generationConfig": gen_cfg
        })
    }

    async fn generate_content(&self, initial_payload: &Value) -> Result<String, String> {
        let url = self.endpoint();
        let client = shared_http_client();
        let mut payload = initial_payload.clone();
        let mut stripped_config = false;
        let mut last_error = String::new();
        let mut attempt = 0u32;

        while attempt < MAX_ATTEMPTS {
            let response = match client
                .post(&url)
                .timeout(self.timeout)
                .header("x-goog-api-key", &self.api_key)
                .json(&payload)
                .send()
                .await
            {
                Ok(resp) => resp,
                Err(err) => {
                    let transient = !err.is_timeout() && !err.is_builder();
                    last_error = if err.is_timeout() {
                        format!(
                            "Gemini request timed out after {}s.",
                            self.timeout.as_secs()
                        )
                    } else {
                        redact_secret(
                            &format!("HTTP request to Gemini failed: {}", err.without_url()),
                            &self.api_key_raw,
                        )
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
                    redact_secret(
                        &format!("Failed to decode Gemini JSON response: {}", e.without_url()),
                        &self.api_key_raw,
                    )
                })?;
                if let Some(usage) = extract_gemini_usage(&body) {
                    if let Ok(mut guard) = self.last_usage.lock() {
                        *guard = Some(usage);
                    }
                }
                return extract_gemini_text(&body);
            }

            if status == StatusCode::BAD_REQUEST && !stripped_config {
                let raw_body = response.text().await.unwrap_or_default();
                if maybe_strip_unsupported_config(&mut payload, status, &raw_body) {
                    stripped_config = true;
                    continue;
                }
                let advice = crate::providers::failure_advice(status, &raw_body);
                return Err(redact_secret(
                    &format!("Provider HTTP {status}. {advice}"),
                    &self.api_key_raw,
                ));
            }

            let (message, delay) = http_failure(response, attempt).await;
            last_error = redact_secret(&message, &self.api_key_raw);
            if let Some(delay) = delay.filter(|_| attempt + 1 < MAX_ATTEMPTS) {
                tokio::time::sleep(delay).await;
                attempt += 1;
                continue;
            }
            return Err(last_error);
        }

        Err(last_error)
    }
}

fn extract_gemini_text(body: &Value) -> Result<String, String> {
    let mut saw_thought = false;
    if let Some(parts) = body["candidates"][0]["content"]["parts"].as_array() {
        let mut out = String::new();
        for part in parts {
            if part["thought"] == true {
                saw_thought = true;
                continue;
            }
            if let Some(text) = part["text"].as_str() {
                out.push_str(text);
            }
        }
        if !out.is_empty() {
            return Ok(out);
        }
    }

    if body["promptFeedback"]["blockReason"].is_string() {
        return Err("Gemini blocked this request. Review the goal and visible content.".into());
    }

    if let Some(reason) = body["candidates"][0]["finishReason"].as_str() {
        if matches!(
            reason,
            "SAFETY" | "RECITATION" | "PROHIBITED_CONTENT" | "BLOCKLIST" | "SPII"
        ) {
            return Err(format!(
                "Gemini blocked this response (finishReason: {reason}). Review the goal and visible content."
            ));
        }
        if reason == "MAX_TOKENS" && saw_thought {
            return Err(
                "Failed to parse valid AgentAction JSON: Gemini hit max_tokens during thinking before emitting output text"
                    .to_string(),
            );
        }
    }

    Err(
        "Failed to parse valid AgentAction JSON: Gemini response did not contain candidate text parts"
            .to_string(),
    )
}

impl VisionProvider for GeminiNativeProvider {
    fn next_action<'a>(&'a self, req: &'a ModelRequest<'a>) -> BoxFuture<'a, Result<AgentAction, String>> {
        Box::pin(async move {
            let payload = self.build_action_payload(req);
            let raw = self.generate_content(&payload).await?;
            parse_action_json(&raw)
        })
    }

    fn test_connection<'a>(&'a self) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(async move {
            let mut gen_cfg = json!({
                "maxOutputTokens": 128,
                "temperature": 0.0
            });
            if let Some(thinking_cfg) = thinking_config_for_model(&self.model) {
                gen_cfg["thinkingConfig"] = thinking_cfg;
            }
            let payload = json!({
                "contents": [
                    {
                        "role": "user",
                        "parts": [{ "text": "Reply with OK." }]
                    }
                ],
                "generationConfig": gen_cfg
            });

            let started = Instant::now();
            let _ = self.generate_content(&payload).await?;
            let elapsed_ms = started.elapsed().as_millis();
            Ok(format!("Connected to {} in {elapsed_ms}ms", self.model))
        })
    }

    fn last_usage(&self) -> Option<UsageStats> {
        self.last_usage.lock().ok().and_then(|g| g.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_base_url_and_redacts_debug() {
        let host = "example.org";
        for bad in [
            format!("http://{host}"),
            format!("https://{host}?key=secret"),
            format!("https://user:pass@{host}"),
        ] {
            let err = GeminiNativeProvider::new(bad, "AIzaSecretKey", "gemini-2.5-flash")
                .unwrap_err();
            assert!(!err.contains("AIzaSecretKey"));
        }

        let provider = GeminiNativeProvider::new(
            "https://generativelanguage.googleapis.com",
            "AIzaSecretKey",
            "gemini-2.5-flash",
        )
        .expect("valid https url should succeed");
        let dbg = format!("{provider:?}");
        assert!(!dbg.contains("AIzaSecretKey"));
        assert!(dbg.contains("[REDACTED]"));

        assert!(GeminiNativeProvider::new(
            "http://localhost:8080",
            "AIzaSecretKey",
            "gemini-2.5-flash",
        )
        .is_ok());
    }

    #[test]
    fn empty_gemini_candidates_returns_recoverable_parse_error() {
        let empty = json!({"candidates": [{"content": {"parts": []}}]});
        let err = extract_gemini_text(&empty).unwrap_err();
        assert!(err.contains("Failed to parse valid AgentAction JSON"));

        let blocked = json!({"promptFeedback": {"blockReason": "SAFETY"}});
        let blocked_err = extract_gemini_text(&blocked).unwrap_err();
        assert!(blocked_err.contains("blocked"));
        assert!(!blocked_err.contains("Failed to parse valid AgentAction JSON"));

        let finish_blocked = json!({"candidates": [{"finishReason": "SAFETY", "content": {"parts": []}}]});
        let finish_blocked_err = extract_gemini_text(&finish_blocked).unwrap_err();
        assert!(finish_blocked_err.contains("SAFETY"));
        assert!(!finish_blocked_err.contains("Failed to parse valid AgentAction JSON"));

        let thought_truncated = json!({
            "candidates": [{
                "finishReason": "MAX_TOKENS",
                "content": {"parts": [{"thought": true, "text": "thinking..."}]}
            }]
        });
        assert!(extract_gemini_text(&thought_truncated)
            .unwrap_err()
            .contains("max_tokens during thinking"));
    }

    #[test]
    fn strips_v1beta_and_rejects_bad_model_names() {
        let p = GeminiNativeProvider::new(
            "https://generativelanguage.googleapis.com/v1beta/",
            "AIzaSecretKey",
            "models/gemini-2.5-flash",
        )
        .unwrap();
        assert_eq!(p.base_url(), "https://generativelanguage.googleapis.com");
        assert_eq!(p.model(), "gemini-2.5-flash");
        assert!(GeminiNativeProvider::new(
            "https://generativelanguage.googleapis.com",
            "AIzaSecretKey",
            "gemini-2.5-flash?key=leak",
        )
        .is_err());
    }

    #[test]
    fn thinking_config_and_400_strip_retry_logic() {
        assert_eq!(
            thinking_config_for_model("gemini-2.5-flash"),
            Some(json!({ "thinkingBudget": 0 }))
        );
        assert_eq!(
            thinking_config_for_model("gemini-2.5-pro-preview"),
            Some(json!({ "thinkingBudget": 0 }))
        );
        assert_eq!(
            thinking_config_for_model("gemini-3.1-flash-lite"),
            Some(json!({ "thinkingLevel": "minimal" }))
        );
        assert_eq!(thinking_config_for_model("gemini-2.0-flash"), None);

        let mut payload = json!({
            "generationConfig": {
                "temperature": 0.0,
                "responseMimeType": "application/json",
                "thinkingConfig": { "thinkingBudget": 0 }
            }
        });
        assert!(maybe_strip_unsupported_config(
            &mut payload,
            StatusCode::BAD_REQUEST,
            r#"{"error":{"message":"Invalid value at thinkingConfig: thinking budget cannot be 0"}}"#
        ));
        assert!(payload["generationConfig"].get("thinkingConfig").is_none());
        assert!(payload["generationConfig"].get("temperature").is_some());
        assert!(!maybe_strip_unsupported_config(
            &mut payload,
            StatusCode::BAD_REQUEST,
            "thinkingConfig unsupported"
        ));

        assert!(maybe_strip_unsupported_config(
            &mut payload,
            StatusCode::BAD_REQUEST,
            "temperature is not supported for this model"
        ));
        assert!(payload["generationConfig"].get("temperature").is_none());
    }

    #[test]
    fn parses_gemini_usage_metadata() {
        let body = json!({
            "usageMetadata": {
                "promptTokenCount": 900,
                "candidatesTokenCount": 42,
                "cachedContentTokenCount": 512
            }
        });
        assert_eq!(
            extract_gemini_usage(&body),
            Some(UsageStats {
                input_tokens: Some(900),
                output_tokens: Some(42),
                cached_tokens: Some(512),
            })
        );
        assert_eq!(extract_gemini_usage(&json!({})), None);
    }
}
