use serde::{Deserialize, Serialize};

/// Verification outcome for a single executed desktop action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VerificationStatus {
    Verified,
    Unverified,
    Contradicted,
    NotApplicable,
}

/// Typed reason an action was intentionally not dispatched to the OS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotRunReason {
    ParseError,
    ValidationError,
    StaleTarget,
    ForegroundChanged,
    UnsafeTarget,
    NoVerifiedSubmitTarget,
    UserModifierHeld,
    UipiBlocked,
}

/// Structured execution result returned by `AgentEnvironment` implementations.
#[derive(Debug, Clone)]
pub enum ActionOutcome {
    NotRun {
        reason: NotRunReason,
        message: String,
    },
    Ran {
        cursor: Option<(i32, i32)>,
        verification: VerificationStatus,
        evidence: String,
        draft_before: Option<String>,
        draft_after: Option<String>,
        doubled_text: bool,
    },
    Refused {
        risk_class: crate::safety::RiskClass,
        message: String,
    },
    Stopped {
        abort_reason: String,
    },
}

/// Compact runtime state summarized into the prompt header for each step.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TaskState {
    pub step: usize,
    pub max_steps: usize,
    pub last_outcome: String,
    pub focused_id: Option<u32>,
    pub launched: Vec<String>,
    pub cursor: Option<(i32, i32)>,
}
