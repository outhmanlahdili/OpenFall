use crate::agent::AgentAction;
use crate::providers::prompts::{build_user_prompt, parse_action_json, SYSTEM_PROMPT};
use crate::providers::{backoff_delay, retry_delay, BoxFuture, ModelRequest, VisionProvider};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

const MAX_ATTEMPTS: u32 = 3;
const REQUEST_TIMEOUT_SECS: u64 = 60;

pub struct OpenAiCompatProvider {
    base_url: String,
    api_key: Option<String>,
    model: String,
    client: reqwest::Client,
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
        format!("{}/chat/completions", self.base_url)
    }

    async fn post_chat_completions(&self, payload: &Value) -> Result<String, String> {
        let url = self.endpoint();
        let mut last_error = String::new();

        for attempt in 0..MAX_ATTEMPTS {
            let mut req = self.client.post(&url).json(payload);
            if let Some(ref key) = self.api_key {
                req = req.bearer_auth(key);
            }

            let response = match req.send().await {
                Ok(resp) => resp,
                Err(err) => {
                    let transient = !err.is_timeout() && !err.is_builder();
                    last_error = format!("Provider request failed: {}", err.without_url());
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
                return extract_openai_message_content(&body);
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

fn extract_openai_message_content(body: &Value) -> Result<String, String> {
    let content = &body["choices"][0]["message"]["content"];
    if let Some(text) = content.as_str() {
        return Ok(text.to_string());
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
        if !out.is_empty() {
            return Ok(out);
        }
    }
    Err("OpenAI-compatible response did not contain choices[0].message.content text".to_string())
}

impl VisionProvider for OpenAiCompatProvider {
    fn next_action<'a>(&'a self, req: &'a ModelRequest<'a>) -> BoxFuture<'a, Result<AgentAction, String>> {
        Box::pin(async move {
            let user_prompt = build_user_prompt(req);
            let data_url = format!("data:image/jpeg;base64,{}", req.screenshot_base64);

            let payload = json!({
                "model": self.model,
                "temperature": 0.1,
                "max_tokens": 512,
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
            let payload = json!({
                "model": self.model,
                "temperature": 0.0,
                "max_tokens": 16,
                "messages": [
                    { "role": "user", "content": "Reply with OK." }
                ]
            });

            let started = Instant::now();
            let _ = self.post_chat_completions(&payload).await?;
            let elapsed_ms = started.elapsed().as_millis();
            Ok(format!("Connected to {} in {elapsed_ms}ms", self.model))
        })
    }
}
