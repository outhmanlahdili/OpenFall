use std::fmt;
use std::time::Duration;

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use reqwest::multipart::{Form, Part};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tracing::{debug, warn};

/// Default OpenAI-compatible base URL for Groq Whisper STT.
pub const DEFAULT_GROQ_BASE_URL: &str = "https://api.groq.com/openai/v1";

/// Default Groq Whisper model.
pub const DEFAULT_GROQ_MODEL: &str = "whisper-large-v3-turbo";

/// Default Gemini API base URL.
pub const DEFAULT_GEMINI_BASE_URL: &str = "https://generativelanguage.googleapis.com";

const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_ERROR_BODY_CHARS: usize = 500;
const GEMINI_TRANSCRIPTION_PROMPT: &str =
    "Transcribe this audio verbatim. Return only the spoken words with no commentary, markdown, or extra formatting.";

/// Supported speech-to-text providers.
#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "provider", rename_all = "snake_case")]
pub enum SttProvider {
    GroqWhisper {
        api_key: String,
        model: String,
    },
    OpenAiCompatWhisper {
        base_url: String,
        api_key: String,
        model: String,
    },
    GeminiFlashAudio {
        base_url: String,
        api_key: String,
        model: String,
    },
}

// Custom Debug implementation guarantees API keys are never accidentally printed or logged.
impl fmt::Debug for SttProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SttProvider::GroqWhisper { model, .. } => f
                .debug_struct("GroqWhisper")
                .field("api_key", &"[REDACTED]")
                .field("model", model)
                .finish(),
            SttProvider::OpenAiCompatWhisper {
                base_url, model, ..
            } => f
                .debug_struct("OpenAiCompatWhisper")
                .field("base_url", base_url)
                .field("api_key", &"[REDACTED]")
                .field("model", model)
                .finish(),
            SttProvider::GeminiFlashAudio {
                base_url, model, ..
            } => f
                .debug_struct("GeminiFlashAudio")
                .field("base_url", base_url)
                .field("api_key", &"[REDACTED]")
                .field("model", model)
                .finish(),
        }
    }
}

#[derive(Debug, Deserialize)]
struct WhisperResponse {
    text: String,
}

#[derive(Debug, Deserialize)]
struct GeminiResponse {
    #[serde(default)]
    candidates: Vec<GeminiCandidate>,
}

#[derive(Debug, Deserialize)]
struct GeminiCandidate {
    content: Option<GeminiContent>,
}

#[derive(Debug, Deserialize)]
struct GeminiContent {
    #[serde(default)]
    parts: Vec<GeminiPart>,
}

#[derive(Debug, Deserialize)]
struct GeminiPart {
    text: Option<String>,
}

/// Async HTTP client for speech-to-text transcription across Whisper-compatible and Gemini endpoints.
#[derive(Clone)]
pub struct SttClient {
    client: Result<reqwest::Client, String>,
}

impl SttClient {
    pub fn new() -> Self {
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(REQUEST_TIMEOUT)
            .build()
            .map_err(|_| "Could not initialize the voice HTTP client".to_string());
        Self { client }
    }

    /// Transcribes in-memory 16 kHz mono WAV audio using the configured STT provider.
    pub async fn transcribe(
        &self,
        provider: &SttProvider,
        wav_bytes: Vec<u8>,
    ) -> Result<String, String> {
        if wav_bytes.is_empty() {
            return Err("Audio buffer is empty; nothing to transcribe.".to_string());
        }

        match provider {
            SttProvider::GroqWhisper { api_key, model } => {
                if api_key.trim().is_empty() {
                    return Err("Groq API key is missing for voice transcription.".to_string());
                }
                let effective_model = if model.trim().is_empty() {
                    DEFAULT_GROQ_MODEL
                } else {
                    model.trim()
                };
                self.transcribe_whisper(
                    "Groq Whisper",
                    DEFAULT_GROQ_BASE_URL,
                    api_key.trim(),
                    effective_model,
                    wav_bytes,
                )
                .await
            }
            SttProvider::OpenAiCompatWhisper {
                base_url,
                api_key,
                model,
            } => {
                let normalized_base = normalize_base_url(base_url);
                if normalized_base.is_empty() {
                    return Err("OpenAI-compatible STT base URL is missing.".to_string());
                }
                let effective_model = model.trim();
                if effective_model.is_empty() {
                    return Err("OpenAI-compatible STT model name is missing.".to_string());
                }
                self.transcribe_whisper(
                    "OpenAI-compatible Whisper",
                    &normalized_base,
                    api_key.trim(),
                    effective_model,
                    wav_bytes,
                )
                .await
            }
            SttProvider::GeminiFlashAudio {
                base_url,
                api_key,
                model,
            } => {
                if api_key.trim().is_empty() {
                    return Err("Gemini API key is missing for voice transcription.".to_string());
                }
                let effective_model = model.trim();
                if effective_model.is_empty() {
                    return Err("Gemini model name is missing for voice transcription.".to_string());
                }
                let normalized_base = normalize_gemini_base_url(base_url);
                self.transcribe_gemini(&normalized_base, api_key.trim(), effective_model, wav_bytes)
                    .await
            }
        }
    }

