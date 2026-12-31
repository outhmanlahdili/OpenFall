use crate::agent::AgentAction;
use crate::providers::gemini::GeminiNativeProvider;
use crate::providers::prompts::{
    build_live_system_prompt, build_live_user_prompt, build_rest_system_prompt, parse_action_json,
};
use crate::providers::{
    is_local_url, redact_secret, validate_model_id, BoxFuture, ModelRequest, VisionProvider,
};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fmt;
use std::time::{Duration, Instant};
use tokio::net::TcpStream;
use tokio::sync::Mutex;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::{HeaderValue, StatusCode};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{connect_async, MaybeTlsStream, WebSocketStream};
use tracing::warn;

type WsStream = WebSocketStream<MaybeTlsStream<TcpStream>>;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const SETUP_TIMEOUT: Duration = Duration::from_secs(15);
const TURN_TIMEOUT: Duration = Duration::from_secs(35);

struct LiveSession {
    ws: WsStream,
    pending_tool_call: Option<(String, String)>,
    turns_used: u32,
}

const MAX_REUSED_TURNS: u32 = 25;
const STALE_DRAIN_POLL: Duration = Duration::from_millis(5);
const MAX_STALE_DRAIN_FRAMES: usize = 64;

fn should_reset_session_for_turn(
    is_new_task: bool,
    has_pending_tool: bool,
    turns_used: u32,
) -> bool {
    turns_used >= MAX_REUSED_TURNS || (is_new_task && (has_pending_tool || turns_used > 0))
}

/// Configuration for the Gemini Live API bidirectional WebSocket endpoint.
///
/// Deliberately does not store an API key so `Debug` and serialization never
/// expose credentials.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeminiLiveConfig {
    pub host: String,
    pub api_version: String,
    pub model: String,
    pub voice_name: String,
    pub sample_rate_hz: u32,
    pub system_instruction: String,
}

impl Default for GeminiLiveConfig {
    fn default() -> Self {
        Self {
            host: "generativelanguage.googleapis.com".into(),
            api_version: "v1beta".into(),
            model: "models/gemini-live-1".into(),
            voice_name: "Aoede".into(),
            sample_rate_hz: 16_000,
            system_instruction: build_live_system_prompt(),
        }
    }
}

/// Builds the 15 Gemini Live `functionDeclarations` mirroring `AgentAction`.
pub fn build_action_tool_declarations() -> Value {
    json!([
        {
            "name": "click_element",
            "description": "Click an interactive UI element by its numeric ID from the provided UIAutomation list. IDs are re-numbered every turn; never reuse an ID from an earlier turn.",
            "parameters": {
                "type": "OBJECT",
                "properties": {
                    "id": { "type": "INTEGER", "description": "Fresh element ID from this turn's list (>= 1)." }
                },
                "required": ["id"]
            }
        },
        {
            "name": "click_xy",
            "description": "Left-click normalized screen coordinates [0..1000].",
            "parameters": {
                "type": "OBJECT",
                "properties": {
                    "x": { "type": "INTEGER", "description": "Normalized X coordinate (0-1000)." },
                    "y": { "type": "INTEGER", "description": "Normalized Y coordinate (0-1000)." }
                },
                "required": ["x", "y"]
            }
        },
        {
            "name": "double_click_xy",
            "description": "Double-click normalized screen coordinates [0..1000].",
            "parameters": {
                "type": "OBJECT",
                "properties": {
                    "x": { "type": "INTEGER" },
                    "y": { "type": "INTEGER" }
                },
                "required": ["x", "y"]
            }
        },
        {
            "name": "right_click_xy",
            "description": "Right-click normalized screen coordinates [0..1000].",
            "parameters": {
                "type": "OBJECT",
                "properties": {
                    "x": { "type": "INTEGER" },
                    "y": { "type": "INTEGER" }
                },
                "required": ["x", "y"]
            }
        },
        {
            "name": "type_text",
            "description": "Type Unicode text into the currently focused input. Appends to existing text (does not clear first); verify [FOCUSED] first or select all (ctrl+a) to replace.",
            "parameters": {
                "type": "OBJECT",
                "properties": {
                    "text": { "type": "STRING" },
                    "press_enter": { "type": "BOOLEAN", "description": "If true, press Enter immediately after typing." }
                },
                "required": ["text"]
            }
        },
        {
            "name": "press_key",
            "description": "Press and release a single key (e.g. enter, tab, escape, backspace, up, down).",
            "parameters": {
                "type": "OBJECT",
                "properties": {
                    "key": { "type": "STRING" }
                },
                "required": ["key"]
            }
        },
        {
            "name": "hotkey",
            "description": "Press a key combination (e.g. [\"ctrl\", \"c\"], [\"win\", \"r\"]).",
            "parameters": {
                "type": "OBJECT",
                "properties": {
                    "keys": {
                        "type": "ARRAY",
                        "items": { "type": "STRING" }
                    }
                },
                "required": ["keys"]
            }
        },
        {
            "name": "scroll",
            "description": "Scroll vertically: negative delta_y scrolls down (e.g. -360), positive scrolls up (e.g. +360).",
            "parameters": {
                "type": "OBJECT",
                "properties": {
                    "delta_y": { "type": "INTEGER", "description": "Non-zero scroll amount (-360 down, +360 up)." }
                },
                "required": ["delta_y"]
            }
        },
        {
            "name": "drag",
            "description": "Drag the mouse between normalized [0..1000] coordinates.",
            "parameters": {
                "type": "OBJECT",
                "properties": {
                    "from_x": { "type": "INTEGER" },
                    "from_y": { "type": "INTEGER" },
                    "to_x": { "type": "INTEGER" },
                    "to_y": { "type": "INTEGER" }
                },
                "required": ["from_x", "from_y", "to_x", "to_y"]
            }
        },
        {
            "name": "open_app",
            "description": "Fast-path launcher for a Windows application (e.g. 'chrome', 'notepad', 'explorer', 'vscode', 'settings'). Use open_url for web URLs and ms-settings: URIs.",
            "parameters": {
                "type": "OBJECT",
                "properties": {
                    "name": { "type": "STRING", "description": "Application name or executable." }
                },
                "required": ["name"]
            }
        },
        {
            "name": "open_url",
            "description": "Open an HTTP(S) web URL or supported Windows Settings URI (e.g. ms-settings:display-advanced, ms-settings:display, ms-settings:sound, ms-settings:bluetooth, ms-settings:network-wifi, ms-settings:windowsupdate).",
            "parameters": {
                "type": "OBJECT",
                "properties": {
                    "url": { "type": "STRING", "description": "HTTP(S) URL or allowed ms-settings: URI." }
                },
                "required": ["url"]
            }
        },
        {
            "name": "wait",
            "description": "Pause briefly while the UI updates.",
            "parameters": {
                "type": "OBJECT",
                "properties": {
                    "ms": { "type": "INTEGER", "description": "Milliseconds to wait (1..10000)." }
                },
                "required": ["ms"]
            }
        },
        {
            "name": "ask_user",
            "description": "Ask the user a clarifying question and pause the task.",
            "parameters": {
                "type": "OBJECT",
                "properties": {
                    "question": { "type": "STRING" }
                },
                "required": ["question"]
            }
        },
        {
            "name": "done",
            "description": "Mark the user's goal as completed. Call ONLY when visible on-screen evidence confirms EVERY part of the goal.",
            "parameters": {
                "type": "OBJECT",
                "properties": {
                    "summary": { "type": "STRING" }
                },
                "required": ["summary"]
            }
        },
        {
            "name": "fail",
            "description": "Stop and report why the goal cannot be completed.",
            "parameters": {
                "type": "OBJECT",
                "properties": {
                    "reason": { "type": "STRING" }
                },
                "required": ["reason"]
            }
        }
    ])
}

