pub mod gemini;
pub mod gemini_live;
pub mod openai_compat;
pub mod prompts;

pub use gemini::GeminiNativeProvider;
pub use gemini_live::{GeminiLiveConfig, GeminiLiveProvider};
pub use openai_compat::OpenAiCompatProvider;

use crate::agent::{AgentAction, StepRecord};
use crate::uia::UiElement;
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    GeminiNative,
    OpenaiCompatible,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderPreset {
    pub id: String,
    pub name: String,
    pub kind: ProviderKind,
    pub base_url: String,
    pub default_model: String,
    pub tier_badge: String,
    pub supports_vision: bool,
    pub supports_live_audio: bool,
    pub notes: String,
}

pub struct ModelRequest<'a> {
    pub goal: &'a str,
    pub screenshot_base64: &'a str,
    pub screen_width: u32,
    pub screen_height: u32,
    pub foreground_title: &'a str,
    pub elements: &'a [UiElement],
    pub history: &'a [StepRecord],
    pub stuck_hint: Option<&'a str>,
}

pub trait VisionProvider: Send + Sync {
    fn next_action<'a>(
        &'a self,
        req: &'a ModelRequest<'a>,
    ) -> BoxFuture<'a, Result<AgentAction, String>>;

    fn test_connection<'a>(&'a self) -> BoxFuture<'a, Result<String, String>>;

    /// Called when a task finishes (normally or aborted) so stateful streaming
    /// providers can discard pending tool calls or stale buffered frames.
    fn end_task<'a>(&'a self, _aborted: bool) -> BoxFuture<'a, ()> {
        Box::pin(async {})
    }
}

pub fn build_provider(
    preset: &ProviderPreset,
    api_key: Option<String>,
    model_override: Option<String>,
    base_url_override: Option<String>,
) -> Result<Arc<dyn VisionProvider>, String> {
    let base_url = base_url_override
        .map(|u| u.trim().to_string())
        .filter(|u| !u.is_empty())
        .unwrap_or_else(|| preset.base_url.clone());

    let model = model_override
        .map(|m| m.trim().to_string())
        .filter(|m| !m.is_empty())
        .unwrap_or_else(|| preset.default_model.clone());

    match preset.kind {
        ProviderKind::GeminiNative => {
            let key = api_key
                .filter(|k| !k.trim().is_empty())
                .ok_or_else(|| format!("API key required for provider '{}'", preset.id))?;
            if preset.id == "gemini-live" || model.to_lowercase().contains("live") {
                Ok(Arc::new(GeminiLiveProvider::new(&base_url, key, model)?))
            } else {
                Ok(Arc::new(GeminiNativeProvider::new(base_url, key, model)?))
            }
        }
        ProviderKind::OpenaiCompatible => {
            Ok(Arc::new(OpenAiCompatProvider::new(base_url, api_key, model)?))
        }
    }
}

async fn http_failure(response: reqwest::Response, attempt: u32) -> (String, Option<Duration>) {
    let status = response.status();
    let retry_after = response.headers().get(reqwest::header::RETRY_AFTER).cloned();
    let body = if matches!(status.as_u16(), 400 | 404 | 422 | 429) {
        response.text().await.unwrap_or_default()
    } else {
        String::new()
    };
    let advice = failure_advice(status, &body);
    let header = retry_after.as_ref().and_then(|v| v.to_str().ok());
    let delay = retry_delay(status, header, &body, attempt);
    (format!("Provider HTTP {status}. {advice}"), delay)
}

fn failure_advice(status: StatusCode, body: &str) -> &'static str {
    let lower = body.to_ascii_lowercase();
    let image_unsupported = matches!(status.as_u16(), 400 | 404 | 422)
        && [
            "image input",
            "does not support image",
            "images are not supported",
            "support vision",
            "multimodal",
            "image_url",
            "modality",
        ]
        .iter()
        .any(|needle| lower.contains(needle));
    if image_unsupported {
        return "This model does not support image/vision input. Choose a vision model in Settings (for OpenRouter, try nvidia/nemotron-3.5-super-vl:free or openrouter/free).";
    }
    match status.as_u16() {
        401 | 403 => "Check your API key and model permissions in Settings.",
        404 => "Check the model name and provider endpoint in Settings.",
        429 => "Rate or quota limit reached. Check provider usage before retrying.",
        500..=599 => "Provider unavailable. Retry later or switch providers.",
        _ => "Check the endpoint and model's vision support in Settings.",
    }
}