    async fn transcribe_whisper(
        &self,
        provider_label: &str,
        base_url: &str,
        api_key: &str,
        model: &str,
        wav_bytes: Vec<u8>,
    ) -> Result<String, String> {
        crate::providers::openai_compat::validate_endpoint(base_url, !api_key.is_empty())?;
        let url = format!("{}/audio/transcriptions", base_url.trim_end_matches('/'));
        debug!(
            provider = provider_label,
            model = model,
            audio_bytes = wav_bytes.len(),
            "Sending audio for Whisper transcription"
        );

        let file_part = Part::bytes(wav_bytes)
            .file_name("audio.wav")
            .mime_str("audio/wav")
            .map_err(|e| format!("Failed to construct audio multipart payload: {e}"))?;

        let form = Form::new()
            .text("model", model.to_string())
            .part("file", file_part);

        let mut request = self.client.as_ref().map_err(Clone::clone)?.post(&url).multipart(form);
        if !api_key.is_empty() {
            request = request.bearer_auth(api_key);
        }

        let response = request
            .send()
            .await
            .map_err(|e| format!("{provider_label} STT request failed: {}", e.without_url()))?;

        let status = response.status();
        let body = response
            .text()
            .await
            .map_err(|e| format!("Failed to read {provider_label} STT response: {}", e.without_url()))?;

        if !status.is_success() {
            let detail = sanitize_error_body(&body, api_key);
            warn!(
                provider = provider_label,
                status = status.as_u16(),
                "STT transcription request returned error status"
            );
            return Err(format!(
                "{provider_label} STT request failed (HTTP {status}): {detail}"
            ));
        }

        parse_whisper_response(&body)
    }

    async fn transcribe_gemini(
        &self,
        base_url: &str,
        api_key: &str,
        model: &str,
        wav_bytes: Vec<u8>,
    ) -> Result<String, String> {
        crate::providers::openai_compat::validate_endpoint(base_url, true)?;
        let url = format!("{base_url}/v1beta/models/{model}:generateContent");
        debug!(
            provider = "Gemini Flash Audio",
            model = model,
            audio_bytes = wav_bytes.len(),
            "Sending audio for Gemini transcription"
        );

        let audio_b64 = BASE64_STANDARD.encode(&wav_bytes);
        let payload = json!({
            "contents": [{
                "parts": [
                    { "text": GEMINI_TRANSCRIPTION_PROMPT },
                    {
                        "inline_data": {
                            "mime_type": "audio/wav",
                            "data": audio_b64
                        }
                    }
                ]
            }]
        });

        let response = self
            .client.as_ref().map_err(Clone::clone)?
            .post(&url)
            .header("x-goog-api-key", api_key)
            .json(&payload)
            .send()
            .await
            .map_err(|e| format!("Gemini audio STT request failed: {}", e.without_url()))?;

        let status = response.status();
        let body = response
            .text()
            .await
            .map_err(|e| format!("Failed to read Gemini audio STT response: {}", e.without_url()))?;

        if !status.is_success() {
            let detail = sanitize_error_body(&body, api_key);
            warn!(
                provider = "Gemini Flash Audio",
                status = status.as_u16(),
                "Gemini audio transcription request returned error status"
            );
            return Err(format!(
                "Gemini audio STT request failed (HTTP {status}): {detail}"
            ));
        }

        parse_gemini_response(&body)
    }
}

impl Default for SttClient {
    fn default() -> Self {
        Self::new()
    }
}

fn normalize_base_url(base_url: &str) -> String {
    base_url.trim().trim_end_matches('/').to_string()
}