fn as_i64_tolerant(val: Option<&Value>) -> Option<i64> {
    let v = val?;
    if let Some(i) = v.as_i64() {
        return Some(i);
    }
    if let Some(u) = v.as_u64() {
        return i64::try_from(u).ok();
    }
    if let Some(f) = v.as_f64() {
        if f.is_finite() && f.fract() == 0.0 {
            return Some(f.round() as i64);
        }
    }
    if let Some(s) = v.as_str() {
        let trimmed = s.trim();
        if let Ok(i) = trimmed.parse::<i64>() {
            return Some(i);
        }
        if let Ok(f) = trimmed.parse::<f64>() {
            if f.is_finite() && f.fract() == 0.0 {
                return Some(f.round() as i64);
            }
        }
    }
    None
}

fn req_u32(args: &Value, field: &str, tool: &str) -> Result<u32, String> {
    let n = as_i64_tolerant(args.get(field))
        .ok_or_else(|| format!("Gemini Live tool '{tool}' missing numeric '{field}'"))?;
    u32::try_from(n).map_err(|_| format!("Invalid numeric field {field}"))
}

fn req_i32(args: &Value, field: &str, tool: &str) -> Result<i32, String> {
    let n = as_i64_tolerant(args.get(field))
        .ok_or_else(|| format!("Gemini Live tool '{tool}' missing numeric '{field}'"))?;
    i32::try_from(n).map_err(|_| format!("Invalid numeric field {field}"))
}

fn req_string(args: &Value, field: &str, tool: &str) -> Result<String, String> {
    args.get(field)
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| format!("Gemini Live tool '{tool}' missing string '{field}'"))
}

/// Converts a Gemini Live `functionCall` (`name` + `args`) into an `AgentAction`.
pub fn parse_tool_call_to_action(name: &str, args: &Value) -> Result<AgentAction, String> {
    let action = match name {
        "click_element" => Ok(AgentAction::ClickElement {
            id: req_u32(args, "id", name)?,
        }),
        "click_xy" => Ok(AgentAction::ClickXy {
            x: req_u32(args, "x", name)?,
            y: req_u32(args, "y", name)?,
        }),
        "double_click_xy" => Ok(AgentAction::DoubleClickXy {
            x: req_u32(args, "x", name)?,
            y: req_u32(args, "y", name)?,
        }),
        "right_click_xy" => Ok(AgentAction::RightClickXy {
            x: req_u32(args, "x", name)?,
            y: req_u32(args, "y", name)?,
        }),
        "type_text" => Ok(AgentAction::TypeText {
            text: req_string(args, "text", name)?,
            press_enter: args
                .get("press_enter")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        }),
        "press_key" => Ok(AgentAction::PressKey {
            key: req_string(args, "key", name)?,
        }),
        "hotkey" => {
            let keys = args
                .get("keys")
                .and_then(Value::as_array)
                .ok_or_else(|| "Gemini Live tool 'hotkey' missing array 'keys'".to_string())?
                .iter()
                .map(|key| key.as_str().map(str::to_string))
                .collect::<Option<Vec<_>>>()
                .ok_or_else(|| "Invalid hotkey sequence".to_string())?;
            if keys.is_empty() {
                return Err("Gemini Live tool 'hotkey' received empty 'keys' array".to_string());
            }
            Ok(AgentAction::Hotkey { keys })
        }
        "scroll" => Ok(AgentAction::Scroll {
            delta_y: req_i32(args, "delta_y", name)?,
        }),
        "drag" => Ok(AgentAction::Drag {
            from_x: req_u32(args, "from_x", name)?,
            from_y: req_u32(args, "from_y", name)?,
            to_x: req_u32(args, "to_x", name)?,
            to_y: req_u32(args, "to_y", name)?,
        }),
        "open_app" => Ok(AgentAction::OpenApp {
            name: req_string(args, "name", name)?,
        }),
        "open_url" => Ok(AgentAction::OpenUrl {
            url: req_string(args, "url", name)?,
        }),
        "wait" => {
            let ms = as_i64_tolerant(args.get("ms"))
                .ok_or_else(|| "Gemini Live tool 'wait' missing numeric 'ms'".to_string())?;
            Ok(AgentAction::Wait {
                ms: ms.clamp(0, 10_000) as u64,
            })
        }
        "ask_user" => Ok(AgentAction::AskUser {
            question: req_string(args, "question", name)?,
        }),
        "done" => Ok(AgentAction::Done {
            summary: req_string(args, "summary", name)?,
        }),
        "fail" => Ok(AgentAction::Fail {
            reason: req_string(args, "reason", name)?,
        }),
        other => Err(format!("Unsupported Gemini Live tool call: '{other}'")),
    }?;
    super::prompts::validate_action(action)
}

impl GeminiLiveConfig {
    pub fn new(model: impl Into<String>) -> Self {
        let mut cfg = Self::default();
        let raw_model = model.into();
        let trimmed = raw_model.trim();
        if !trimmed.is_empty() {
            cfg.model = if trimmed.starts_with("models/") {
                trimmed.to_string()
            } else {
                format!("models/{trimmed}")
            };
        }
        cfg
    }

    pub fn with_host(mut self, base_url_or_host: &str) -> Self {
        let cleaned = base_url_or_host
            .trim()
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .trim_start_matches("wss://")
            .trim_start_matches("ws://")
            .trim_end_matches('/');
        if !cleaned.is_empty() {
            // Strip any path segment so only the host[:port] remains.
            let host = cleaned.split('/').next().unwrap_or(cleaned);
            if !host.is_empty() {
                self.host = host.to_string();
            }
        }
        cfg_host_fix(self)
    }

    pub fn normalized_model(&self) -> String {
        let trimmed = self.model.trim();
        if trimmed.starts_with("models/") {
            trimmed.to_string()
        } else {
            format!("models/{trimmed}")
        }
    }

    /// Builds the unauthenticated `wss://` endpoint URL used when authenticating
    /// via the `x-goog-api-key` HTTP handshake header.
    pub fn unauthenticated_websocket_url(&self) -> String {
        format!(
            "wss://{}/ws/google.ai.generativelanguage.{}.GenerativeService.BidiGenerateContent",
            self.host.trim().trim_end_matches('/'),
            self.api_version.trim()
        )
    }