// Never retry before the server's deadline or block desktop control for long waits.
fn retry_delay(status: StatusCode, retry_after: Option<&str>, body: &str, attempt: u32) -> Option<Duration> {
    if status != StatusCode::TOO_MANY_REQUESTS && !status.is_server_error() {
        return None;
    }
    let lower = body.to_ascii_lowercase();
    if ["insufficient_quota", "limit: 0", "perday", "daily quota"]
        .iter().any(|s| lower.contains(s))
    {
        return None;
    }
    // Gemini may supply google.rpc.RetryInfo only in the response body.
    let json = serde_json::from_str::<serde_json::Value>(body).ok();
    let server_delay = json.as_ref()
        .and_then(|v| v["error"]["details"].as_array())
        .and_then(|details| details.iter().find_map(|d| d.get("retryDelay")));
    let minimum = match server_delay {
        Some(value) => {
            let seconds = value.as_str()?.strip_suffix('s')?.parse::<f64>().ok()?;
            if !(0.0..=5.0).contains(&seconds) {
                return None;
            }
            Duration::from_secs_f64(seconds).max(backoff_delay(attempt))
        }
        None => backoff_delay(attempt),
    };
    match retry_after {
        Some(value) => value.trim().parse::<u64>().ok()
            .filter(|secs| *secs <= 5)
            .map(|secs| Duration::from_secs(secs).max(minimum)),
        None => Some(minimum),
    }
}

#[test]
fn respects_limits_and_quota() {
    let status = StatusCode::TOO_MANY_REQUESTS;
    assert_eq!(retry_delay(status, Some("2"), "", 0), Some(Duration::from_secs(2)));
    assert_eq!(retry_delay(status, Some("60"), "", 0), None);
    let body = r#"{"error":{"details":[{"retryDelay":"2.5s"}]}}"#;
    assert_eq!(retry_delay(status, Some("1"), body, 0), Some(Duration::from_millis(2500)));
    assert_eq!(retry_delay(status, None, &body.replace("2.5s", "30s"), 0), None);
    assert_eq!(retry_delay(status, None, "insufficient_quota", 0), None);
    assert_eq!(retry_delay(StatusCode::UNAUTHORIZED, None, "", 0), None);
    assert!(failure_advice(
        StatusCode::NOT_FOUND,
        r#"{"error":{"message":"No endpoints found that support image input"}}"#
    )
    .contains("does not support image/vision input"));
}

pub(crate) fn backoff_delay(attempt: u32) -> Duration {
    Duration::from_millis(500u64.saturating_mul(1u64 << attempt.min(4)))
}

pub fn default_presets() -> Vec<ProviderPreset> {
    vec![
        ProviderPreset {
            id: "gemini-live".into(),
            name: "Google Gemini Live 1 (Audio + Vision)".into(),
            kind: ProviderKind::GeminiNative,
            base_url: "https://generativelanguage.googleapis.com".into(),
            default_model: "gemini-live-1".into(),
            tier_badge: "Real-time WS".into(),
            supports_vision: true,
            supports_live_audio: true,
            notes: "Latest Gemini Live model for bidirectional audio and screen streaming.".into(),
        },
        ProviderPreset {
            id: "gemini-flash".into(),
            name: "Google Gemini 2.5 Flash".into(),
            kind: ProviderKind::GeminiNative,
            base_url: "https://generativelanguage.googleapis.com".into(),
            default_model: "gemini-2.5-flash".into(),
            tier_badge: "Free tier".into(),
            supports_vision: true,
            supports_live_audio: true,
            notes: "Fast REST vision fallback with structured JSON tool calls.".into(),
        },
        ProviderPreset {
            id: "openrouter-free".into(),
            name: "OpenRouter Free Models".into(),
            kind: ProviderKind::OpenaiCompatible,
            base_url: "https://openrouter.ai/api/v1".into(),
            default_model: "nvidia/nemotron-3.5-super-vl:free".into(),
            tier_badge: "Free".into(),
            supports_vision: true,
            supports_live_audio: false,
            notes: "Free open-weight vision models (or use openrouter/free auto-router).".into(),
        },
        ProviderPreset {
            id: "groq-whisper".into(),
            name: "Groq (Whisper STT + Fast LLM)".into(),
            kind: ProviderKind::OpenaiCompatible,
            base_url: "https://api.groq.com/openai/v1".into(),
            default_model: "whisper-large-v3-turbo".into(),
            tier_badge: "Free tier".into(),
            supports_vision: false,
            supports_live_audio: false,
            notes: "Ultra-fast Push-to-Talk voice transcription.".into(),
        },
        ProviderPreset {
            id: "ollama-local".into(),
            name: "Ollama (Local)".into(),
            kind: ProviderKind::OpenaiCompatible,
            base_url: "http://localhost:11434/v1".into(),
            default_model: "qwen2.5vl:7b".into(),
            tier_badge: "100% Local".into(),
            supports_vision: true,
            supports_live_audio: false,
            notes: "Private offline computer use. No API key needed.".into(),
        },
        ProviderPreset {
            id: "custom-openai".into(),
            name: "Custom OpenAI-Compatible".into(),
            kind: ProviderKind::OpenaiCompatible,
            base_url: "http://localhost:8080/v1".into(),
            default_model: "gpt-4o-mini".into(),
            tier_badge: "Custom".into(),
            supports_vision: true,
            supports_live_audio: false,
            notes: "Connect any OpenAI-compatible vision endpoint (LM Studio, vLLM, etc.).".into(),
        },
    ]
}
