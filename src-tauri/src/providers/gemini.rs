use crate::agent::AgentAction;
use crate::providers::prompts::{build_user_prompt, parse_action_json, SYSTEM_PROMPT};
use crate::providers::{backoff_delay, retry_delay, BoxFuture, ModelRequest, VisionProvider};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

const MAX_ATTEMPTS: u32 = 3;
const REQUEST_TIMEOUT_SECS: u64 = 60;

pub struct GeminiNativeProvider {
    base_url: String,
    api_key: String,
    model: String,
    client: reqwest::Client,
}

impl GeminiNativeProvider {
    pub fn new(
        base_url: impl Into<String>,
        api_key: impl Into<String>,
        model: impl Into<String>,
    ) -> Result<Self, String> {
        let base_url = base_url.into().trim().trim_end_matches('/').to_string();
        if base_url.is_empty() {
            return Err("Gemini base_url must not be empty".to_string());
        }
        let api_key = api_key.into().trim().to_string();
        if api_key.is_empty() {
            return Err("Gemini API key is required".to_string());
        }
        let model = model.into().trim().trim_start_matches("models/").to_string();
        if model.is_empty() {
            return Err("Gemini model must not be empty".to_string());
        }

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
                    last_error = format!("HTTP request to Gemini failed: {}", err.without_url());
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

            let retry_after = response.headers().get(reqwest::header::RETRY_AFTER).cloned();
            let body = response.text().await.unwrap_or_default();
            let advice = match status.as_u16() {
                401 | 403 => "Check your API key and model permissions in Settings.",
                404 => "Check the model name and provider endpoint in Settings.",
                429 => "Rate or quota limit reached. Check provider usage before retrying.",
                500..=599 => "Provider unavailable. Retry later or switch providers.",
                _ => "Check the endpoint and model's vision support in Settings.",
            };
            last_error = format!("Provider HTTP {status}. {advice}");
            if attempt + 1 < MAX_ATTEMPTS {
                let header = retry_after.as_ref().and_then(|v| v.to_str().ok());
                if let Some(delay) = retry_delay(status, header, &body, attempt) {
                    tokio::time::sleep(delay).await;
                    continue;
                }
            }
            return Err(last_error);
        }

        Err(last_error)
    }
}

fn extract_gemini_text(body: &Value) -> Result<String, String> {
    if let Some(parts) = body["candidates"][0]["content"]["parts"].as_array() {
        let mut out = String::new();
        for part in parts {
            if part["thought"] == true {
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

    if let Some(block_reason) = body["promptFeedback"]["blockReason"].as_str() {
        return Err(format!("Gemini blocked the prompt: {block_reason}"));
    }

    Err("Gemini response did not contain candidate text parts".to_string())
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
                    "maxOutputTokens": 16,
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