    /// Builds the authenticated `wss://` endpoint URL for Gemini BidiGenerateContent.
    ///
    /// Security note: never log the returned string because it contains `api_key`.
    /// Prefer header auth (`x-goog-api-key`); use this only as a fallback and
    /// log [`Self::redacted_websocket_url`].
    pub fn websocket_url(&self, api_key: &str) -> Result<String, String> {
        let trimmed_key = api_key.trim();
        if trimmed_key.is_empty() {
            return Err("Gemini Live API key must not be empty".to_string());
        }
        Ok(format!(
            "{}?key={}",
            self.unauthenticated_websocket_url(),
            trimmed_key
        ))
    }

    /// Safe URL representation for logs and diagnostics (API key redacted).
    pub fn redacted_websocket_url(&self) -> String {
        format!(
            "{}?key=<REDACTED>",
            self.unauthenticated_websocket_url()
        )
    }

    /// Builds the native AUDIO + `outputAudioTranscription` + computer-use
    /// `functionDeclarations` setup payload required by `gemini-live-1`.
    /// Disables server-side automatic VAD so discrete turns do not trigger
    /// spurious empty `turnComplete` drops.
    pub fn build_live_agent_setup_payload_with(&self, include_compression: bool) -> Value {
        let mut setup = json!({
            "model": self.normalized_model(),
            "generationConfig": {
                "responseModalities": ["AUDIO"],
                "speechConfig": {
                    "voiceConfig": {
                        "prebuiltVoiceConfig": {
                            "voiceName": self.voice_name
                        }
                    }
                }
            },
            "realtimeInputConfig": {
                "automaticActivityDetection": {
                    "disabled": true
                }
            },
            "outputAudioTranscription": {},
            "systemInstruction": {
                "parts": [
                    { "text": self.system_instruction }
                ]
            },
            "tools": [
                {
                    "functionDeclarations": build_action_tool_declarations()
                }
            ]
        });
        if include_compression {
            setup["contextWindowCompression"] = json!({
                "slidingWindow": {}
            });
        }
        json!({ "setup": setup })
    }

    pub fn build_live_agent_setup_payload(&self) -> Value {
        self.build_live_agent_setup_payload_with(true)
    }

    /// Builds the initial `setup` frame configured for native audio output.
    pub fn build_setup_payload(&self) -> Value {
        self.build_live_agent_setup_payload()
    }

    /// Builds a legacy TEXT-only `setup` frame for models that permit TEXT modality.
    pub fn build_text_setup_payload(&self) -> Value {
        json!({
            "setup": {
                "model": self.normalized_model(),
                "generationConfig": {
                    "responseModalities": ["TEXT"],
                    "temperature": 0.1
                },
                "systemInstruction": {
                    "parts": [
                        { "text": build_rest_system_prompt("", "") }
                    ]
                }
            }
        })
    }

    /// Builds a `realtimeInput` frame carrying a single JPEG video/screen frame
    /// using the current `v1beta` `realtimeInput.video` schema.
    pub fn build_realtime_image_frame(&self, jpeg_base64: &str) -> Value {
        json!({
            "realtimeInput": {
                "video": {
                    "mimeType": "image/jpeg",
                    "data": jpeg_base64
                }
            }
        })
    }

    /// Builds a `realtimeInput` frame carrying raw PCM16 mono audio bytes (base64).
    pub fn build_realtime_audio_frame(&self, pcm16_base64: &str) -> Value {
        json!({
            "realtimeInput": {
                "mediaChunks": [
                    {
                        "mimeType": format!("audio/pcm;rate={}", self.sample_rate_hz),
                        "data": pcm16_base64
                    }
                ]
            }
        })
    }

    /// Builds a `clientContent` text turn frame.
    pub fn build_client_text_frame(&self, text: &str, turn_complete: bool) -> Value {
        json!({
            "clientContent": {
                "turns": [
                    {
                        "role": "user",
                        "parts": [
                            { "text": text }
                        ]
                    }
                ],
                "turnComplete": turn_complete
            }
        })
    }

    /// Builds an atomic `clientContent` turn carrying both the screenshot JPEG
    /// and the text prompt with configurable `turnComplete`.
    pub fn build_multimodal_turn_frame_with_complete(
        &self,
        jpeg_base64: &str,
        text: &str,
        turn_complete: bool,
    ) -> Value {
        let mut parts = Vec::with_capacity(2);
        if !jpeg_base64.trim().is_empty() {
            parts.push(json!({
                "inlineData": {
                    "mimeType": "image/jpeg",
                    "data": jpeg_base64
                }
            }));
        }
        parts.push(json!({ "text": text }));

        json!({
            "clientContent": {
                "turns": [
                    {
                        "role": "user",
                        "parts": parts
                    }
                ],
                "turnComplete": turn_complete
            }
        })
    }

    /// Builds a single atomic `clientContent` turn carrying both the screenshot
    /// JPEG and the text prompt (`turnComplete: true`).
    pub fn build_multimodal_turn_frame(&self, jpeg_base64: &str, text: &str) -> Value {
        self.build_multimodal_turn_frame_with_complete(jpeg_base64, text, true)
    }

    /// P0 fix: always send screenshots inline via `clientContent.inlineData` instead
    /// of `realtimeInput.video` so frame ordering stays deterministic on Turn 2+.
    /// On Turn 2+ (with a pending tool call), `clientContent` uses `turnComplete: false`
    /// right before `toolResponse` so only the tool response triggers generation.
    fn desktop_turn(
        &self,
        pending: Option<(String, String)>,
        jpeg: &str,
        prompt: &str,
    ) -> (Option<Value>, Value) {
        match pending {
            Some((id, name)) => (
                Some(self.build_multimodal_turn_frame_with_complete(
                    jpeg,
                    "Updated screenshot captured after the previous action.",
                    false,
                )),
                self.build_tool_response_frame(&id, &name, prompt),
            ),
            None => (None, self.build_multimodal_turn_frame(jpeg, prompt)),
        }
    }

    /// Builds a `toolResponse` acknowledgement frame after executing a tool call.
    pub fn build_tool_response_frame(&self, id: &str, name: &str, result_message: &str) -> Value {
        json!({
            "toolResponse": {
                "functionResponses": [
                    {
                        "id": id,
                        "name": name,
                        "response": {
                            "result": result_message
                        }
                    }
                ]
            }
        })
    }
}

fn cfg_host_fix(cfg: GeminiLiveConfig) -> GeminiLiveConfig {
    cfg
}

/// Extracts streamed text parts (both `modelTurn.parts[].text` and
/// `outputTranscription.text`) and whether the turn is complete
/// (`serverContent.turnComplete == true`) from a `BidiGenerateContent` server JSON message.
///
/// Intentionally does NOT treat `generationComplete: true` as end-of-turn because
/// Gemini Live emits `generationComplete` before final `outputTranscription`,
/// `toolCall`, and `turnComplete: true` frames.
pub fn extract_server_text(msg: &Value) -> (String, bool) {
    let mut chunk = String::new();
    let Some(server_content) = msg.get("serverContent") else {
        return (chunk, false);
    };

    if let Some(parts) = server_content
        .get("modelTurn")
        .and_then(|t| t.get("parts"))
        .and_then(Value::as_array)
    {
        for part in parts {
            if let Some(text) = part.get("text").and_then(Value::as_str) {
                chunk.push_str(text);
            }
        }
    }

    if let Some(transcript) = server_content
        .get("outputTranscription")
        .and_then(|t| t.get("text"))
        .and_then(Value::as_str)
    {
        chunk.push_str(transcript);
    }

    let turn_complete = server_content
        .get("turnComplete")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    (chunk, turn_complete)
}

