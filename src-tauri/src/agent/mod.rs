pub mod done_gate;
pub mod loop_detector;
pub mod orchestrator;
pub mod readback;
mod site_search;
pub mod types;

pub use done_gate::{evaluate_done, DoneGate, DoneGateInput, DoneVerdict};
pub use loop_detector::LoopDetector;
pub use orchestrator::{
    AgentEnvironment, AgentOrchestrator, ConfirmDecision, ConfirmRequest, ObservedScreen,
    StepRecord,
};
pub use readback::{ReadbackPollConfig, ReadbackResult, ReadbackVerifier};
pub use types::*;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentPhase {
    Idle,
    Listening,
    Observing,
    Thinking,
    Confirming,
    Acting,
    Paused,
    Done,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentStatus {
    pub phase: AgentPhase,
    pub active_provider: String,
    pub active_model: String,
    pub last_action: String,
    pub steps_completed: u32,
    pub error_message: Option<String>,
}

impl Default for AgentStatus {
    fn default() -> Self {
        Self::idle("gemini-live", "gemini-live-1")
    }
}

impl AgentStatus {
    pub fn idle(provider: impl Into<String>, model: impl Into<String>) -> Self {
        Self {
            phase: AgentPhase::Idle,
            active_provider: provider.into(),
            active_model: model.into(),
            last_action: String::new(),
            steps_completed: 0,
            error_message: None,
        }
    }
}

/// Unified action schema emitted by both Gemini Native and OpenAI-compatible models.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentAction {
    ClickElement { id: u32 },
    ClickXy { x: u32, y: u32 },
    DoubleClickXy { x: u32, y: u32 },
    RightClickXy { x: u32, y: u32 },
    TypeText {
        text: String,
        #[serde(default)]
        press_enter: bool,
    },
    PressKey { key: String },
    Hotkey { keys: Vec<String> },
    Scroll { delta_y: i32 },
    Drag { from_x: u32, from_y: u32, to_x: u32, to_y: u32 },
    OpenApp { name: String },
    OpenUrl { url: String },
    Wait { ms: u64 },
    AskUser { question: String },
    Done { summary: String },
    Fail { reason: String },
}

impl AgentAction {
    pub fn label(&self) -> &'static str {
        match self {
            Self::ClickElement { .. } => "click_element",
            Self::ClickXy { .. } => "click_xy",
            Self::DoubleClickXy { .. } => "double_click_xy",
            Self::RightClickXy { .. } => "right_click_xy",
            Self::TypeText { .. } => "type_text",
            Self::PressKey { .. } => "press_key",
            Self::Hotkey { .. } => "hotkey",
            Self::Scroll { .. } => "scroll",
            Self::Drag { .. } => "drag",
            Self::OpenApp { .. } => "open_app",
            Self::OpenUrl { .. } => "open_url",
            Self::Wait { .. } => "wait",
            Self::AskUser { .. } => "ask_user",
            Self::Done { .. } => "done",
            Self::Fail { .. } => "fail",
        }
    }

    pub fn detail(&self) -> String {
        match self {
            Self::ClickElement { id } => format!("Click UI element #{id}"),
            Self::ClickXy { x, y } => format!("Click at ({x}, {y})"),
            Self::DoubleClickXy { x, y } => format!("Double-click at ({x}, {y})"),
            Self::RightClickXy { x, y } => format!("Right-click at ({x}, {y})"),
            Self::TypeText { text, press_enter } => {
                let preview: String = text.chars().take(60).collect();
                let suffix = if *press_enter { " + Enter" } else { "" };
                if text.chars().count() > 60 {
                    format!("Type \"{preview}...\"{suffix}")
                } else {
                    format!("Type \"{preview}\"{suffix}")
                }
            }
            Self::PressKey { key } => format!("Press key {key}"),
            Self::Hotkey { keys } => format!("Hotkey {}", keys.join("+")),
            Self::Scroll { delta_y } => {
                if *delta_y < 0 {
                    format!("Scroll down ({delta_y})")
                } else {
                    format!("Scroll up (+{delta_y})")
                }
            }
            Self::Drag {
                from_x,
                from_y,
                to_x,
                to_y,
            } => format!("Drag ({from_x}, {from_y}) -> ({to_x}, {to_y})"),
            Self::OpenApp { name } => format!("Open app \"{name}\""),
            Self::OpenUrl { url } => format!("Open URL {url}"),
            Self::Wait { ms } => format!("Wait {ms}ms"),
            Self::AskUser { question } => question.clone(),
            Self::Done { summary } => summary.clone(),
            Self::Fail { reason } => reason.clone(),
        }
    }

    pub fn signature(&self) -> String {
        match self {
            Self::ClickElement { id } => format!("click_element:{id}"),
            Self::ClickXy { x, y } => format!("click_xy:{x},{y}"),
            Self::DoubleClickXy { x, y } => format!("double_click_xy:{x},{y}"),
            Self::RightClickXy { x, y } => format!("right_click_xy:{x},{y}"),
            Self::TypeText { text, press_enter } => {
                if *press_enter {
                    format!("type_text:{}:enter", text.trim())
                } else {
                    format!("type_text:{}", text.trim())
                }
            }
            Self::PressKey { key } => format!("press_key:{}", key.trim().to_ascii_lowercase()),
            Self::Hotkey { keys } => {
                let joined = keys
                    .iter()
                    .map(|k| k.trim().to_ascii_lowercase())
                    .collect::<Vec<_>>()
                    .join("+");
                format!("hotkey:{joined}")
            }
            Self::Scroll { delta_y } => format!("scroll:{delta_y}"),
            Self::Drag {
                from_x,
                from_y,
                to_x,
                to_y,
            } => format!("drag:{from_x},{from_y}->{to_x},{to_y}"),
            Self::OpenApp { name } => format!("open_app:{}", name.trim().to_ascii_lowercase()),
            Self::OpenUrl { url } => format!("open_url:{}", url.trim().to_ascii_lowercase()),
            Self::Wait { ms } => format!("wait:{ms}"),
            Self::AskUser { question } => format!("ask_user:{}", question.trim()),
            Self::Done { summary } => format!("done:{}", summary.trim()),
            Self::Fail { reason } => format!("fail:{}", reason.trim()),
        }
    }
}
