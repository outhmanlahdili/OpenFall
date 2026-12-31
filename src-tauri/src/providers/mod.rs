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
use std::sync::{Arc, OnceLock};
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelOption {
    pub id: String,
    pub label: String,
    pub is_free: bool,
    pub supports_vision: bool,
}

/// Token usage and prompt-cache statistics reported by providers.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageStats {
    pub input_tokens: Option<u32>,
    pub output_tokens: Option<u32>,
    pub cached_tokens: Option<u32>,
}

/// Process-wide pooled HTTP client with redirects disabled and keepalive enabled.
///
/// Individual requests supply their own timeout via [`request_timeout_for`] so
/// local inference endpoints (e.g. Ollama) can take longer than cloud calls.
pub fn shared_http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(10))
            .pool_idle_timeout(Duration::from_secs(120))
            .tcp_keepalive(Duration::from_secs(60))
            .build()
            .expect("failed to build shared reqwest client")
    })
}

/// Returns true if `url` targets a local host (`localhost`, `127.0.0.1`, `[::1]`, `0.0.0.0`,
/// or any loopback IP address). Accepts full URLs or bare `host[:port]` strings.
pub fn is_local_host(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return false;
    }
    let candidate = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("http://{trimmed}")
    };
    let Ok(parsed) = reqwest::Url::parse(&candidate) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let host_lower = host.to_ascii_lowercase();
    if host_lower == "localhost" || host_lower == "0.0.0.0" {
        return true;
    }
    let bare = host_lower.trim_matches(['[', ']']);
    bare.parse::<std::net::IpAddr>()
        .is_ok_and(|ip| ip.is_loopback() || ip.is_unspecified())
}

/// Returns the per-request timeout appropriate for `base_url`:
/// 180s for local inference servers (CPU/small-GPU vision prefill), 60s for cloud APIs.
pub fn request_timeout_for(base_url: &str) -> Duration {
    if is_local_host(base_url) {
        Duration::from_secs(180)
    } else {
        Duration::from_secs(60)
    }
}

/// Computes a deterministic, opaque, PII-free hex cache key (prefixed `of-`)
/// using two independent 64-bit FNV-1a passes over `seed`.
pub fn prompt_cache_key(seed: &str) -> String {
    fn fnv1a_64(mut hash: u64, bytes: &[u8]) -> u64 {
        const PRIME: u64 = 0x0000_0100_0000_01b3;
        for &b in bytes {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(PRIME);
        }
        hash
    }
    let bytes = seed.as_bytes();
    let len_bytes = (bytes.len() as u64).to_le_bytes();
    let h1 = fnv1a_64(0xcbf2_9ce4_8422_2325, &len_bytes);
    let h1 = fnv1a_64(h1, bytes);
    let h2 = fnv1a_64(0x9e37_79b9_7f4a_7c15, bytes);
    let h2 = fnv1a_64(h2, &len_bytes);
    format!("of-{h1:016x}{h2:016x}")
}

pub(crate) fn redact_secret(text: &str, secret: &str) -> String {
    let trimmed = secret.trim();
    if trimmed.is_empty() {
        return text.to_string();
    }
    text.replace(trimmed, "<REDACTED>")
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

    /// Returns token usage statistics from the most recent successful model call, if reported.
    fn last_usage(&self) -> Option<UsageStats> {
        None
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
    let body = if matches!(status.as_u16(), 400 | 404 | 422 | 429 | 503) {
        response.text().await.unwrap_or_default()
    } else {
        String::new()
    };
    let header = retry_after.as_ref().and_then(|v| v.to_str().ok());
    let advice = failure_advice(status, &body);
    let delay = retry_delay(status, header, &body, attempt);
    let cooldown = if delay.is_none() && matches!(status.as_u16(), 429 | 503) {
        extract_cooldown_secs(header, &body)
            .map(|secs| format!(" Retry after ~{secs}s."))
            .unwrap_or_default()
    } else {
        String::new()
    };
    (format!("Provider HTTP {status}. {advice}{cooldown}"), delay)
}

pub(crate) fn is_quota_exhausted_body(body: &str) -> bool {
    let lower = body.to_ascii_lowercase();
    [
        "insufficient_quota",
        "limit: 0",
        "perday",
        "daily quota",
        "exceeded your current quota",
    ]
    .iter()
    .any(|s| lower.contains(s))
}

pub(crate) fn extract_cooldown_secs(retry_after: Option<&str>, body: &str) -> Option<u64> {
    if let Some(secs) = retry_after
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|s| s.is_finite() && *s > 0.0)
    {
        return Some(secs.ceil() as u64);
    }
    let json = serde_json::from_str::<serde_json::Value>(body).ok()?;
    let raw = json["error"]["details"]
        .as_array()?
        .iter()
        .find_map(|d| d.get("retryDelay"))?
        .as_str()?
        .strip_suffix('s')?;
    let secs = raw.parse::<f64>().ok()?;
    (secs.is_finite() && secs > 0.0).then_some(secs.ceil() as u64)
}