enum TurnResult {
    ToolCall { name: String, args: Value },
    Text(String),
    Empty {
        saw_audio: bool,
        frame_keys: Vec<String>,
    },
}

fn parse_function_call_obj(fc: &Value) -> Option<(String, String, Value)> {
    let name = fc.get("name").and_then(Value::as_str)?.to_string();
    let id = fc
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let args = fc.get("args").cloned().unwrap_or_else(|| json!({}));
    Some((id, name, args))
}

// Each turn must contain exactly one action, regardless of wire format.
fn tool_calls(msg: &Value) -> impl Iterator<Item = &Value> {
    let calls = ["/toolCall/functionCalls", "/serverContent/toolCall/functionCalls"]
        .into_iter()
        .filter_map(move |path| msg.pointer(path)?.as_array())
        .flatten();
    let parts = msg.pointer("/serverContent/modelTurn/parts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|part| part.get("functionCall"));
    calls.chain(parts)
}

fn stale_server_error(error: &Value) -> &'static str {
    if is_quota_error(&error.to_string()) {
        "Gemini Live rate limit reached"
    } else {
        "Discarding Gemini Live session after server error"
    }
}

fn single_tool_call(msg: &Value) -> Result<Option<&Value>, String> {
    let mut calls = tool_calls(msg);
    let first = calls.next();
    if calls.next().is_some() {
        return Err("Failed to parse valid AgentAction JSON: multiple Live tool calls".into());
    }
    Ok(first)
}

fn message_has_audio(msg: &Value) -> bool {
    msg.get("serverContent")
        .and_then(|sc| sc.get("modelTurn"))
        .and_then(|t| t.get("parts"))
        .and_then(Value::as_array)
        .is_some_and(|parts| {
            parts.iter().any(|p| {
                p.get("inlineData")
                    .and_then(|d| d.get("mimeType"))
                    .and_then(Value::as_str)
                    .is_some_and(|m| m.starts_with("audio/"))
            })
        })
}

fn record_frame_keys(msg: &Value, keys: &mut BTreeSet<String>) {
    if let Some(obj) = msg.as_object() {
        for k in obj.keys() {
            keys.insert(k.clone());
        }
    }
    if let Some(sc) = msg.get("serverContent").and_then(Value::as_object) {
        for k in sc.keys() {
            keys.insert(format!("serverContent.{k}"));
        }
    }
}

fn sanitize_server_error(error: &Value, api_key: &str) -> String {
    let redacted = redact_secret(&error.to_string(), api_key);
    const MAX_CHARS: usize = 400;
    if redacted.chars().count() <= MAX_CHARS {
        redacted
    } else {
        let truncated: String = redacted.chars().take(MAX_CHARS).collect();
        format!("{truncated}...")
    }
}

fn format_quota_cooldown(until: Instant) -> String {
    let secs = until.saturating_duration_since(Instant::now()).as_secs().max(1);
    format!("Gemini Live is rate limited. Tasks use Flash temporarily. Retry in {secs}s.")
}

/// A generic 1011 server failure alone does not imply quota exhaustion.
pub fn is_quota_error(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    lower.split(|c: char| !c.is_ascii_digit()).any(|code| code == "429")
        || lower.contains("quota exceeded")
        || lower.contains("too many requests")
        || lower.contains("exceeded your current quota")
        || lower.contains("resource_exhausted")
        || lower.contains("rate limit")
}

fn decode_ws_json(msg: Message, api_key: &str) -> Result<Option<Value>, String> {
    match msg {
        Message::Text(text) => serde_json::from_str::<Value>(&text)
            .map(Some)
            .map_err(|e| format!("Invalid JSON frame from Gemini Live: {e}")),
        Message::Binary(bytes) => serde_json::from_slice::<Value>(&bytes)
            .map(Some)
            .map_err(|e| format!("Invalid binary JSON frame from Gemini Live: {e}")),
        Message::Close(frame) => {
            let reason = frame
                .map(|f| format!("code {}: {}", f.code, redact_secret(&f.reason, api_key)))
                .unwrap_or_else(|| "no close reason".to_string());
            Err(format!("Gemini Live WebSocket closed ({reason})"))
        }
        Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => Ok(None),
    }
}

/// Real-time Gemini Live API provider (`BidiGenerateContent` over WebSocket).
///
/// Uses native `AUDIO` output modality with `outputAudioTranscription` and
/// structured `functionDeclarations` tool calling for `gemini-live-1`, reusing
/// a persistent session across consecutive computer-use steps.
pub struct GeminiLiveProvider {
    config: GeminiLiveConfig,
    api_key: String,
    session: Mutex<Option<LiveSession>>,
    fallback: GeminiNativeProvider,
    quota_until: Mutex<Option<Instant>>,
}

impl fmt::Debug for GeminiLiveProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GeminiLiveProvider")
            .field("config", &self.config)
            .field("api_key", &"[REDACTED]")
            .finish()
    }
}

impl GeminiLiveProvider {
    pub fn new(base_url_or_host: &str, api_key: String, model: String) -> Result<Self, String> {
        if api_key.trim().is_empty() {
            return Err("Gemini Live API key must not be empty".to_string());
        }
        let trimmed_model = model.trim().trim_start_matches("models/");
        validate_model_id(trimmed_model, "Gemini Live")?;
        let trimmed_host = base_url_or_host.trim();
        if !trimmed_host.is_empty() {
            let candidate = if trimmed_host.contains("://") {
                trimmed_host.to_string()
            } else {
                format!("https://{trimmed_host}")
            };
            let normalized_for_check = candidate
                .strip_prefix("wss://")
                .map(|rest| format!("https://{rest}"))
                .or_else(|| candidate.strip_prefix("ws://").map(|rest| format!("http://{rest}")))
                .unwrap_or(candidate);
            let url = crate::providers::openai_compat::validate_base_url(&normalized_for_check)?;
            if url.scheme() != "https" && !(url.scheme() == "http" && is_local_url(&url)) {
                return Err(
                    "Use HTTPS/WSS for remote Gemini Live endpoints. HTTP/WS is limited to localhost.".into(),
                );
            }
        }
        let config = GeminiLiveConfig::new(trimmed_model).with_host(trimmed_host);
        Ok(Self {
            fallback: GeminiNativeProvider::new(
                format!("https://{}", config.host), api_key.clone(), "gemini-2.5-flash",
            )?,
            quota_until: Mutex::new(None),
            config,
            api_key,
            session: Mutex::new(None),
        })
    }

    pub(crate) fn uses_key(&self, key: &str) -> bool {
        self.api_key.trim() == key.trim()
    }

    pub fn config(&self) -> &GeminiLiveConfig {
        &self.config
    }