fn normalize_gemini_base_url(base_url: &str) -> String {
    let trimmed = normalize_base_url(base_url);
    if trimmed.is_empty() {
        return DEFAULT_GEMINI_BASE_URL.to_string();
    }
    trimmed
        .strip_suffix("/v1beta")
        .unwrap_or(&trimmed)
        .trim_end_matches('/')
        .to_string()
}

fn parse_whisper_response(body: &str) -> Result<String, String> {
    let parsed: WhisperResponse = serde_json::from_str(body)
        .map_err(|e| format!("Failed to parse Whisper STT response JSON: {e}"))?;
    Ok(parsed.text.trim().to_string())
}

fn parse_gemini_response(body: &str) -> Result<String, String> {
    let parsed: GeminiResponse = serde_json::from_str(body)
        .map_err(|e| format!("Failed to parse Gemini audio STT response JSON: {e}"))?;

    let text = parsed
        .candidates
        .first()
        .and_then(|c| c.content.as_ref())
        .map(|content| {
            content
                .parts
                .iter()
                .filter_map(|p| p.text.as_deref())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .unwrap_or_default();

    Ok(text.trim().to_string())
}

fn sanitize_error_body(body: &str, api_key: &str) -> String {
    let redacted = if api_key.is_empty() {
        body.trim().to_string()
    } else {
        body.trim().replace(api_key, "[REDACTED]")
    };

    if redacted.chars().count() <= MAX_ERROR_BODY_CHARS {
        redacted
    } else {
        let truncated: String = redacted.chars().take(MAX_ERROR_BODY_CHARS).collect();
        format!("{truncated}...")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn voice_rejects_insecure_keyed_endpoints_before_upload() {
        for provider in [
            SttProvider::OpenAiCompatWhisper {
                base_url: "http://example.org/v1".into(), api_key: "secret".into(), model: "test".into(),
            },
            SttProvider::GeminiFlashAudio {
                base_url: "http://example.org".into(), api_key: "secret".into(), model: "test".into(),
            },
        ] {
            let err = SttClient::new().transcribe(&provider, vec![1]).await.unwrap_err();
            assert!(err.contains("HTTPS") && !err.contains("secret"));
        }
    }

    #[test]
    fn debug_redacts_api_keys() {
        let groq = SttProvider::GroqWhisper {
            api_key: "gsk_super_secret_key".to_string(),
            model: "whisper-large-v3-turbo".to_string(),
        };
        assert!(!format!("{groq:?}").contains("gsk_super_secret_key"));

        let compat = SttProvider::OpenAiCompatWhisper {
            base_url: "https://example.com/v1".to_string(),
            api_key: "sk_secret_123".to_string(),
            model: "whisper-1".to_string(),
        };
        assert!(!format!("{compat:?}").contains("sk_secret_123"));

        let gemini = SttProvider::GeminiFlashAudio {
            base_url: "https://generativelanguage.googleapis.com".to_string(),
            api_key: "AIzaSecret".to_string(),
            model: "gemini-2.5-flash".to_string(),
        };
        assert!(!format!("{gemini:?}").contains("AIzaSecret"));
    }

    #[test]
    fn normalizes_gemini_base_url() {
        assert_eq!(
            normalize_gemini_base_url(""),
            "https://generativelanguage.googleapis.com"
        );
        assert_eq!(
            normalize_gemini_base_url("https://generativelanguage.googleapis.com/"),
            "https://generativelanguage.googleapis.com"
        );
        assert_eq!(
            normalize_gemini_base_url("https://generativelanguage.googleapis.com/v1beta/"),
            "https://generativelanguage.googleapis.com"
        );
    }

    #[test]
    fn parses_whisper_and_gemini_responses() {
        let whisper = r#"{"text":"  hello world  "}"#;
        assert_eq!(parse_whisper_response(whisper).unwrap(), "hello world");

        let gemini = r#"{
            "candidates": [{
                "content": {
                    "parts": [
                        {"text": "open the"},
                        {"text": "browser please"}
                    ]
                }
            }]
        }"#;
        assert_eq!(
            parse_gemini_response(gemini).unwrap(),
            "open the browser please"
        );

        let gemini_empty = r#"{"candidates":[]}"#;
        assert_eq!(parse_gemini_response(gemini_empty).unwrap(), "");
    }

    #[test]
    fn sanitizes_error_body_and_redacts_key() {
        let raw = "invalid key sk-test-secret provided";
        let sanitized = sanitize_error_body(raw, "sk-test-secret");
        assert!(!sanitized.contains("sk-test-secret"));
        assert!(sanitized.contains("[REDACTED]"));
    }
}