pub(crate) fn failure_advice(status: StatusCode, body: &str) -> &'static str {
    let lower = body.to_ascii_lowercase();
    let image_unsupported = matches!(status.as_u16(), 400 | 404 | 422)
        && [
            "image input",
            "does not support image",
            "images are not supported",
            "image_url is not supported",
            "support vision",
            "does not support vision",
            "vision is not enabled",
            "cannot process images",
            "not a multimodal",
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
        429 if is_quota_exhausted_body(&lower) => {
            "API quota exhausted. Wait for quota reset, check billing, or switch providers."
        }
        429 => "Rate or quota limit reached. Check provider usage before retrying.",
        503 | 529 => "Provider is temporarily overloaded. Retry shortly or switch providers.",
        500..=599 => "Provider unavailable. Retry later or switch providers.",
        _ => "Check the endpoint and model's vision support in Settings.",
    }
}

// Never retry before the server's deadline or block desktop control for long waits.
fn retry_delay(status: StatusCode, retry_after: Option<&str>, body: &str, attempt: u32) -> Option<Duration> {
    if status != StatusCode::TOO_MANY_REQUESTS && !status.is_server_error() {
        return None;
    }
    if is_quota_exhausted_body(body) {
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

fn clean_openrouter_label(raw_name: Option<&str>, id: &str) -> String {
    match raw_name.map(str::trim).filter(|s| !s.is_empty()) {
        Some(name) => name.strip_suffix(" (free)").unwrap_or(name).to_string(),
        None => id.to_string(),
    }
}

fn is_zero_price(raw: Option<&str>) -> bool {
    raw.and_then(|s| s.trim().parse::<f64>().ok())
        .is_some_and(|v| v == 0.0)
}

pub(crate) fn sensitive_header_value(raw: &str, label: &str) -> Result<reqwest::header::HeaderValue, String> {
    let mut val = reqwest::header::HeaderValue::from_str(raw)
        .map_err(|_| format!("Invalid characters in {label}"))?;
    val.set_sensitive(true);
    Ok(val)
}

pub(crate) fn validate_model_id(model: &str, label: &str) -> Result<(), String> {
    if model.is_empty() {
        return Err(format!("{label} model must not be empty"));
    }
    if model
        .chars()
        .any(|c| c.is_whitespace() || matches!(c, '/' | '\\' | '?' | '#'))
    {
        return Err(format!(
            "{label} model name contains invalid characters (spaces, slashes, '?', or '#')."
        ));
    }
    Ok(())
}

pub(crate) fn strip_v1beta_suffix(base_url: &str) -> String {
    let trimmed = base_url.trim().trim_end_matches('/');
    trimmed
        .strip_suffix("/v1beta")
        .unwrap_or(trimmed)
        .trim_end_matches('/')
        .to_string()
}

pub(crate) fn is_local_url(url: &reqwest::Url) -> bool {
    url.host_str().is_some_and(|host| {
        host.eq_ignore_ascii_case("localhost")
            || host
                .trim_matches(['[', ']'])
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback())
    })
}

pub(crate) fn parse_openrouter_models(body: &serde_json::Value) -> Vec<ModelOption> {
    let mut out = vec![ModelOption {
        id: "openrouter/free".into(),
        label: "OpenRouter Free Auto-Router".into(),
        is_free: true,
        supports_vision: true,
    }];
    if let Some(items) = body["data"].as_array() {
        for item in items {
            let Some(id) = item["id"].as_str().map(str::trim).filter(|s| !s.is_empty()) else {
                continue;
            };
            if id == "openrouter/free" {
                continue;
            }
            let input_modalities = item["architecture"]["input_modalities"].as_array();
            let modality = item["architecture"]["modality"].as_str().unwrap_or("");
            let has_image = input_modalities.is_some_and(|mods| {
                mods.iter().any(|m| m.as_str() == Some("image"))
            }) || modality.split("->").next().is_some_and(|inp| inp.contains("image"));
            if !has_image {
                continue;
            }
            let is_free = id.ends_with(":free")
                || (is_zero_price(item["pricing"]["prompt"].as_str())
                    && is_zero_price(item["pricing"]["completion"].as_str()));
            let label = clean_openrouter_label(item["name"].as_str(), id);
            out.push(ModelOption {
                id: id.to_string(),
                label,
                is_free,
                supports_vision: true,
            });
        }
    }
    out[1..].sort_by(|a, b| {
        b.is_free
            .cmp(&a.is_free)
            .then_with(|| a.label.to_ascii_lowercase().cmp(&b.label.to_ascii_lowercase()))
    });
    out.truncate(150);
    out
}

pub(crate) fn parse_gemini_models(body: &serde_json::Value) -> Vec<ModelOption> {
    let mut out = Vec::new();
    if let Some(items) = body["models"].as_array() {
        for item in items {
            let Some(raw_name) = item["name"].as_str() else {
                continue;
            };
            let id = raw_name.trim_start_matches("models/").trim();
            if id.is_empty() || !id.to_ascii_lowercase().contains("gemini") {
                continue;
            }
            let methods = item["supportedGenerationMethods"].as_array();
            let usable = methods.is_some_and(|arr| {
                arr.iter().any(|m| {
                    matches!(m.as_str(), Some("generateContent" | "bidiGenerateContent"))
                })
            });
            if !usable {
                continue;
            }
            let lower = id.to_ascii_lowercase();
            if lower.contains("embedding") || lower.contains("tts") || lower.contains("imagen") {
                continue;
            }
            let label = item["displayName"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(id)
                .to_string();
            out.push(ModelOption {
                id: id.to_string(),
                label,
                is_free: true,
                supports_vision: true,
            });
        }
    }
    out.sort_by(|a, b| {
        let rank = |m: &ModelOption| {
            let l = m.id.to_ascii_lowercase();
            if l == "gemini-live-1" {
                0
            } else if l.contains("live") {
                1
            } else if l == "gemini-2.5-flash" {
                2
            } else if l.contains("flash") {
                3
            } else {
                4
            }
        };
        rank(a).cmp(&rank(b)).then_with(|| a.id.cmp(&b.id))
    });
    out.truncate(100);
    out
}

pub(crate) fn parse_ollama_models(body: &serde_json::Value) -> Vec<ModelOption> {
    let mut out = Vec::new();
    if let Some(items) = body["models"].as_array() {
        for item in items {
            let Some(id) = item["name"].as_str().map(str::trim).filter(|s| !s.is_empty()) else {
                continue;
            };
            let lower = id.to_ascii_lowercase();
            let likely_vision = ["vl", "vision", "llava", "gemma3", "minicpm", "pixtral", "moondream"]
                .iter()
                .any(|k| lower.contains(k));
            out.push(ModelOption {
                id: id.to_string(),
                label: id.to_string(),
                is_free: true,
                supports_vision: likely_vision,
            });
        }
    }
    out.sort_by(|a, b| b.supports_vision.cmp(&a.supports_vision).then_with(|| a.id.cmp(&b.id)));
    out
}

pub(crate) fn parse_openai_models(body: &serde_json::Value) -> Vec<ModelOption> {
    let mut out = Vec::new();
    if let Some(items) = body["data"].as_array() {
        for item in items {
            let Some(id) = item["id"].as_str().map(str::trim).filter(|s| !s.is_empty()) else {
                continue;
            };
            out.push(ModelOption {
                id: id.to_string(),
                label: id.to_string(),
                is_free: id.ends_with(":free"),
                supports_vision: true,
            });
        }
    }
    out.sort_by(|a, b| b.is_free.cmp(&a.is_free).then_with(|| a.id.cmp(&b.id)));
    out.truncate(150);
    out
}

pub async fn fetch_provider_models(
    preset: &ProviderPreset,
    api_key: Option<String>,
    base_url_override: Option<String>,
) -> Result<Vec<ModelOption>, String> {
    let base_url = base_url_override
        .map(|u| u.trim().trim_end_matches('/').to_string())
        .filter(|u| !u.is_empty())
        .unwrap_or_else(|| preset.base_url.trim_end_matches('/').to_string());

    if preset.id == "groq-whisper" {
        return Ok(vec![
            ModelOption {
                id: "whisper-large-v3-turbo".into(),
                label: "Whisper Large v3 Turbo".into(),
                is_free: true,
                supports_vision: false,
            },
            ModelOption {
                id: "whisper-large-v3".into(),
                label: "Whisper Large v3".into(),
                is_free: true,
                supports_vision: false,
            },
        ]);
    }

    let client = shared_http_client();
    let list_timeout = Duration::from_secs(12);

    if preset.kind == ProviderKind::GeminiNative {
        let Some(key) = api_key.map(|k| k.trim().to_string()).filter(|k| !k.is_empty()) else {
            return Ok(vec![
                ModelOption { id: "gemini-live-1".into(), label: "Gemini Live 1".into(), is_free: true, supports_vision: true },
                ModelOption { id: "gemini-2.5-flash".into(), label: "Gemini 2.5 Flash".into(), is_free: true, supports_vision: true },
                ModelOption { id: "gemini-2.5-pro".into(), label: "Gemini 2.5 Pro".into(), is_free: true, supports_vision: true },
            ]);
        };
        let base_url = strip_v1beta_suffix(&base_url);
        openai_compat::validate_endpoint(&base_url, true)?;
        let header_key = sensitive_header_value(&key, "Gemini API key")?;
        let url = format!("{base_url}/v1beta/models");
        let resp = client
            .get(&url)
            .timeout(list_timeout)
            .header("x-goog-api-key", header_key)
            .send()
            .await
            .map_err(|e| redact_secret(&format!("Could not load Gemini models: {}", e.without_url()), &key))?;
        if !resp.status().is_success() {
            let (msg, _) = http_failure(resp, 0).await;
            return Err(redact_secret(&msg, &key));
        }
        let body: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| redact_secret(&format!("Failed to decode model list: {}", e.without_url()), &key))?;
        return Ok(parse_gemini_models(&body));
    }

    if preset.id == "ollama-local" {
        let validated = openai_compat::validate_base_url(&base_url)?;
        let root = validated.as_str().trim_end_matches('/');
        let root = root.strip_suffix("/v1").unwrap_or(root);
        let url = format!("{root}/api/tags");
        let resp = client
            .get(&url)
            .timeout(list_timeout)
            .send()
            .await
            .map_err(|e| format!("Could not reach Ollama: {}", e.without_url()))?;
        if !resp.status().is_success() {
            return Err(format!("Ollama returned HTTP {}", resp.status()));
        }
        let body: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| format!("Failed to decode Ollama models: {}", e.without_url()))?;
        return Ok(parse_ollama_models(&body));
    }

    // OpenRouter or Custom OpenAI-compatible
    let key = api_key.map(|k| k.trim().to_string()).filter(|k| !k.is_empty());
    openai_compat::validate_endpoint(&base_url, key.is_some())?;
    let validated = openai_compat::validate_base_url(&base_url)?;
    let url = format!("{}/models", validated.as_str().trim_end_matches('/'));
    let mut req = client.get(&url).timeout(list_timeout);
    if let Some(ref key) = key {
        let auth = sensitive_header_value(&format!("Bearer {key}"), "provider API key")?;
        req = req.header(reqwest::header::AUTHORIZATION, auth);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| {
            let msg = format!("Could not load models: {}", e.without_url());
            key.as_deref().map_or(msg.clone(), |k| redact_secret(&msg, k))
        })?;
    if !resp.status().is_success() {
        let (msg, _) = http_failure(resp, 0).await;
        return Err(key.as_deref().map_or(msg.clone(), |k| redact_secret(&msg, k)));
    }
    let body: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| {
            let msg = format!("Failed to decode model list: {}", e.without_url());
            key.as_deref().map_or(msg.clone(), |k| redact_secret(&msg, k))
        })?;

    if preset.id == "openrouter-free" || base_url.contains("openrouter.ai") {
        Ok(parse_openrouter_models(&body))
    } else {
        Ok(parse_openai_models(&body))
    }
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