    async fn connect_ws_with_auth_fallback(&self) -> Result<WsStream, String> {
        let base_url = self.config.unauthenticated_websocket_url();
        let mut req = base_url
            .into_client_request()
            .map_err(|e| format!("Invalid Gemini Live WS URL: {e}"))?;
        let mut key_header = HeaderValue::from_str(self.api_key.trim())
            .map_err(|_| "Invalid characters in Gemini Live API key".to_string())?;
        key_header.set_sensitive(true);
        req.headers_mut().insert("x-goog-api-key", key_header);

        let header_result = timeout(CONNECT_TIMEOUT, connect_async(req))
            .await
            .map_err(|_| {
                format!(
                    "Timed out connecting to {}",
                    self.config.unauthenticated_websocket_url()
                )
            })?;

        match header_result {
            Ok((ws, _resp)) => Ok(ws),
            Err(tokio_tungstenite::tungstenite::Error::Http(resp))
                if matches!(resp.status(), StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) =>
            {
                warn!(
                    status = %resp.status(),
                    "Gemini Live rejected x-goog-api-key handshake header; retrying with query parameter fallback"
                );
                let url = self.config.websocket_url(&self.api_key)?;
                let (ws, _resp) = timeout(CONNECT_TIMEOUT, connect_async(url))
                    .await
                    .map_err(|_| {
                        format!(
                            "Timed out connecting to {}",
                            self.config.redacted_websocket_url()
                        )
                    })?
                    .map_err(|e| {
                        format!(
                            "Gemini Live WebSocket connect failed ({}): {}",
                            self.config.redacted_websocket_url(),
                            redact_secret(&e.to_string(), &self.api_key)
                        )
                    })?;
                Ok(ws)
            }
            Err(e) => Err(format!(
                "Gemini Live WebSocket connect failed ({}): {}",
                self.config.redacted_websocket_url(),
                redact_secret(&e.to_string(), &self.api_key)
            )),
        }
    }

    fn is_compression_rejection(err: &str) -> bool {
        let lower = err.to_ascii_lowercase();
        lower.contains("contextwindowcompression")
            || lower.contains("context_window_compression")
            || lower.contains("slidingwindow")
    }

    async fn connect_and_setup_inner(&self, include_compression: bool) -> Result<LiveSession, String> {
        let mut ws = self.connect_ws_with_auth_fallback().await?;

        let setup_payload = self
            .config
            .build_live_agent_setup_payload_with(include_compression)
            .to_string();
        timeout(SETUP_TIMEOUT, async {
            ws.send(Message::Text(setup_payload.into()))
                .await
                .map_err(|e| {
                    format!(
                        "Failed to send Gemini Live setup frame: {}",
                        redact_secret(&e.to_string(), &self.api_key)
                    )
                })?;
            while let Some(item) = ws.next().await {
                let msg = item.map_err(|e| {
                    format!(
                        "Gemini Live setup error: {}",
                        redact_secret(&e.to_string(), &self.api_key)
                    )
                })?;
                if let Some(json) = decode_ws_json(msg, &self.api_key)? {
                    if json.get("setupComplete").is_some() {
                        return Ok(LiveSession {
                            ws,
                            pending_tool_call: None,
                            turns_used: 0,
                        });
                    }
                    if let Some(err) = json.get("error") {
                        return Err(format!(
                            "Gemini Live setup rejected: {}",
                            redact_secret(&err.to_string(), &self.api_key)
                        ));
                    }
                }
            }
            Err("Gemini Live WebSocket closed before setupComplete".to_string())
        })
        .await
        .map_err(|_| "Timed out waiting for Gemini Live setupComplete".to_string())?
    }

    async fn connect_and_setup(&self) -> Result<LiveSession, String> {
        match self.connect_and_setup_inner(true).await {
            Ok(session) => Ok(session),
            Err(err) if Self::is_compression_rejection(&err) => {
                warn!("Gemini Live setup rejected contextWindowCompression; retrying without it.");
                self.connect_and_setup_inner(false).await
            }
            Err(err) => Err(err),
        }
    }

    async fn send_and_collect_turn(
        session: &mut LiveSession,
        media_frame: Option<&Value>,
        text_frame: &Value,
        api_key: &str,
    ) -> Result<TurnResult, String> {
        timeout(TURN_TIMEOUT, async {
            if let Some(frame) = media_frame {
                session
                    .ws
                    .send(Message::Text(frame.to_string().into()))
                    .await
                    .map_err(|e| {
                        format!(
                            "Failed to send Gemini Live screen frame: {}",
                            redact_secret(&e.to_string(), api_key)
                        )
                    })?;
            }

            session
                .ws
                .send(Message::Text(text_frame.to_string().into()))
                .await
                .map_err(|e| {
                    format!(
                        "Failed to send Gemini Live turn: {}",
                        redact_secret(&e.to_string(), api_key)
                    )
                })?;
            let mut output = String::new();
            let mut saw_audio = false;
            let mut frame_keys = BTreeSet::new();
            while let Some(item) = session.ws.next().await {
                let msg = item.map_err(|e| {
                    format!(
                        "Gemini Live stream error: {}",
                        redact_secret(&e.to_string(), api_key)
                    )
                })?;
                if let Some(json) = decode_ws_json(msg, api_key)? {
                    record_frame_keys(&json, &mut frame_keys);
                    if message_has_audio(&json) {
                        saw_audio = true;
                    }
                    if let Some(err) = json.get("error") {
                        return Err(format!(
                            "Gemini Live error: {}",
                            sanitize_server_error(err, api_key)
                        ));
                    }
                    if let Some(call) = single_tool_call(&json)? {
                        let (id, name, args) = parse_function_call_obj(call)
                            .ok_or("Failed to parse valid AgentAction JSON: invalid Live tool call")?;
                        session.pending_tool_call = Some((id, name.clone()));
                        return Ok(TurnResult::ToolCall { name, args });
                    }
                    let (chunk, turn_complete) = extract_server_text(&json);
                    if !chunk.is_empty() {
                        output.push_str(&chunk);
                    }
                    if turn_complete {
                        if output.trim().is_empty() {
                            return Ok(TurnResult::Empty {
                                saw_audio,
                                frame_keys: frame_keys.into_iter().collect(),
                            });
                        }
                        return Ok(TurnResult::Text(output));
                    }
                }
            }
            Err("Gemini Live stream closed before completing response".into())
        })
        .await
        .map_err(|_| "Timed out waiting for Gemini Live response".to_string())?
    }

    /// Drains any buffered server frames already waiting on the socket before
    /// sending a new observation. Returns `Err` if a stale `toolCall` or socket
    /// error is found so the caller discards the contaminated session.
    async fn drain_stale_frames(session: &mut LiveSession, api_key: &str) -> Result<(), String> {
        for _ in 0..MAX_STALE_DRAIN_FRAMES {
            match timeout(STALE_DRAIN_POLL, session.ws.next()).await {
                Err(_) => return Ok(()), // Nothing else buffered
                Ok(None) => return Err("Gemini Live stream closed while draining".into()),
                Ok(Some(Err(e))) => {
                    return Err(format!(
                        "Gemini Live drain error: {}",
                        redact_secret(&e.to_string(), api_key)
                    ));
                }
                Ok(Some(Ok(msg))) => {
                    if let Some(json) = decode_ws_json(msg, api_key)? {
                        if tool_calls(&json).next().is_some() {
                            return Err("Discarding Gemini Live session with stale toolCall".into());
                        }
                        if let Some(error) = json.get("error") {
                            return Err(stale_server_error(error).into());
                        }
                    }
                }
            }
        }
        Err("Discarding Gemini Live session with excessive buffered frames".into())
    }

