use crate::agent::AgentAction;
use crate::providers::openai_compat::validate_base_url;
use crate::providers::prompts::{build_user_prompt, parse_action_json, SYSTEM_PROMPT};
use crate::providers::{
    backoff_delay, http_failure, is_local_host, sensitive_header_value, strip_v1beta_suffix,
    validate_model_id, BoxFuture, ModelRequest, VisionProvider,
};
use serde_json::{json, Value};
use std::fmt;
use std::time::{Duration, Instant};

const MAX_ATTEMPTS: u32 = 3;
const REQUEST_TIMEOUT_SECS: u64 = 60;

pub struct GeminiNativeProvider {
    base_url: String,
    api_key: reqwest::header::HeaderValue,
    model: String,
    client: reqwest::Client,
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
        if url.scheme() != "https" && !(url.scheme() == "http" && is_local_host(&url)) {
            return Err(
                "Use HTTPS for remote Gemini endpoints. HTTP is limited to localhost.".into(),
            );
        }
        let api_key = api_key.into().trim().to_string();
        if api_key.is_empty() {
            return Err("Gemini API key is required".to_string());
        }
        let api_key = sensitive_header_value(&api_key, "Gemini API key")?;
        let model = model.into().trim().trim_start_matches("models/").to_string();
        validate_model_id(&model, "Gemini")?;

        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(REQUEST_TIMEOUT_SECS))
            .build()
            .map_err(|e| format!("Failed to build HTTP client: {e}"))?;

        Ok(Self {
            base_url,
            api_key,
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
        format!("{}/v1beta/models/{}:generateContent", self.base_url, self.model)
    }

    async fn generate_content(&self, payload: &Value) -> Result<String, String> {
        let url = self.endpoint();
        let mut last_error = String::new();

        for attempt in 0..MAX_ATTEMPTS {
            let response = match self
                .client
                .post(&url)
                .header("x-goog-api-key", &self.api_key)
                .json(payload)
                .send()
                .await
            {
                Ok(resp) => resp,
                Err(err) => {
                    let transient = !err.is_timeout() && !err.is_builder();
                    last_error = if err.is_timeout() {
                        format!("Gemini request timed out after {REQUEST_TIMEOUT_SECS}s.")
                    } else {
                        format!("HTTP request to Gemini failed: {}", err.without_url())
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
                let body: Value = response
                    .json()
                    .await
                    .map_err(|e| format!("Failed to decode Gemini JSON response: {}", e.without_url()))?;
                return extract_gemini_text(&body);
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
            let user_prompt = build_user_prompt(req);

            let payload = json!({
                "system_instruction": {
                    "parts": [{ "text": SYSTEM_PROMPT }]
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
                "generationConfig": {
                    "responseMimeType": "application/json",
                    "temperature": 0.0
                }
            });

            let raw = self.generate_content(&payload).await?;
            parse_action_json(&raw)
        })
    }

    fn test_connection<'a>(&'a self) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(async move {
            let payload = json!({
                "contents": [
                    {
                        "role": "user",
                        "parts": [{ "text": "Reply with OK." }]
                    }
                ],
                "generationConfig": {
                    "maxOutputTokens": 128,
                    "temperature": 0.0
                }
            });

            let started = Instant::now();
            let _ = self.generate_content(&payload).await?;
            let elapsed_ms = started.elapsed().as_millis();
            Ok(format!("Connected to {} in {elapsed_ms}ms", self.model))
        })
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
}