#[cfg(test)]
mod model_picker_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_openrouter_vision_models_and_pins_auto_router() {
        let body = json!({
            "data": [
                {
                    "id": "nvidia/nemotron-3.5-lightning:free",
                    "name": "Nemotron 3.5 Lightning (free)",
                    "architecture": { "input_modalities": ["text"], "modality": "text->text" },
                    "pricing": { "prompt": "0", "completion": "0" }
                },
                {
                    "id": "nvidia/nemotron-3.5-super-vl:free",
                    "name": "NVIDIA: Nemotron 3.5 Super VL (free)",
                    "architecture": { "input_modalities": ["text", "image"], "modality": "text+image->text" },
                    "pricing": { "prompt": "0", "completion": "0" }
                },
                {
                    "id": "openai/gpt-4o-mini",
                    "name": "OpenAI: GPT-4o Mini",
                    "architecture": { "input_modalities": ["text", "image"], "modality": "text+image->text" },
                    "pricing": { "prompt": "0.00000015", "completion": "0.0000006" }
                }
            ]
        });
        let models = parse_openrouter_models(&body);
        assert_eq!(models[0].id, "openrouter/free");
        assert_eq!(models[1].id, "nvidia/nemotron-3.5-super-vl:free");
        assert!(models[1].is_free);
        assert_eq!(models[2].id, "openai/gpt-4o-mini");
        assert!(!models[2].is_free);
        assert!(models.iter().all(|m| !m.id.contains("lightning")));
    }

    #[test]
    fn parses_ollama_models_with_vision_first() {
        let body = json!({
            "models": [
                { "name": "llama3.2:3b" },
                { "name": "qwen2.5vl:7b" }
            ]
        });
        let models = parse_ollama_models(&body);
        assert_eq!(models[0].id, "qwen2.5vl:7b");
        assert!(models[0].supports_vision);
        assert_eq!(models[1].id, "llama3.2:3b");
        assert!(!models[1].supports_vision);
    }

    #[test]
    fn cooldown_and_advice_classify_quota_overload_and_vision_errors() {
        let body = r#"{"error":{"details":[{"retryDelay":"29.2s"}]}}"#;
        assert_eq!(extract_cooldown_secs(None, body), Some(30));
        assert_eq!(extract_cooldown_secs(Some("45"), ""), Some(45));
        assert_eq!(extract_cooldown_secs(Some("invalid"), "{}"), None);
        assert!(failure_advice(StatusCode::SERVICE_UNAVAILABLE, "").contains("overloaded"));
        assert!(failure_advice(StatusCode::TOO_MANY_REQUESTS, "exceeded your current quota")
            .contains("quota exhausted"));
        assert!(failure_advice(StatusCode::BAD_REQUEST, "model does not support vision")
            .contains("does not support image/vision input"));
    }

    #[test]
    fn validates_model_ids_and_strips_v1beta_suffix() {
        assert!(validate_model_id("gemini-2.5-flash", "Gemini").is_ok());
        for bad in ["", "a b", "gemini?key=leak", "models/foo", "a#frag", "a\\b"] {
            assert!(validate_model_id(bad, "Gemini").is_err());
        }
        assert_eq!(
            strip_v1beta_suffix("https://generativelanguage.googleapis.com/v1beta/"),
            "https://generativelanguage.googleapis.com"
        );
        assert!(is_zero_price(Some("0.00")));
        assert!(!is_zero_price(Some("0.001")));
    }

    #[test]
    fn detects_local_hosts_and_assigns_timeouts() {
        for local in [
            "http://localhost:11434/v1",
            "http://LOCALHOST:8080",
            "http://127.0.0.1:11434/v1",
            "http://[::1]:11434/v1",
            "http://0.0.0.0:11434/v1",
            "localhost:11434",
            "127.0.0.1",
            "[::1]",
            "0.0.0.0",
        ] {
            assert!(is_local_host(local), "expected local host for {local}");
            assert_eq!(request_timeout_for(local), Duration::from_secs(180));
        }
        for remote in [
            "https://openrouter.ai/api/v1",
            "https://generativelanguage.googleapis.com",
            "https://api.openai.com/v1",
            "http://example.org:11434/v1",
            "",
        ] {
            assert!(!is_local_host(remote), "expected remote host for {remote}");
            assert_eq!(request_timeout_for(remote), Duration::from_secs(60));
        }
    }

    #[test]
    fn prompt_cache_key_is_deterministic_and_opaque() {
        let secret_goal = "Send email to alice@example.com with secret token";
        let k1 = prompt_cache_key(secret_goal);
        let k2 = prompt_cache_key(secret_goal);
        let k3 = prompt_cache_key("Different goal");
        assert_eq!(k1, k2);
        assert_ne!(k1, k3);
        assert!(k1.starts_with("of-"));
        assert_eq!(k1.len(), 35);
        assert!(!k1.contains("alice"));
        assert!(!k1.contains("secret"));
        assert!(std::ptr::eq(shared_http_client(), shared_http_client()));
    }
}