    async fn execute_turn_with_reconnect(
        &self,
        req: &ModelRequest<'_>,
        prompt: &str,
    ) -> Result<TurnResult, String> {
        let mut guard = self.session.lock().await;
        let is_new_task = req.history.is_empty();
        let mut session = match guard.take() {
            Some(mut existing) => {
                let reset = should_reset_session_for_turn(
                    is_new_task,
                    existing.pending_tool_call.is_some(),
                    existing.turns_used,
                );
                if reset {
                    tracing::info!(
                        is_new_task,
                        has_pending = existing.pending_tool_call.is_some(),
                        turns_used = existing.turns_used,
                        "Resetting Gemini Live session for clean grounding"
                    );
                    self.connect_and_setup().await?
                } else {
                    match Self::drain_stale_frames(&mut existing, &self.api_key).await {
                        Ok(()) => existing,
                        Err(err) if is_quota_error(&err) => return Err(err),
                        Err(_) => self.connect_and_setup().await?,
                    }
                }
            }
            None => self.connect_and_setup().await?,
        };
        tracing::info!(
            turns_used = session.turns_used,
            reused = session.turns_used > 0,
            "Starting Gemini Live turn"
        );
        let (media, frame) = self.config.desktop_turn(
            session.pending_tool_call.take(), req.screenshot_base64, prompt,
        );
        let first = Self::send_and_collect_turn(
            &mut session, media.as_ref(), &frame, &self.api_key,
        ).await;
        let result = match first {
            Ok(TurnResult::Empty { .. }) => {
                let nudge = self.config.build_client_text_frame(
                    "Call done if the whole goal is satisfied, otherwise call ONE tool.", true,
                );
                Self::send_and_collect_turn(
                    &mut session, None, &nudge, &self.api_key,
                ).await?
            }
            Ok(TurnResult::Text(ref raw)) if parse_action_json(raw).is_err() => {
                warn!("Gemini Live returned unparseable text instead of a tool call; nudging once.");
                let nudge = self.config.build_client_text_frame(
                    "Do not speak plain text. Call ONE declared function tool now, or call `done` if the goal is complete.",
                    true,
                );
                Self::send_and_collect_turn(
                    &mut session, None, &nudge, &self.api_key,
                ).await?
            }
            Ok(turn) => turn,
            Err(err) if is_quota_error(&err) || err.starts_with("Gemini Live error:")
                || err.starts_with("Failed to parse") || err.starts_with("Timed out") => return Err(err),
            Err(_) => {
                tracing::info!("Reconnecting Gemini Live");
                session = self.connect_and_setup().await?;
                let frame = self
                    .config
                    .build_multimodal_turn_frame(req.screenshot_base64, prompt);
                Self::send_and_collect_turn(
                    &mut session, None, &frame, &self.api_key,
                ).await?
            }
        };
        session.turns_used = session.turns_used.saturating_add(1);
        *guard = Some(session);
        Ok(result)
    }
}

impl VisionProvider for GeminiLiveProvider {
    fn next_action<'a>(
        &'a self,
        req: &'a ModelRequest<'a>,
    ) -> BoxFuture<'a, Result<AgentAction, String>> {
        Box::pin(async move {
            if self.quota_until.lock().await.is_some_and(|until| Instant::now() < until) {
                return self.fallback.next_action(req).await;
            }
            let prompt = build_live_user_prompt(req);
            match self.execute_turn_with_reconnect(req, &prompt).await {
                Ok(TurnResult::ToolCall { name, args }) => {
                    parse_tool_call_to_action(&name, &args)
                        .inspect(|action| tracing::info!(tool = action.label(), "Gemini Live action"))
                        .map_err(|err| format!("Failed to parse valid AgentAction JSON: {}", redact_secret(&err, &self.api_key)))
                }
                Ok(TurnResult::Text(raw)) => match parse_action_json(&raw) {
                    Ok(action) => Ok(action),
                    Err(parse_err) => {
                        warn!("Gemini Live text could not be parsed as an action ({parse_err}); falling back to Flash.");
                        self.fallback.next_action(req).await
                    }
                },
                Ok(TurnResult::Empty { saw_audio, frame_keys }) => {
                    warn!("Empty Live response (audio={saw_audio}, {} fields). Using Flash.", frame_keys.len());
                    self.fallback.next_action(req).await
                }
                Err(err) if is_quota_error(&err) => {
                    *self.quota_until.lock().await = Some(Instant::now() + Duration::from_secs(60));
                    warn!("Live rate or quota limit reached. Using Flash for 60 seconds.");
                    self.fallback.next_action(req).await
                }
                Err(err) => Err(err),
            }
        })
    }

    fn end_task<'a>(&'a self, aborted: bool) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let mut guard = self.session.lock().await;
            let should_drop = guard.as_ref().is_some_and(|s| {
                // A used socket retains conversation and screenshots on the server,
                // even when the last response was text with no pending tool.
                aborted || should_reset_session_for_turn(true, s.pending_tool_call.is_some(), s.turns_used)
            });
            if should_drop {
                tracing::info!(aborted, "Closing Gemini Live session on task end");
                let _ = guard.take();
            }
        })
    }

    fn test_connection<'a>(&'a self) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(async move {
            let started = Instant::now();
            if let Some(until) = *self.quota_until.lock().await {
                if Instant::now() < until {
                    return Err(format_quota_cooldown(until));
                }
            }
            // A model turn here would acknowledge a pending desktop action and
            // pollute the next task. Check the socket without generating tokens.
            let mut guard = self.session.try_lock()
                .map_err(|_| "Gemini Live is busy. Test again after the current turn.")?;
            if let Some(session) = guard.as_mut() {
                let ping = async {
                    session.ws.send(Message::Ping(Vec::new().into())).await.ok()?;
                    while let Some(item) = session.ws.next().await {
                        match item.ok()? {
                            Message::Pong(_) => return Some(()),
                            Message::Ping(_) => continue,
                            _ => return None,
                        }
                    }
                    None
                };
                if matches!(timeout(Duration::from_secs(3), ping).await, Ok(Some(()))) {
                    return Ok(format!("Gemini Live session verified in {} ms", started.elapsed().as_millis()));
                }
                *guard = None;
            }
            match self.connect_and_setup().await {
                Ok(session) => {
                    *guard = Some(session);
                    Ok(format!("Connected to Gemini Live ({}) in {} ms",
                        self.config.normalized_model(), started.elapsed().as_millis()))
                }
                Err(err) => {
                    if is_quota_error(&err) {
                        *self.quota_until.lock().await = Some(Instant::now() + Duration::from_secs(60));
                    }
                    Err(err)
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_turn_sends_inline_client_content_and_one_trigger_per_observation() {
        let config = GeminiLiveConfig::default();
        let (media, first) = config.desktop_turn(None, "before", "goal");
        assert!(media.is_none());
        assert_eq!(first["clientContent"]["turnComplete"], true);
        assert_eq!(
            first["clientContent"]["turns"][0]["parts"][0]["inlineData"]["mimeType"],
            "image/jpeg"
        );
        assert_eq!(
            first["clientContent"]["turns"][0]["parts"][0]["inlineData"]["data"],
            "before"
        );
        let pending = Some(("call-1".into(), "click_xy".into()));
        let (media, next) = config.desktop_turn(pending, "after", "updated context");
        let media = media.expect("Turn 2+ should attach inline screenshot before toolResponse");
        assert!(
            media.get("realtimeInput").is_none(),
            "Turn 2+ must NOT use realtimeInput.video"
        );
        assert_eq!(media["clientContent"]["turnComplete"], false);
        assert_eq!(
            media["clientContent"]["turns"][0]["role"],
            "user"
        );
        assert_eq!(
            media["clientContent"]["turns"][0]["parts"][0]["inlineData"]["mimeType"],
            "image/jpeg"
        );
        assert_eq!(
            media["clientContent"]["turns"][0]["parts"][0]["inlineData"]["data"],
            "after"
        );
        assert!(next.get("clientContent").is_none());
        let response = &next["toolResponse"]["functionResponses"][0];
        assert_eq!(response["id"], "call-1");
        assert_eq!(response["response"]["result"], "updated context");
    }

    #[test]
    fn live_setup_enables_sliding_window_compression_and_cleans_tools() {
        let cfg = GeminiLiveConfig::default();
        let with_comp = cfg.build_live_agent_setup_payload();
        assert!(with_comp["setup"]["contextWindowCompression"]["slidingWindow"].is_object());
        let without_comp = cfg.build_live_agent_setup_payload_with(false);
        assert!(without_comp["setup"].get("contextWindowCompression").is_none());

        assert!(cfg
            .system_instruction
            .contains(crate::providers::prompts::CORE_SYSTEM_PROMPT));

        let decls = build_action_tool_declarations();
        let find_desc = |name: &str| {
            decls
                .as_array()
                .unwrap()
                .iter()
                .find(|d| d["name"] == name)
                .unwrap()["description"]
                .as_str()
                .unwrap()
                .to_string()
        };
        assert!(!find_desc("open_app").contains("ms-settings:display"));
        assert!(find_desc("open_url").contains("ms-settings:"));
        assert!(find_desc("click_element").contains("re-numbered"));
        assert!(find_desc("type_text").contains("Appends"));
        assert!(find_desc("done").contains("evidence"));
        assert!(find_desc("scroll").contains("-360"));
    }

    #[test]
    fn gemini_live_config_normalizes_model_and_urls() {
        let cfg = GeminiLiveConfig::new("gemini-live-1")
            .with_host("https://generativelanguage.googleapis.com/");
        assert_eq!(cfg.normalized_model(), "models/gemini-live-1");
        assert_eq!(cfg.host, "generativelanguage.googleapis.com");

        let url = cfg
            .websocket_url("secret-key-value")
            .expect("url should build");
        assert!(url.starts_with("wss://generativelanguage.googleapis.com/ws/"));
        assert!(url.contains("v1beta"));
        assert!(url.ends_with("?key=secret-key-value"));

        let redacted = cfg.redacted_websocket_url();
        assert!(redacted.contains("<REDACTED>"));
        assert!(!redacted.contains("secret-key-value"));

        assert!(cfg.websocket_url("   ").is_err());
    }

    #[test]
    fn gemini_live_agent_setup_uses_audio_transcription_and_all_tools() {
        let cfg = GeminiLiveConfig::new("models/gemini-live-1");
        let setup = cfg.build_live_agent_setup_payload();

        assert_eq!(setup["setup"]["model"], "models/gemini-live-1");
        assert_eq!(
            setup["setup"]["generationConfig"]["responseModalities"][0],
            "AUDIO"
        );
        assert_eq!(
            setup["setup"]["realtimeInputConfig"]["automaticActivityDetection"]["disabled"],
            true
        );
        assert!(setup["setup"]["outputAudioTranscription"].is_object());
        let img_frame = cfg.build_realtime_image_frame("jpegdata");
        assert_eq!(img_frame["realtimeInput"]["video"]["mimeType"], "image/jpeg");
        assert_eq!(img_frame["realtimeInput"]["video"]["data"], "jpegdata");
        assert!(setup["setup"]["systemInstruction"]["parts"][0]["text"]
            .as_str()
            .unwrap()
            .contains("OpenFall"));

        let decls = setup["setup"]["tools"][0]["functionDeclarations"]
            .as_array()
            .expect("functionDeclarations array");
        assert_eq!(decls.len(), 15);

        let names: Vec<&str> = decls.iter().filter_map(|d| d["name"].as_str()).collect();
        for expected in [
            "click_element",
            "click_xy",
            "double_click_xy",
            "right_click_xy",
            "type_text",
            "press_key",
            "hotkey",
            "scroll",
            "drag",
            "open_app",
            "open_url",
            "wait",
            "ask_user",
            "done",
            "fail",
        ] {
            assert!(names.contains(&expected), "missing tool '{expected}'");
        }
    }

    #[test]
    fn parses_open_app_open_url_and_detects_quota_errors() {
        assert_eq!(
            parse_tool_call_to_action("open_app", &json!({ "name": "chrome" })).unwrap(),
            AgentAction::OpenApp {
                name: "chrome".into()
            }
        );
        assert_eq!(
            parse_tool_call_to_action("open_url", &json!({ "url": "https://example.com" }))
                .unwrap(),
            AgentAction::OpenUrl {
                url: "https://example.com".into()
            }
        );
        assert!(is_quota_error(
            "Gemini Live WebSocket closed (code 1011: You exceeded your current quota)"
        ));
        assert!(is_quota_error("RESOURCE_EXHAUSTED"));
        assert!(!is_quota_error("invalid json"));
        assert!(!is_quota_error("code 1011: internal error"));
        assert!(is_quota_error("HTTP 429"));
        assert!(parse_tool_call_to_action("click_xy", &json!({"x": -1, "y": 10})).is_err());
        assert!(parse_tool_call_to_action("click_xy", &json!({"x": 1001, "y": 10})).is_err());
    }

    #[test]
    fn parses_tool_calls_to_agent_actions() {
        assert_eq!(
            parse_tool_call_to_action("click_element", &json!({ "id": 7.0 })).unwrap(),
            AgentAction::ClickElement { id: 7 }
        );
        assert_eq!(
            parse_tool_call_to_action("click_xy", &json!({ "x": "500", "y": 250 })).unwrap(),
            AgentAction::ClickXy { x: 500, y: 250 }
        );
        assert_eq!(
            parse_tool_call_to_action("type_text", &json!({ "text": "hello" })).unwrap(),
            AgentAction::TypeText {
                text: "hello".into(),
                press_enter: false,
            }
        );
        assert_eq!(
            parse_tool_call_to_action(
                "type_text",
                &json!({ "text": "search", "press_enter": true })
            )
            .unwrap(),
            AgentAction::TypeText {
                text: "search".into(),
                press_enter: true,
            }
        );
        assert_eq!(
            parse_tool_call_to_action("hotkey", &json!({ "keys": ["ctrl", "c"] })).unwrap(),
            AgentAction::Hotkey {
                keys: vec!["ctrl".into(), "c".into()]
            }
        );
        assert_eq!(
            parse_tool_call_to_action(
                "drag",
                &json!({ "from_x": 10, "from_y": 20, "to_x": 300, "to_y": 400 })
            )
            .unwrap(),
            AgentAction::Drag {
                from_x: 10,
                from_y: 20,
                to_x: 300,
                to_y: 400
            }
        );
        assert_eq!(
            parse_tool_call_to_action("done", &json!({ "summary": "All set" })).unwrap(),
            AgentAction::Done {
                summary: "All set".into()
            }
        );
        assert!(parse_tool_call_to_action("done", &json!({})).is_err());
        assert!(parse_tool_call_to_action("scroll", &json!({"delta_y": 4294967296_i64})).is_err());
        assert!(parse_tool_call_to_action("unknown_tool", &json!({})).is_err());
    }

    #[test]
    fn extracts_server_text_from_model_turn_and_output_transcription() {
        let gen_only = json!({
            "serverContent": {
                "generationComplete": true
            }
        });
        let (gen_text, gen_done) = extract_server_text(&gen_only);
        assert!(gen_text.is_empty());
        assert!(
            !gen_done,
            "generationComplete must not terminate turn before turnComplete"
        );

        let msg = json!({
            "serverContent": {
                "modelTurn": {
                    "parts": [
                        { "text": "{\"type\":\"done\"," }
                    ]
                },
                "outputTranscription": {
                    "text": "\"summary\":\"ok\"}"
                },
                "turnComplete": true
            }
        });
        let (text, done) = extract_server_text(&msg);
        assert_eq!(text, r#"{"type":"done","summary":"ok"}"#);
        assert!(done);
    }

    #[test]
    fn draining_preserves_quota_without_echoing_server_data() {
        let err = stale_server_error(&json!({"code": 429, "message": "secret"}));
        assert!(is_quota_error(err));
        assert!(!err.contains("secret"));
        assert!(!is_quota_error(stale_server_error(&json!({"code": 500}))));
    }

    #[test]
    fn extracts_tool_calls_from_all_three_wire_locations() {
        let multiple = json!({"toolCall": {"functionCalls": [{"name":"done"}, {"name":"click_xy"}]}});
        assert!(single_tool_call(&multiple).is_err());
        assert!(single_tool_call(&json!({"toolCall":{"functionCalls":[{}]},
            "serverContent":{"modelTurn":{"parts":[{"functionCall":{}}]}}})).is_err());
        let top_level = json!({
            "toolCall": {
                "functionCalls": [
                    { "id": "call-1", "name": "click_element", "args": { "id": 3 } }
                ]
            }
        });
        assert_eq!(
            tool_calls(&top_level).next().and_then(parse_function_call_obj),
            Some(("call-1".into(), "click_element".into(), json!({ "id": 3 })))
        );

        let nested_sc = json!({
            "serverContent": {
                "toolCall": {
                    "functionCalls": [
                        { "id": "call-2", "name": "press_key", "args": { "key": "enter" } }
                    ]
                }
            }
        });
        assert_eq!(
            tool_calls(&nested_sc).next().and_then(parse_function_call_obj),
            Some(("call-2".into(), "press_key".into(), json!({ "key": "enter" })))
        );

        let part_fc = json!({
            "serverContent": {
                "modelTurn": {
                    "parts": [
                        { "text": "Opening Chrome" },
                        { "functionCall": { "id": "call-3", "name": "hotkey", "args": { "keys": ["win", "r"] } } }
                    ]
                }
            }
        });
        assert_eq!(
            tool_calls(&part_fc).next().and_then(parse_function_call_obj),
            Some((
                "call-3".into(),
                "hotkey".into(),
                json!({ "keys": ["win", "r"] })
            ))
        );
    }

    #[test]
    fn live_session_is_reused_only_within_a_task_or_after_an_idle_probe() {
        assert!(should_reset_session_for_turn(true, true, 0));
        assert!(should_reset_session_for_turn(true, false, 1));
        assert!(!should_reset_session_for_turn(false, true, 2));
        assert!(!should_reset_session_for_turn(true, false, 0));
        assert!(should_reset_session_for_turn(false, false, MAX_REUSED_TURNS));
    }

    #[test]
    fn desktop_turn_emits_single_trigger_without_duplicate_client_content() {
        let cfg = GeminiLiveConfig::default();
        // With a pending tool call, send inline clientContent (turnComplete: false) + toolResponse.
        let (media, primary) = cfg.desktop_turn(
            Some(("call-7".into(), "open_app".into())),
            "ZmFrZQ==",
            "Next observation",
        );
        let media = media.unwrap();
        assert!(media.get("realtimeInput").is_none());
        assert_eq!(media["clientContent"]["turnComplete"], false);
        assert_eq!(
            media["clientContent"]["turns"][0]["parts"][0]["inlineData"]["data"],
            "ZmFrZQ=="
        );
        assert!(primary.get("toolResponse").is_some());
        assert!(primary.get("clientContent").is_none());

        // Without a pending tool call, send one atomic multimodal clientContent frame.
        let (media2, primary2) = cfg.desktop_turn(None, "ZmFrZQ==", "First observation");
        assert!(media2.is_none());
        assert_eq!(primary2["clientContent"]["turnComplete"], true);
        assert!(primary2.get("toolResponse").is_none());
    }

    #[test]
    fn live_provider_rejects_credentialed_or_query_base_urls() {
        let host = "example.org";
        for bad in [
            format!("http://{host}"),
            format!("ws://{host}"),
            format!("https://{host}?key=leak"),
            format!("https://user:pass@{host}"),
            format!("https://{host}#frag"),
        ] {
            let err = GeminiLiveProvider::new(&bad, "AIzaSecretKey".into(), "gemini-live-1".into())
                .unwrap_err();
            assert!(!err.contains("AIzaSecretKey"));
        }
        assert!(GeminiLiveProvider::new(
            "https://generativelanguage.googleapis.com",
            "AIzaSecretKey".into(),
            "gemini-live-1?bad=1".into()
        )
        .is_err());
    }

    #[test]
    fn sanitizes_server_error_and_formats_cooldown() {
        let big = json!({"message": format!("leak-key {}", "x".repeat(600))});
        let sanitized = sanitize_server_error(&big, "leak-key");
        assert!(!sanitized.contains("leak-key"));
        assert!(sanitized.contains("<REDACTED>"));
        assert!(sanitized.ends_with("..."));
        assert!(sanitized.chars().count() <= 403);

        let cooldown = format_quota_cooldown(Instant::now() + Duration::from_secs(25));
        assert!(cooldown.contains("Retry in") && cooldown.contains("s."));
    }
}
