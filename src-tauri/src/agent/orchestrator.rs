use crate::agent::{
    AgentAction, AgentPhase, AgentStatus, DoneGate, DoneGateInput, DoneVerdict, LoopDetector,
    NotRunReason, ReadbackVerifier, VerificationStatus,
};
use crate::providers::{ModelRequest, VisionProvider};
use crate::safety::{is_hard_denied_action, RiskClass, TypedSecretScrubber};
use crate::uia::UiElement;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::{oneshot, Notify};
use tracing::{info, warn};

const CONTROL_FALLBACK_POLL_MS: u64 = 500;
const DEFAULT_MAX_STEPS: u32 = 25;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfirmDecision {
    AllowOnce,
    AllowTask,
    Cancel,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StepRecord {
    pub step: u32,
    pub action_label: String,
    pub detail: String,
    pub timestamp_ms: u64,
    #[serde(default)]
    pub verification: Option<crate::agent::VerificationStatus>,
    #[serde(default)]
    pub target_runtime_id: Option<Vec<i32>>,
    #[serde(default)]
    pub changed: Option<bool>,
    #[serde(default)]
    pub duration_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfirmRequest {
    pub request_id: String,
    pub action_label: String,
    pub detail: String,
    pub reason: String,
}

#[derive(Debug, Clone)]
pub struct ObservedScreen {
    pub width: u32,
    pub height: u32,
    pub jpeg_base64: String,
    pub changed: bool,
    pub foreground_title: String,
    pub elements: Vec<UiElement>,
}

impl ObservedScreen {
    pub(super) fn gained_text_focus(&self, previous: &Self) -> bool {
        let Some(now) = self.elements.iter().find(|el| el.focused_text_input) else { return false };
        let Some(old) = previous.elements.iter().find(|el| el.focused_text_input) else { return true };
        // A click can legitimately move focus from one text field to another.
        // Per-frame IDs and scrolling geometry by themselves are not identity.
        self.foreground_title != previous.foreground_title || old.role != now.role
            || (!old.name.is_empty() && !now.name.is_empty() && old.name != now.name)
    }
}

/// Only infer a contradiction from two complete values on the same visibly
/// focused control. Missing UIA values are not empty strings; unsupported
/// contenteditable controls and submitted messages need different evidence.
#[cfg(test)]
fn draft_value_unchanged(action: &AgentAction, before: &ObservedScreen, after: &ObservedScreen) -> bool {
    let AgentAction::TypeText { text, press_enter: false } = action else { return false };
    let intended = text.trim();
    if intended.is_empty() || before.foreground_title != after.foreground_title {
        return false;
    }
    let focused = |s: &ObservedScreen| s.elements.iter().position(|e| e.focused_text_input);
    let (Some(i), Some(j)) = (focused(before), focused(after)) else { return false };
    let (a, b) = (&before.elements[i], &after.elements[j]);
    if a.role != b.role || a.name != b.name || a.bounds != b.bounds {
        return false;
    }
    match (&a.value, &b.value) {
        (Some(old), Some(new)) => old == new && new.chars().count() < crate::uia::MAX_OBSERVED_VALUE_CHARS
            && !new.contains(intended),
        _ => false,
    }
}

pub trait AgentEnvironment: Send + Sync {
    fn observe(&self) -> Result<ObservedScreen, String>;
    fn browser_search_loaded(&self, _site: &str, _query: &str, _url: &reqwest::Url) -> bool {
        false
    }
    fn execute(
        &self,
        action: &AgentAction,
        elements: &[UiElement],
        speed_percent: u8,
    ) -> Result<Option<(i32, i32)>, String>;
    /// Optional structured execution hook returning [`ActionOutcome`].
    /// Implementations that override this gain typed `NotRun`/`Refused`/`Stopped`
    /// and embedded `VerificationStatus` routing.
    fn execute_outcome(
        &self,
        action: &AgentAction,
        elements: &[UiElement],
        speed_percent: u8,
    ) -> Result<crate::agent::ActionOutcome, String> {
        match self.execute(action, elements, speed_percent) {
            Ok(cursor) => Ok(crate::agent::ActionOutcome::Ran {
                cursor,
                verification: VerificationStatus::NotApplicable,
                evidence: String::new(),
                draft_before: None,
                draft_after: None,
                doubled_text: false,
            }),
            Err(err) if is_recoverable_execution_error(&err) => {
                Ok(crate::agent::ActionOutcome::NotRun {
                    reason: NotRunReason::ValidationError,
                    message: err,
                })
            }
            Err(err) => Err(err),
        }
    }
    /// Optional lightweight foreground window check `(hwnd, title)` used while
    /// waiting for browser launches without triggering full screen/UIA captures.
    fn lightweight_foreground(&self) -> Option<(usize, String)> {
        None
    }
    fn check_risk(&self, action: &AgentAction, target_label: Option<&str>) -> Option<String>;
    /// Optional typed risk classification returning `(RiskClass, reason)`.
    /// Defaults to classifying via `safety::classify_risk` or falling back to `RiskClass::Delete`.
    fn check_risk_class(
        &self,
        action: &AgentAction,
        target_label: Option<&str>,
    ) -> Option<(RiskClass, String)> {
        let reason = self.check_risk(action, target_label)?;
        let class = crate::safety::classify_risk(action, target_label, None)
            .map(|(c, _)| c)
            .unwrap_or(RiskClass::Delete);
        Some((class, reason))
    }
    fn is_aborted(&self) -> bool;
    fn abort_reason(&self) -> Option<String>;
    fn set_active(&self, active: bool);
    fn on_status(&self, status: &AgentStatus);
    fn on_step(&self, step: &StepRecord);
    fn on_confirm_request(&self, req: &ConfirmRequest);
    fn on_ripple(&self, x: i32, y: i32, label: Option<&str>);
}

struct ActiveGuard<'a> {
    env: &'a dyn AgentEnvironment,
}

impl Drop for ActiveGuard<'_> {
    fn drop(&mut self) {
        self.env.set_active(false);
    }
}

struct RunningGuard<'a> {
    flag: &'a AtomicBool,
}

impl Drop for RunningGuard<'_> {
    fn drop(&mut self) {
        self.flag.store(false, Ordering::SeqCst);
    }
}

pub struct AgentOrchestrator {
    status: Mutex<AgentStatus>,
    history: Mutex<Vec<StepRecord>>,
    running: AtomicBool,
    paused: AtomicBool,
    needs_refresh: Arc<AtomicBool>,
    stop_requested: Arc<AtomicBool>,
    resume_notify: Notify,
    control_notify: Notify,
    pending_confirm: Mutex<Option<(String, oneshot::Sender<ConfirmDecision>)>>,
    confirm_counter: AtomicU64,
    secret_scrubber: Arc<TypedSecretScrubber>,
    steering_notes: Mutex<VecDeque<String>>,
}

impl Default for AgentOrchestrator {
    fn default() -> Self {
        Self::new()
    }
}

impl AgentOrchestrator {
    pub fn new() -> Self {
        Self {
            status: Mutex::new(AgentStatus::default()),
            history: Mutex::new(Vec::new()),
            running: AtomicBool::new(false),
            paused: AtomicBool::new(false),
            needs_refresh: Arc::new(AtomicBool::new(false)),
            stop_requested: Arc::new(AtomicBool::new(false)),
            resume_notify: Notify::new(),
            control_notify: Notify::new(),
            pending_confirm: Mutex::new(None),
            confirm_counter: AtomicU64::new(1),
            secret_scrubber: Arc::new(TypedSecretScrubber::new()),
            steering_notes: Mutex::new(VecDeque::new()),
        }
    }

    pub fn secret_scrubber(&self) -> Arc<TypedSecretScrubber> {
        Arc::clone(&self.secret_scrubber)
    }

    /// Queues a user voice-steering note to be delivered immediately into the next planning step.
    pub fn enqueue_steering(&self, note: String) {
        let trimmed = note.trim();
        if trimmed.is_empty() {
            return;
        }
        let mut guard = self
            .steering_notes
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if guard.len() >= 8 {
            guard.pop_front();
        }
        guard.push_back(trimmed.to_string());
        drop(guard);
        self.control_notify.notify_waiters();
    }

    fn has_steering(&self) -> bool {
        !self.steering_notes.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
    }

    fn drain_steering(&self) -> Option<String> {
        let mut guard = self
            .steering_notes
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if guard.is_empty() {
            return None;
        }
        let notes: Vec<String> = guard.drain(..).collect();
        Some(notes.join(" | "))
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    pub fn status(&self) -> AgentStatus {
        self.status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn history(&self) -> Vec<StepRecord> {
        self.history
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn provider_history(&self) -> Vec<StepRecord> {
        let all = self.history.lock().unwrap_or_else(|e| e.into_inner());
        let start = all.len().saturating_sub(crate::providers::prompts::MAX_HISTORY_STEPS_IN_PROMPT);
        all[start..].to_vec()
    }

    pub fn reset_history(&self) {
        self.history
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    pub fn pause(&self) {
        self.paused.store(true, Ordering::SeqCst);
        self.needs_refresh.store(true, Ordering::SeqCst);
        self.control_notify.notify_waiters();
        let mut st = self.status.lock().unwrap_or_else(|e| e.into_inner());
        if matches!(
            st.phase,
            AgentPhase::Observing | AgentPhase::Thinking | AgentPhase::Acting | AgentPhase::Confirming
        ) {
            st.phase = AgentPhase::Paused;
        }
    }

    pub fn resume(&self) {
        self.paused.store(false, Ordering::SeqCst);
        self.resume_notify.notify_waiters();
        self.control_notify.notify_waiters();
    }

    pub fn stop(&self) {
        self.stop_requested.store(true, Ordering::SeqCst);
        self.paused.store(false, Ordering::SeqCst);
        self.resume_notify.notify_waiters();
        self.control_notify.notify_waiters();

        let pending = self
            .pending_confirm
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some((_, tx)) = pending {
            let _ = tx.send(ConfirmDecision::Cancel);
        }
    }

    pub fn respond_confirmation(
        &self,
        request_id: &str,
        decision: ConfirmDecision,
    ) -> Result<(), String> {
        let mut guard = self
            .pending_confirm
            .lock()
            .unwrap_or_else(|e| e.into_inner());

        let Some((pending_id, _)) = guard.as_ref() else {
            return Err("No pending confirmation request".to_string());
        };
        if pending_id != request_id {
            return Err(format!(
                "Confirmation request_id mismatch (expected '{pending_id}', got '{request_id}')"
            ));
        }

        let (_, tx) = guard.take().expect("checked Some above");
        tx.send(decision)
            .map_err(|_| "Confirmation waiter is no longer listening".to_string())
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn run_task(
        &self,
        prompt: String,
        provider: Arc<dyn VisionProvider>,
        env: Arc<dyn AgentEnvironment>,
        provider_id: String,
        model: String,
        confirm_high_risk: bool,
        speed_percent: u8,
        max_steps: u32,
    ) -> Result<AgentStatus, String> {
        if self
            .running
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Err(
                "A task is already running. Stop or wait for it to finish first.".to_string(),
            );
        }
        let _running_guard = RunningGuard { flag: &self.running };

        let max_steps = if max_steps == 0 {
            DEFAULT_MAX_STEPS
        } else {
            max_steps
        };

        self.needs_refresh.store(false, Ordering::SeqCst);
        self.stop_requested.store(false, Ordering::SeqCst);
        self.paused.store(false, Ordering::SeqCst);
        self.steering_notes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        self.pending_confirm
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        self.reset_history();

        self.update_status(env.as_ref(), |st| {
            *st = AgentStatus {
                phase: AgentPhase::Observing,
                active_provider: provider_id,
                active_model: model,
                last_action: String::new(),
                steps_completed: 0,
                error_message: None,
            };
        });

        env.set_active(true);
        let _active_guard = ActiveGuard { env: env.as_ref() };

        let result = self
            .run_task_inner(
                prompt,
                provider.clone(),
                env.clone(),
                confirm_high_risk,
                speed_percent,
                max_steps,
            )
            .await;

        let aborted = self.should_abort(env.as_ref())
            || matches!(
                result.as_ref(),
                Ok(status)
                    if (status.phase == AgentPhase::Paused && status.error_message.is_some())
                        || (status.phase == AgentPhase::Idle
                            && status.last_action == "Cancelled by user")
            )
            || result.is_err();
        provider.end_task(aborted).await;
        result
    }

    #[allow(clippy::too_many_arguments)]
    async fn run_task_inner(
        &self,
        prompt: String,
        provider: Arc<dyn VisionProvider>,
        env: Arc<dyn AgentEnvironment>,
        confirm_high_risk: bool,
        speed_percent: u8,
        max_steps: u32,
    ) -> Result<AgentStatus, String> {
        if self.should_abort(env.as_ref()) {
            return Ok(self.finish_aborted(env.as_ref()));
        }

        let mut step_started = std::time::Instant::now();
        let mut observed = match observe_blocking(&env).await {
            Ok(screen) => screen,
            Err(err) => return Err(self.finish_error(env.as_ref(), err)),
        };

        let mut loop_detector = LoopDetector::new();
        let mut done_gate = DoneGate::new();
        let mut prompt = prompt;
        let mut corrected = false;
        let goal_lower = prompt.to_lowercase();
        let search = super::site_search::SiteSearch::parse(&prompt);
        let mut pending_web_launch: Option<std::time::Instant> = None;
        let mut stuck_hint: Option<String> = None;
        let mut allow_task_risks: BTreeSet<RiskClass> = BTreeSet::new();
        let mut executed_actions: u32 = 0;
        let mut consecutive_recoverable_errors: u32 = 0;
        let mut last_action_verification: Option<VerificationStatus> = None;
        let mut last_action_doubled = false;
        let mut duplicate_submission_seen = false;
        let safety_abort = crate::safety::abort_notify();

        // Only executed actions consume the budget. Allow a final completion check.
        loop {
            let step = executed_actions.saturating_add(1);
            if !self.wait_if_paused(env.as_ref()).await {
                return Ok(self.finish_aborted(env.as_ref()));
            }

            if self.needs_refresh.swap(false, Ordering::SeqCst) {
                observed = observe_blocking(&env)
                    .await
                    .map_err(|e| self.finish_error(env.as_ref(), e))?;
                loop_detector.reset();
                stuck_hint = None;
                pending_web_launch = None;
            }
            // Do not hand a folder or a browser profile picker to the model
            // as the next interactive page after a web launch. Use lightweight
            // HWND/title polling first so we skip full GDI/UIA captures while loading.
            if let Some(steering) = self.drain_steering() {
                // Keep corrections across retries and bypass shortcuts for the original goal.
                corrected = true;
                pending_web_launch = None;
                prompt.push_str("\nUser correction (supersedes earlier instructions): ");
                prompt.push_str(&steering);
                self.update_status(env.as_ref(), |st| {
                    st.last_action = "Applying voice correction".into();
                });
            }
            if let Some(started) = pending_web_launch {
                let lw = env.lightweight_foreground();
                let browser_ready = match &lw {
                    Some((_, title)) => super::site_search::browser_title_brand(title).is_some(),
                    None => super::site_search::has_browser_tab(&observed),
                };
                if browser_ready {
                    pending_web_launch = None;
                    if lw.is_some() {
                        observed = observe_blocking(&env).await
                            .map_err(|e| self.finish_error(env.as_ref(), e))?;
                    }
                } else if started.elapsed() < Duration::from_secs(5) {
                    tokio::select! {
                        _ = tokio::time::sleep(Duration::from_millis(200)) => {}
                        _ = safety_abort.notified() => continue,
                        _ = self.control_notify.notified() => continue,
                    }
                    if lw.is_none()
                        && !self.should_abort(env.as_ref())
                        && !self.needs_refresh.load(Ordering::SeqCst)
                    {
                        observed = observe_blocking(&env).await
                            .map_err(|e| self.finish_error(env.as_ref(), e))?;
                    }
                    continue;
                }
            }
            self.update_status(env.as_ref(), |st| {
                st.phase = AgentPhase::Thinking;
                st.error_message = None;
            });

            let history_snapshot = self.provider_history();
            let req = ModelRequest {
                goal: &prompt,
                screenshot_base64: &observed.jpeg_base64,
                screen_width: observed.width,
                screen_height: observed.height,
                foreground_title: &observed.foreground_title,
                elements: &observed.elements,
                history: &history_snapshot,
                stuck_hint: stuck_hint.as_deref(),
            };

            let inference_started = std::time::Instant::now();
            let decide = async {
                if corrected {
                    return provider.next_action(&req).await;
                }
                if pending_web_launch.is_some() {
                    return Ok(AgentAction::AskUser {
                        question: "I opened the link but couldn't find an active browser tab. Bring the page forward or choose a browser profile.".into(),
                    });
                }
                if let Some(search) = &search {
                    if search.verified(&observed)
                        || (executed_actions > 0 && search.wait_for_document(env.clone()).await)
                    {
                        return Ok(AgentAction::Done { summary: "Search results are open.".into() });
                    }
                    return Ok(if executed_actions == 0 {
                        AgentAction::OpenUrl { url: search.url.to_string() }
                    } else {
                        AgentAction::AskUser {
                            question: "I couldn't verify the search. Check your default browser for a profile prompt or a page that failed to load.".into(),
                        }
                    });
                }
                if let Some(summary) = goal_visibly_satisfied(&goal_lower, &observed) {
                    return Ok(AgentAction::Done { summary });
                }
                provider.next_action(&req).await
            };
            let abort_wait = async {
                loop {
                    let abort_fut = safety_abort.notified();
                    let ctrl_fut = self.control_notify.notified();
                    if self.should_abort(env.as_ref()) || self.needs_refresh.load(Ordering::SeqCst) {
                        break;
                    }
                    tokio::select! {
                        _ = abort_fut => {}
                        _ = ctrl_fut => {}
                        _ = tokio::time::sleep(Duration::from_millis(CONTROL_FALLBACK_POLL_MS)) => {}
                    }
                }
            };
            let response = tokio::select! {
                result = decide => result,
                _ = abort_wait => continue,
            };
            if self.needs_refresh.load(Ordering::SeqCst) || self.has_steering() {
                continue;
            }
            let action = match response {
                Ok(act) => act,
                Err(err)
                    if err.contains("Failed to parse valid AgentAction JSON")
                        && consecutive_recoverable_errors < 2 =>
                {
                    consecutive_recoverable_errors += 1;
                    warn!("Recoverable parse error on step {step}");
                    observed = observe_blocking(&env)
                        .await
                        .map_err(|e| self.finish_error(env.as_ref(), e))?;
                    stuck_hint = Some(
                        "Your previous response was not valid JSON matching an AgentAction schema. Respond with ONE valid action or tool call."
                            .to_string(),
                    );
                    continue;
                }
                Err(err) => return Err(self.finish_error(env.as_ref(), err)),
            };

            if self.should_abort(env.as_ref()) {
                return Ok(self.finish_aborted(env.as_ref()));
            }

            info!(step, action = action.label(), inference_ms = inference_started.elapsed().as_millis() as u64,
                elapsed_ms = step_started.elapsed().as_millis() as u64, "Agent decision");
            match &action {
                AgentAction::Done { summary } => {
                    let clean_summary = self.secret_scrubber.scrub(summary);
                    let gate_input = DoneGateInput {
                        goal: &prompt,
                        summary: &clean_summary,
                        last_action_verification,
                        last_action_doubled,
                        retyped_duplicate_detected: duplicate_submission_seen,
                        screen: &observed,
                        already_rechecked: false,
                    };
                    if let DoneVerdict::Reject(reason) = done_gate.check(&gate_input) {
                        info!(step, reason = %reason, "DoneGate rejected premature done");
                        stuck_hint = Some(reason);
                        continue;
                    }
                    let scrubbed_done = AgentAction::Done {
                        summary: clean_summary.clone(),
                    };
                    let deterministic_done = !corrected && (goal_visibly_satisfied(&goal_lower, &observed).is_some()
                        || search.as_ref().is_some_and(|s| s.verified(&observed)));
                    let done_verification = if deterministic_done
                        || last_action_verification == Some(VerificationStatus::Verified)
                    {
                        VerificationStatus::Verified
                    } else {
                        VerificationStatus::Unverified
                    };
                    self.record_step_full(
                        env.as_ref(),
                        step,
                        &scrubbed_done,
                        true,
                        None,
                        Some(done_verification),
                        None,
                        Some(step_started.elapsed().as_millis() as u64),
                    );
                    let final_status = self.update_status(env.as_ref(), |st| {
                        st.phase = AgentPhase::Done;
                        st.last_action = clean_summary.clone();
                        st.steps_completed = executed_actions;
                        st.error_message = None;
                    });
                    info!("Agent task finished in {executed_actions} action(s)");
                    return Ok(final_status);
                }
                AgentAction::Fail { reason } => {
                    let clean_reason = self.secret_scrubber.scrub(reason);
                    let scrubbed_fail = AgentAction::Fail {
                        reason: clean_reason.clone(),
                    };
                    self.record_step_full(
                        env.as_ref(),
                        step,
                        &scrubbed_fail,
                        true,
                        None,
                        Some(VerificationStatus::Contradicted),
                        None,
                        Some(step_started.elapsed().as_millis() as u64),
                    );
                    let final_status = self.update_status(env.as_ref(), |st| {
                        st.phase = AgentPhase::Error;
                        st.last_action = clean_reason.clone();
                        st.steps_completed = executed_actions;
                        st.error_message = Some(clean_reason.clone());
                    });
                    warn!("Agent task reported failure: {clean_reason}");
                    return Ok(final_status);
                }
                AgentAction::AskUser { question } => {
                    let clean_question = self.secret_scrubber.scrub(question);
                    let scrubbed_ask = AgentAction::AskUser {
                        question: clean_question.clone(),
                    };
                    self.record_step_full(
                        env.as_ref(),
                        step,
                        &scrubbed_ask,
                        true,
                        None,
                        Some(VerificationStatus::NotApplicable),
                        None,
                        Some(step_started.elapsed().as_millis() as u64),
                    );
                    let final_status = self.update_status(env.as_ref(), |st| {
                        st.phase = AgentPhase::Paused;
                        st.last_action = clean_question.clone();
                        st.steps_completed = executed_actions;
                        st.error_message = None;
                    });
                    info!("Agent requested user input");
                    return Ok(final_status);
                }
                _ => {}
            }

            if executed_actions >= max_steps {
                break;
            }

            if let Some(reason) = loop_detector.stall_reason() {
                self.record_step(env.as_ref(), step, &AgentAction::Fail { reason: reason.into() });
                return Err(self.finish_error(env.as_ref(), reason.into()));
            }

            if loop_detector.would_repeat_without_progress(&action) {
                return Err(self.finish_error(
                    env.as_ref(),
                    "Stopped after repeated actions produced no visible progress. Check the target window and try again.".into(),
                ));
            }

            if loop_detector.should_block_blind_xy(&action) {
                if consecutive_recoverable_errors < 1 {
                    consecutive_recoverable_errors += 1;
                    stuck_hint = Some(
                        "Coordinate clicks stalled without progress. Do NOT guess coordinates — click a numbered badge ID, use direct navigation (open_app/open_url), search, or ask_user/fail."
                            .to_string(),
                    );
                    continue;
                }
                return Err(self.finish_error(
                    env.as_ref(),
                    "Stopped after repeated blind coordinate clicks without confirmed progress. Specify the control or use a numbered UI element.".into(),
                ));
            }

            if loop_detector.would_repeat_launch(&action, &observed.foreground_title) {
                if consecutive_recoverable_errors < 2 {
                    consecutive_recoverable_errors += 1;
                    // A slow launch can finish during inference. Never send the
                    // same stale frame back for another launch decision.
                    observed = observe_blocking(&env).await
                        .map_err(|e| self.finish_error(env.as_ref(), e))?;
                    stuck_hint = Some(
                        "Launch already attempted. Check this fresh view. Do not relaunch or interact with an unrelated window. If the target is loading, wait. If absent, ask_user. If ready, continue or return done."
                            .to_string(),
                    );
                    continue;
                }
                return Err(self.finish_error(
                    env.as_ref(),
                    "The same launch was requested repeatedly. Check whether the target opened behind another window."
                        .into(),
                ));
            }

            let target_runtime_id = resolve_target_runtime_id(&action, &observed.elements);
            if loop_detector.would_duplicate_submission_in_field(
                &action,
                &observed.foreground_title,
                target_runtime_id.as_deref(),
            ) {
                duplicate_submission_seen = true;
                if consecutive_recoverable_errors < 2 {
                    consecutive_recoverable_errors += 1;
                    stuck_hint = Some(
                        "That exact text was already attempted in this field. Do NOT type it again — verify the screen and call done if satisfied, or advance to the next step."
                            .to_string(),
                    );
                    continue;
                }
                return Err(self.finish_error(
                    env.as_ref(),
                    "Stopped to avoid duplicating a repeated text submission in the active window."
                        .into(),
                ));
            }

            if let Some(deny_reason) = is_hard_denied_action(&action) {
                let scrubbed = self.secret_scrubber.scrub(&deny_reason);
                self.record_step_full(
                    env.as_ref(),
                    step,
                    &AgentAction::Fail { reason: scrubbed.clone() },
                    false,
                    None,
                    Some(VerificationStatus::Contradicted),
                    target_runtime_id.clone(),
                    Some(step_started.elapsed().as_millis() as u64),
                );
                return Err(self.finish_error(env.as_ref(), scrubbed));
            }

            let target_label = resolve_target_label(&action, &observed.elements);

            if confirm_high_risk {
                if let Some((risk_class, reason)) = env.check_risk_class(&action, target_label.as_deref()) {
                    if !allow_task_risks.contains(&risk_class) {
                        let decision = self
                            .await_confirmation(
                                env.as_ref(),
                                &action,
                                target_label.as_deref(),
                                reason,
                            )
                            .await;
                        match decision {
                            Some(ConfirmDecision::AllowOnce) => {}
                            Some(ConfirmDecision::AllowTask) => {
                                allow_task_risks.insert(risk_class);
                            }
                            Some(ConfirmDecision::Cancel) => {
                                let final_status = self.update_status(env.as_ref(), |st| {
                                    st.phase = AgentPhase::Idle;
                                    st.last_action = "Cancelled by user".to_string();
                                    st.steps_completed = executed_actions;
                                    st.error_message = None;
                                });
                                return Ok(final_status);
                            }
                            None => {
                                return Ok(self.finish_aborted(env.as_ref()));
                            }
                        }
                    }
                }
            }

            if !self.wait_if_paused(env.as_ref()).await {
                return Ok(self.finish_aborted(env.as_ref()));
            }

            if self.needs_refresh.load(Ordering::SeqCst) || self.has_steering() {
                continue;
            }
            let action_display = trace_action_detail(&action, target_label.as_deref());
            self.update_status(env.as_ref(), |st| {
                st.phase = AgentPhase::Acting;
                st.last_action = action_display.clone();
            });

            let execution = execute_blocking(
                self, &env, &action, &observed.elements, speed_percent,
            ).await;
            if execution.as_ref().is_err_and(|err| err == DISPATCH_CANCELLED)
                && self.needs_refresh.load(Ordering::SeqCst)
            {
                continue;
            }
            if matches!(&execution, Ok(crate::agent::ActionOutcome::Stopped { .. }))
                || (execution.is_err() && self.should_abort(env.as_ref()))
            {
                return Ok(self.finish_aborted(env.as_ref()));
            }
            let (ripple_coords, exec_verification, exec_doubled) = match execution {
                Ok(crate::agent::ActionOutcome::Ran {
                    cursor,
                    verification,
                    doubled_text,
                    ..
                }) => (cursor, verification, doubled_text),
                Ok(crate::agent::ActionOutcome::Refused { message, .. }) => {
                    let clean = self.secret_scrubber.scrub(&message);
                    return Err(self.finish_error(env.as_ref(), clean));
                }
                Ok(crate::agent::ActionOutcome::Stopped { .. }) => {
                    return Ok(self.finish_aborted(env.as_ref()));
                }
                Ok(crate::agent::ActionOutcome::NotRun { reason, message }) => {
                    let recoverable = !matches!(
                        reason,
                        NotRunReason::UserModifierHeld | NotRunReason::UipiBlocked
                    );
                    if recoverable && consecutive_recoverable_errors < 2 {
                        consecutive_recoverable_errors += 1;
                        let clean = self.secret_scrubber.scrub(&message);
                        warn!("Recoverable action error on step {step}: {clean}");
                        self.update_status(env.as_ref(), |st| {
                            st.phase = AgentPhase::Observing;
                            st.last_action = format!("Retrying: {clean}");
                        });
                        observed = observe_blocking(&env)
                            .await
                            .map_err(|e| self.finish_error(env.as_ref(), e))?;
                        stuck_hint = Some(format!(
                            "Your previous action failed: {clean}. Check for completion first and fix the argument (for Chrome/Edge profiles use open_app with --profile-directory=\"<Name>\" or open plain \"chrome\" and click the profile card; for websites inside an active browser use Ctrl+L + type_text). Never bypass a failed target check with a guessed coordinate."
                        ));
                        continue;
                    }
                    let clean = self.secret_scrubber.scrub(&message);
                    return Err(self.finish_error(env.as_ref(), clean));
                }
                Err(err) => {
                    let clean = self.secret_scrubber.scrub(&err);
                    return Err(self.finish_error(env.as_ref(), clean));
                }
            };

            if let AgentAction::TypeText { text, .. } = &action {
                if !observed.foreground_title.trim().eq_ignore_ascii_case("run") {
                    self.secret_scrubber.record(text);
                }
            }
            consecutive_recoverable_errors = 0;

            if let Some((x, y)) = ripple_coords {
                env.on_ripple(x, y, target_label.as_deref());
            }

            if search.is_none() && matches!(&action, AgentAction::OpenUrl { url }
                if !url.trim().to_ascii_lowercase().starts_with("ms-settings:"))
            {
                pending_web_launch = Some(std::time::Instant::now());
            }
            executed_actions += 1;
            self.update_status(env.as_ref(), |st| {
                st.steps_completed = executed_actions;
                st.last_action = action_display.clone();
            });

            if self.should_abort(env.as_ref()) {
                self.record_step_full(
                    env.as_ref(),
                    step,
                    &action,
                    true,
                    target_label.as_deref(),
                    Some(exec_verification),
                    target_runtime_id.clone(),
                    Some(step_started.elapsed().as_millis() as u64),
                );
                return Ok(self.finish_aborted(env.as_ref()));
            }

            self.update_status(env.as_ref(), |st| {
                st.phase = AgentPhase::Observing;
            });

            let step_duration_ms = step_started.elapsed().as_millis() as u64;
            info!(step, elapsed_ms = step_duration_ms, "Agent step complete");
            step_started = std::time::Instant::now();
            let initial_after = match observe_blocking(&env).await {
                Ok(screen) => screen,
                Err(err) => {
                    self.record_step_full(
                        env.as_ref(),
                        step,
                        &action,
                        true,
                        target_label.as_deref(),
                        Some(exec_verification),
                        target_runtime_id.clone(),
                        Some(step_duration_ms),
                    );
                    return Err(self.finish_error(env.as_ref(), err));
                }
            };

            // Bounded deterministic readback polling accommodates delayed accessibility
            // updates without ever resending keystrokes or pressing Enter.
            let poll_env = Arc::clone(&env);
            let poll_stop = Arc::clone(&self.stop_requested);
            let poll_action = action.clone();
            let poll_before = observed.clone();
            let readback = tokio::task::spawn_blocking(move || {
                ReadbackVerifier::default().poll_with(
                    &poll_action,
                    &poll_before,
                    initial_after,
                    || poll_stop.load(Ordering::SeqCst) || poll_env.is_aborted(),
                    || poll_env.observe().ok(),
                    std::thread::sleep,
                )
            })
            .await
            .map_err(|e| self.finish_error(env.as_ref(), format!("Readback worker failed: {e}")))?;

            let next_observed = readback.screen.unwrap_or_else(|| observed.clone());
            let effective_verification = match (exec_verification, readback.status) {
                (VerificationStatus::Contradicted, _) => VerificationStatus::Contradicted,
                (VerificationStatus::Verified, VerificationStatus::NotApplicable) => {
                    VerificationStatus::Verified
                }
                (_, s) => s,
            };
            let effective_doubled = exec_doubled || readback.doubled_text;
            let draft_unverified = matches!(
                action,
                AgentAction::TypeText {
                    press_enter: false,
                    ..
                }
            ) && effective_verification == VerificationStatus::Contradicted;

            let step_changed = next_observed.changed || next_observed.gained_text_focus(&observed);
            last_action_verification = Some(effective_verification);
            last_action_doubled = effective_doubled;
            self.record_step_full(
                env.as_ref(),
                step,
                &action,
                step_changed,
                target_label.as_deref(),
                Some(effective_verification),
                target_runtime_id,
                Some(step_duration_ms),
            );
            if draft_unverified {
                if self.should_abort(env.as_ref()) {
                    return Ok(self.finish_aborted(env.as_ref()));
                }
                let question = if effective_doubled {
                    "I detected duplicated text in the focused field after typing. Check the draft before continuing; I did not retry or press Enter."
                } else {
                    "I tried typing, but the focused field still shows its previous value. Check the draft before continuing; I did not retry or press Enter."
                };
                self.record_step(env.as_ref(), step.saturating_add(1), &AgentAction::AskUser { question: question.into() });
                return Ok(self.update_status(env.as_ref(), |st| {
                    st.phase = AgentPhase::Paused;
                    st.last_action = question.into();
                    st.steps_completed = executed_actions;
                    st.error_message = None;
                }));
            }
            stuck_hint = loop_detector.observe_transition(&action, &goal_lower, &observed, &next_observed);
            if executed_actions == max_steps {
                stuck_hint = Some("Action limit reached. Verify the full goal now. Return done if satisfied, otherwise fail with what remains.".into());
            }
            observed = next_observed;
        }

        let msg = format!("Reached max steps limit ({max_steps}) without completing the task.");
        let final_status = self.update_status(env.as_ref(), |st| {
            st.phase = AgentPhase::Error;
            st.last_action = msg.clone();
            st.steps_completed = executed_actions;
            st.error_message = Some(msg);
        });
        Ok(final_status)
    }

    async fn await_confirmation(
        &self,
        env: &dyn AgentEnvironment,
        action: &AgentAction,
        target_label: Option<&str>,
        reason: String,
    ) -> Option<ConfirmDecision> {
        let seq = self.confirm_counter.fetch_add(1, Ordering::Relaxed);
        let request_id = format!("confirm-{seq}");
        let detail = format_action_detail(action, target_label);
        let req = ConfirmRequest {
            request_id: request_id.clone(),
            action_label: action.label().to_string(),
            detail: detail.clone(),
            reason,
        };

        let (tx, mut rx) = oneshot::channel();
        {
            let mut guard = self
                .pending_confirm
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            *guard = Some((request_id.clone(), tx));
        }

        self.update_status(env, |st| {
            st.phase = AgentPhase::Confirming;
            st.last_action = format!("Awaiting confirmation: {}", trace_action_detail(action, target_label));
        });
        env.on_confirm_request(&req);

        let safety_abort = crate::safety::abort_notify();
        loop {
            if self.should_abort(env) {
                self.pending_confirm
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .take();
                return None;
            }

            tokio::select! {
                res = &mut rx => {
                    return res.ok();
                }
                _ = safety_abort.notified() => {}
                _ = self.control_notify.notified() => {}
                _ = tokio::time::sleep(Duration::from_millis(CONTROL_FALLBACK_POLL_MS)) => {}
            }
        }
    }

    async fn wait_if_paused(&self, env: &dyn AgentEnvironment) -> bool {
        let safety_abort = crate::safety::abort_notify();
        let mut emitted_paused = false;
        while self.paused.load(Ordering::SeqCst) {
            if self.should_abort(env) {
                return false;
            }
            if !emitted_paused {
                self.update_status(env, |st| {
                    st.phase = AgentPhase::Paused;
                });
                emitted_paused = true;
            }
            tokio::select! {
                _ = self.resume_notify.notified() => {}
                _ = safety_abort.notified() => {}
                _ = self.control_notify.notified() => {}
                _ = tokio::time::sleep(Duration::from_millis(CONTROL_FALLBACK_POLL_MS)) => {}
            }
        }
        !self.should_abort(env)
    }

    fn should_abort(&self, env: &dyn AgentEnvironment) -> bool {
        self.stop_requested.load(Ordering::SeqCst) || env.is_aborted()
    }

    fn record_step(&self, env: &dyn AgentEnvironment, step: u32, action: &AgentAction) {
        self.record_step_full(env, step, action, true, None, None, None, None);
    }

    #[allow(clippy::too_many_arguments)]
    fn record_step_full(
        &self,
        env: &dyn AgentEnvironment,
        step: u32,
        action: &AgentAction,
        screen_changed: bool,
        target_label: Option<&str>,
        verification: Option<VerificationStatus>,
        target_runtime_id: Option<Vec<i32>>,
        duration_ms: Option<u64>,
    ) {
        let raw_detail = trace_action_detail(action, target_label);
        let mut detail = if matches!(action, AgentAction::OpenApp { .. }) {
            raw_detail
        } else {
            self.secret_scrubber.scrub(&raw_detail)
        };
        if !screen_changed
            && !matches!(
                action,
                AgentAction::Wait { .. }
                    | AgentAction::Done { .. }
                    | AgentAction::Fail { .. }
                    | AgentAction::AskUser { .. }
            )
        {
            detail.push_str(" (no screen change)");
        }
        let record = StepRecord {
            step,
            action_label: action.label().to_string(),
            detail,
            timestamp_ms: now_ms(),
            verification,
            target_runtime_id,
            changed: Some(screen_changed),
            duration_ms,
        };
        self.history
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(record.clone());
        env.on_step(&record);
    }

    fn update_status(
        &self,
        env: &dyn AgentEnvironment,
        mutate: impl FnOnce(&mut AgentStatus),
    ) -> AgentStatus {
        let snapshot = {
            let mut st = self.status.lock().unwrap_or_else(|e| e.into_inner());
            mutate(&mut st);
            st.clone()
        };
        env.on_status(&snapshot);
        snapshot
    }

    fn finish_aborted(&self, env: &dyn AgentEnvironment) -> AgentStatus {
        let reason = env
            .abort_reason()
            .unwrap_or_else(|| "Stopped by user".to_string());
        self.update_status(env, |st| {
            st.phase = AgentPhase::Paused;
            st.last_action = reason.clone();
            st.error_message = Some(reason);
        })
    }

    fn finish_error(&self, env: &dyn AgentEnvironment, err: String) -> String {
        let clean = self.secret_scrubber.scrub(&err);
        self.update_status(env, |st| {
            st.phase = AgentPhase::Error;
            st.last_action = clean.clone();
            st.error_message = Some(clean.clone());
        });
        clean
    }
}

async fn observe_blocking(env: &Arc<dyn AgentEnvironment>) -> Result<ObservedScreen, String> {
    let env = Arc::clone(env);
    tokio::task::spawn_blocking(move || env.observe())
        .await
        .map_err(|e| format!("Observation worker failed: {e}"))?
}

const DISPATCH_CANCELLED: &str = "Action cancelled before dispatch.";

async fn execute_blocking(
    control: &AgentOrchestrator,
    env: &Arc<dyn AgentEnvironment>,
    action: &AgentAction,
    elements: &[UiElement],
    speed_percent: u8,
) -> Result<crate::agent::ActionOutcome, String> {
    let env = Arc::clone(env);
    let action = action.clone();
    let elements = match &action {
        AgentAction::ClickElement { id } => elements.iter().find(|el| el.id == *id).cloned().into_iter().collect(),
        AgentAction::TypeText { .. } => elements.iter().find(|el| el.focused_text_input).cloned().into_iter().collect(),
        _ => Vec::new(),
    };
    let refresh = control.needs_refresh.clone();
    let stopped = control.stop_requested.clone();
    tokio::task::spawn_blocking(move || {
        if stopped.load(Ordering::SeqCst) || env.is_aborted() || refresh.load(Ordering::SeqCst) {
            return Err(DISPATCH_CANCELLED.into());
        }
        env.execute_outcome(&action, &elements, speed_percent)
    })
        .await
        .map_err(|e| format!("Execution worker failed: {e}"))?
}

// Generalized, conservative completion check for read-only navigation goals
// (e.g. "open bluetooth settings without changing anything",
// "open advanced display and locate refresh rate", "open notepad").
// Never short-circuits mutating, typing, clicking, or multi-step action goals.
fn goal_visibly_satisfied(goal: &str, screen: &ObservedScreen) -> Option<String> {
    if goal.contains(['\n', '\r']) {
        return None;
    }
    let cleaned = goal
        .trim()
        .trim_end_matches(['.', '!', '?'])
        .to_ascii_lowercase();
    let cleaned = [
        " without changing anything",
        " without changing it",
        " without modifying anything",
    ]
    .iter()
    .find_map(|suffix| cleaned.strip_suffix(suffix))
    .unwrap_or(&cleaned)
    .trim();

    let is_nav_prefix = [
        "open ",
        "go to ",
        "navigate to ",
        "show ",
        "locate ",
        "find ",
    ]
    .iter()
    .find_map(|prefix| cleaned.strip_prefix(prefix));
    let body = is_nav_prefix?;

    // Reject any mutating, interactive, or creative intent anywhere in the goal.
    let mutating_verbs = [
        "change", "set", "toggle", "enable", "disable", "turn on", "turn off", "type", "write",
        "enter", "send", "delete", "remove", "create", "save", "close", "install", "download",
        "click", "press", "scroll", "rename", "copy", "move", "paste", "switch to", "adjust",
        "increase", "decrease", "submit", "post", "buy", "pay", "clear", "reset", "update",
        "draw", "sketch", "paint", "play", "search", "ask", "select", "choose", "pick", "drag",
        "edit", "fill", "run", "start", "check", "read", "watch", "reply", "compose", "maximize",
        "minimize", "resize", "zoom", "sign", "login", "logout", "verify", "compare", "list",
        "count", "tell", "summarize", "explain", "answer", "inspect", "measure", "test", "debug",
        "fix", "sort", "filter", "export", "import", "upload", "print", "share", "mute", "unmute",
        "pause", "stop", "record", "capture", "screenshot", "reload", "restart",
        "uninstall", "pin", "unpin", "archive", "bookmark", "subscribe", "follow", "like", "add",
        "append", "insert", "replace", "format", "convert", "extract", "unzip", "zip", "mount",
        "connect", "disconnect", "pair", "unpair", "sign in", "log in", "sign out", "log out",
    ];
    if body
        .split(|c: char| !c.is_alphanumeric())
        .any(|tok| mutating_verbs.contains(&tok))
        || mutating_verbs
            .iter()
            .filter(|v| v.contains(' '))
            .any(|phrase| body.contains(phrase))
        || [" until ", " while ", " after ", " before ", " so that "]
            .iter()
            .any(|clause| body.contains(clause))
    {
        return None;
    }

    // Support "open <container> and locate/find/show <target>" read-only goals.
    // Reject other multi-step goals joined by "and" / "then" so we never finish prematurely.
    let (container_clause, target_clause) = if let Some((left, right)) = body
        .split_once(" and locate ")
        .or_else(|| body.split_once(" and find "))
        .or_else(|| body.split_once(" and show "))
    {
        (Some(left.trim()), right.trim())
    } else if body.contains(" and ") || body.contains(" then ") {
        return None;
    } else if let Some((left, right)) = body
        .rsplit_once(" in the ")
        .or_else(|| body.rsplit_once(" in "))
    {
        (Some(right.trim()), left.trim())
    } else {
        (None, body.trim())
    };

    let extract_keywords = |s: &str| -> Vec<String> {
        s.split(|c: char| !c.is_alphanumeric())
            .filter(|w| {
                (w.len() >= 3 || w.chars().any(|c| c.is_ascii_digit()))
                    && !matches!(
                        *w,
                        "the" | "and" | "for" | "windows" | "page" | "section" | "panel"
                            | "menu" | "tab" | "app" | "application" | "window"
                    )
            })
            .map(str::to_string)
            .collect()
    };

    let target_words = extract_keywords(target_clause);
    if target_words.is_empty() {
        return None;
    }

    let title_lower = screen.foreground_title.trim().to_ascii_lowercase();
    if title_lower.is_empty() {
        return None;
    }

    let contains_word = |text: &str, word: &str| {
        text.split(|c: char| !c.is_alphanumeric()).any(|token| token.eq_ignore_ascii_case(word))
    };
    let control_matches_all = |words: &[String], max_top: u32| -> bool {
        if words.is_empty() {
            return true;
        }
        // One source must establish the container. Background tabs and
        // navigation buttons are destinations, not evidence of arrival.
        words.iter().all(|kw| contains_word(&title_lower, kw))
            || screen.elements.iter().any(|el| {
                el.role == "heading" && el.bounds[1] < max_top
                    && words.iter().all(|kw| contains_word(&el.name, kw))
            })
    };

    if let Some(container) = container_clause {
        let container_words = extract_keywords(container);
        // Container must match foreground title or a top-level heading/control.
        if !control_matches_all(&container_words, 260) {
            return None;
        }
    }

    let wants_browser = cleaned
        .split(|c: char| !c.is_alphanumeric())
        .any(|tok| {
            matches!(
                tok,
                "chrome" | "chromium" | "edge" | "firefox" | "brave" | "opera" | "vivaldi" | "browser"
            )
        });
    let is_browser_tab = super::site_search::has_browser_tab(screen);
    if wants_browser {
        if !is_browser_tab { return None; }
        // "Chrome - Notepad" and "Chrome - Mozilla Firefox" are not Chrome.
        let actual = super::site_search::browser_title_brand(&title_lower);
        for brand in ["chrome", "chromium", "edge", "firefox", "brave", "opera", "vivaldi"] {
            if target_words.iter().any(|w| w == brand) && actual != Some(brand) {
                return None;
            }
        }
    }

    // Ignore generic container words when verifying target controls in content area.
    let wants_settings = target_words.iter().any(|w| w == "settings" || w == "setting");
    if wants_settings && (!contains_word(&title_lower, "settings") || (is_browser_tab && !wants_browser)) {
        return None;
    }
    let specific_target: Vec<String> = target_words
        .into_iter()
        .filter(|w| w != "settings" && w != "setting")
        .collect();
    if specific_target.is_empty() {
        // E.g. "open settings" — foreground title must actually contain "settings".
        return (title_lower.contains("settings") && (!is_browser_tab || wants_browser))
            .then(|| format!("Opened {}.", screen.foreground_title.trim()));
    }

    let title_hits_all = if is_browser_tab && !wants_browser {
        // For a browser tab like "Release Notes - GitHub - Google Chrome" or
        // "How to fix Notepad - Google Chrome", only accept an exact page/site
        // segment match (e.g. "Gmail" in "Gmail - Google Chrome").
        title_lower
            .replace(['\u{2014}', '\u{2013}'], " - ")
            .split(" - ")
            .map(str::trim)
            .any(|seg| {
                let seg_words = extract_keywords(seg);
                !seg_words.is_empty()
                    && seg_words.len() == specific_target.len()
                    && specific_target.iter().all(|kw| seg_words.iter().any(|sw| sw == kw))
            })
    } else {
        specific_target.iter().all(|kw| contains_word(&title_lower, kw))
    };
    if title_hits_all {
        return Some(format!(
            "{} is already open and active.",
            screen.foreground_title.trim()
        ));
    }

    // Require a non-taskbar, non-sidebar content element matching every specific keyword.
    // Ignore the left navigation rail (bounds[0] < 180) and tree items inside container apps
    // (Settings, File Explorer, etc.) so a sidebar link doesn't trigger premature completion.
    let is_sidebar_nav = |el: &UiElement| {
        (title_lower == "settings" || container_clause.is_some())
            && (el.bounds[0] < 180 || el.role == "tree_item")
    };
    if screen.elements.iter().any(|el| {
        el.bounds[1] < 930 && !is_sidebar_nav(el)
            && matches!(el.role.as_str(), "heading" | "combo_box" | "slider" | "checkbox" | "radio_button")
            && specific_target.iter().all(|kw| contains_word(&el.name, kw))
    }) {
        return Some(format!("Verified '{}' is visible in {}.", target_clause, screen.foreground_title.trim()));
    }

    None
}

fn is_recoverable_execution_error(err: &str) -> bool {
    [
        "not found in current view",
        "Unsafe or unsupported app name",
        "App name must not be empty",
        "Unsupported Settings page",
        "Use an HTTP(S) URL",
        "Use a web address",
        "Invalid web address",
        "URL must not be empty",
        "URL contains invalid",
        "Unknown virtual key",
        "Unsupported virtual key",
        "Hotkey requires at least one key",
        "Browser profile missing or ambiguous",
        "Target is behind OpenFall",
    ]
    .iter()
    .any(|needle| err.contains(needle))
}

/// Trace history is sent back to the provider and also shown outside the
/// focused confirmation dialog. Preserve intent, not the typed contents.
fn trace_action_detail(action: &AgentAction, target_label: Option<&str>) -> String {
    if let AgentAction::TypeText { text, press_enter } = action {
        let suffix = if *press_enter { " + Enter" } else { "" };
        return format!("Type {} characters{suffix}", text.chars().count());
    }
    format_action_detail(action, target_label)
}

fn format_action_detail(action: &AgentAction, target_label: Option<&str>) -> String {
    match (action, target_label.map(str::trim).filter(|l| !l.is_empty())) {
        (AgentAction::ClickElement { id }, Some(label)) => {
            format!(
                "Click UI element #{id} (\"{}\")",
                crate::uia::truncate_chars(label, 48)
            )
        }
        _ => action.detail(),
    }
}

fn resolve_target_runtime_id(action: &AgentAction, elements: &[UiElement]) -> Option<Vec<i32>> {
    match action {
        AgentAction::ClickElement { id } => elements
            .iter()
            .find(|el| el.id == *id)
            .and_then(|el| el.runtime_id.clone())
            .filter(|r| !r.is_empty()),
        AgentAction::TypeText { .. } => elements
            .iter()
            .find(|el| el.focused_text_input)
            .and_then(|el| el.runtime_id.clone())
            .filter(|r| !r.is_empty()),
        _ => None,
    }
}

fn resolve_target_label(action: &AgentAction, elements: &[UiElement]) -> Option<String> {
    match action {
        AgentAction::ClickElement { id } => elements
            .iter()
            .find(|el| el.id == *id)
            .map(|el| {
                if el.name.trim().is_empty() {
                    el.role.clone()
                } else {
                    el.name.clone()
                }
            }),
        _ => None,
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::BoxFuture;
    use std::collections::VecDeque;

    struct MockProvider {
        responses: Mutex<VecDeque<Result<AgentAction, String>>>,
        seen_hints: Mutex<Vec<Option<String>>>,
    }

    impl MockProvider {
        fn new(actions: Vec<AgentAction>) -> Self {
            Self {
                responses: Mutex::new(actions.into_iter().map(Ok).collect()),
                seen_hints: Mutex::new(Vec::new()),
            }
        }

        fn with_responses(responses: Vec<Result<AgentAction, String>>) -> Self {
            Self {
                responses: Mutex::new(VecDeque::from(responses)),
                seen_hints: Mutex::new(Vec::new()),
            }
        }

        fn seen_hints(&self) -> Vec<Option<String>> {
            self.seen_hints.lock().unwrap().clone()
        }
    }

    impl VisionProvider for MockProvider {
        fn next_action<'a>(
            &'a self,
            req: &'a ModelRequest<'a>,
        ) -> BoxFuture<'a, Result<AgentAction, String>> {
            let hint = req.stuck_hint.map(|s| s.to_string());
            self.seen_hints.lock().unwrap().push(hint);
            let next = self
                .responses
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or_else(|| Err("MockProvider exhausted".to_string()));
            Box::pin(async move { next })
        }

        fn test_connection<'a>(&'a self) -> BoxFuture<'a, Result<String, String>> {
            Box::pin(async { Ok("Mock OK".to_string()) })
        }
    }

    struct MockEnv {
        changed_sequence: Mutex<VecDeque<bool>>,
        draft_values: Mutex<VecDeque<String>>,
        last_draft: Mutex<Option<String>>,
        dispatched_focus: Mutex<Vec<bool>>,
        executed: Mutex<Vec<AgentAction>>,
        ripples: Mutex<Vec<(i32, i32, Option<String>)>>,
        confirm_requests: Mutex<Vec<ConfirmRequest>>,
        confirm_notify: Notify,
        statuses: Mutex<Vec<AgentPhase>>,
        steps: Mutex<Vec<StepRecord>>,
        aborted: AtomicBool,
        abort_reason: Mutex<Option<String>>,
        active_transitions: Mutex<Vec<bool>>,
        risk_on_label: Option<String>,
        loaded_search: Option<String>,
    }

    impl MockEnv {
        fn new() -> Self {
            Self {
                changed_sequence: Mutex::new(VecDeque::new()),
                draft_values: Mutex::new(VecDeque::new()),
                last_draft: Mutex::new(None),
                dispatched_focus: Mutex::new(Vec::new()),
                executed: Mutex::new(Vec::new()),
                ripples: Mutex::new(Vec::new()),
                confirm_requests: Mutex::new(Vec::new()),
                confirm_notify: Notify::new(),
                statuses: Mutex::new(Vec::new()),
                steps: Mutex::new(Vec::new()),
                aborted: AtomicBool::new(false),
                abort_reason: Mutex::new(None),
                active_transitions: Mutex::new(Vec::new()),
                risk_on_label: None,
                loaded_search: None,
            }
        }

        fn with_risk_keyword(mut self, keyword: &str) -> Self {
            self.risk_on_label = Some(keyword.to_string());
            self
        }

        fn with_changed_seq(mut self, seq: Vec<bool>) -> Self {
            self.changed_sequence = Mutex::new(VecDeque::from(seq));
            self
        }

        fn set_aborted(&self, reason: &str) {
            *self.abort_reason.lock().unwrap() = Some(reason.to_string());
            self.aborted.store(true, Ordering::SeqCst);
        }
    }

    impl AgentEnvironment for MockEnv {
        fn browser_search_loaded(&self, _: &str, _: &str, url: &reqwest::Url) -> bool {
            self.loaded_search.as_deref() == Some(url.as_str())
        }

        fn observe(&self) -> Result<ObservedScreen, String> {
            let changed = self
                .changed_sequence
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or(true);
            Ok(ObservedScreen {
                width: 1920,
                height: 1080,
                jpeg_base64: "fakejpeg".into(),
                changed,
                foreground_title: "Test Window".into(),
                elements: {
                    let popped = self.draft_values.lock().unwrap().pop_front();
                    let draft_val = match popped {
                        Some(v) => {
                            *self.last_draft.lock().unwrap() = Some(v.clone());
                            Some(v)
                        }
                        None => self.last_draft.lock().unwrap().clone(),
                    };
                    if let Some(value) = draft_val {
                        vec![UiElement {
                            focused_text_input: true, id: 1, role: "edit".into(), name: "Draft".into(),
                            value: Some(value), bounds: [10, 10, 300, 70],
                            ..Default::default()
                        }]
                    } else { vec![
                    UiElement {
                        focused_text_input: false,
                        id: 1,
                        role: "Button".into(),
                        name: "Open".into(),
                        value: None,
                        bounds: [10, 10, 50, 50],
                        ..Default::default()
                    },
                    UiElement {
                        focused_text_input: false,
                        id: 2,
                        role: "Button".into(),
                        name: "Delete All".into(),
                        value: None,
                        bounds: [100, 10, 200, 50],
                        ..Default::default()
                    },
                ] }
                },
            })
        }

        fn execute(
            &self,
            action: &AgentAction,
            elements: &[UiElement],
            _speed_percent: u8,
        ) -> Result<Option<(i32, i32)>, String> {
            self.dispatched_focus.lock().unwrap().push(elements.iter().any(|e| e.focused_text_input));
            self.executed.lock().unwrap().push(action.clone());
            match action {
                AgentAction::ClickElement { .. } | AgentAction::ClickXy { .. } => {
                    Ok(Some((250, 300)))
                }
                _ => Ok(None),
            }
        }

        fn check_risk(&self, _action: &AgentAction, target_label: Option<&str>) -> Option<String> {
            if let (Some(kw), Some(label)) = (&self.risk_on_label, target_label) {
                if label.contains(kw) {
                    return Some(format!("Action targets sensitive button '{label}'"));
                }
            }
            None
        }

        fn is_aborted(&self) -> bool {
            self.aborted.load(Ordering::SeqCst)
        }

        fn abort_reason(&self) -> Option<String> {
            self.abort_reason.lock().unwrap().clone()
        }

        fn set_active(&self, active: bool) {
            self.active_transitions.lock().unwrap().push(active);
        }

        fn on_status(&self, status: &AgentStatus) {
            self.statuses.lock().unwrap().push(status.phase);
        }

        fn on_step(&self, step: &StepRecord) {
            self.steps.lock().unwrap().push(step.clone());
        }

        fn on_confirm_request(&self, req: &ConfirmRequest) {
            self.confirm_requests.lock().unwrap().push(req.clone());
            self.confirm_notify.notify_waiters();
        }

        fn on_ripple(&self, x: i32, y: i32, label: Option<&str>) {
            self.ripples
                .lock()
                .unwrap()
                .push((x, y, label.map(|s| s.to_string())));
        }
    }

    #[test]
    fn generalized_completion_verifies_read_only_goals_without_hardcoding() {
        let mut screen = MockEnv::new().observe().unwrap();
        screen.foreground_title = "Settings".into();
        screen.elements[0].role = "button".into();
        screen.elements[0].name = "Advanced display".into();
        screen.elements[0].bounds = [220, 40, 500, 90];
        screen.elements[1].role = "hyperlink".into();
        screen.elements[1].name = "Choose a refresh rate".into();
        screen.elements[1].bounds = [220, 260, 520, 310];

        let goal = "open refresh rate in the settings";
        // A hyperlink alone in a Settings subpage does not prove the control loaded.
        assert!(goal_visibly_satisfied(goal, &screen).is_none());
        screen.elements[1].role = "combo_box".into();
        assert!(goal_visibly_satisfied(goal, &screen).is_some());

        // Sidebar link (bounds[0] < 180) must never trigger premature completion.
        screen.elements[1].bounds = [20, 260, 160, 310];
        assert!(goal_visibly_satisfied(goal, &screen).is_none());
        screen.elements[1].bounds = [220, 260, 520, 310];

        // Mutating or multi-step goals must never short-circuit.
        assert!(goal_visibly_satisfied("open refresh rate and set 60 Hz", &screen).is_none());
        assert!(goal_visibly_satisfied("open notepad and type hello world", &screen).is_none());
        assert!(goal_visibly_satisfied("what is the refresh rate?", &screen).is_none());

        // Bluetooth settings without changing anything
        screen.elements[0].role = "heading".into();
        screen.elements[0].name = "Bluetooth & devices".into();
        assert!(goal_visibly_satisfied(
            "open bluetooth settings without changing anything",
            &screen
        )
        .is_some());

        screen.foreground_title = "Home - File Explorer".into();
        for role in ["list_item", "button", "hyperlink", "tab_item", "edit"] {
            screen.elements[0].name = "Downloads".into();
            screen.elements[0].role = role.into();
            assert!(goal_visibly_satisfied("open downloads", &screen).is_none());
        }
        screen.foreground_title = "Notepad++ backup - Chrome".into();
        assert!(goal_visibly_satisfied("open note", &screen).is_none());
        screen.foreground_title = "Profile 1 - Chrome".into();
        assert!(goal_visibly_satisfied("open profile 2", &screen).is_none());
        assert!(goal_visibly_satisfied("open chrome settings", &screen).is_none());

        // Already-open app/folder matched by foreground title
        let mut explorer = MockEnv::new().observe().unwrap();
        explorer.foreground_title = "Downloads - File Explorer".into();
        assert!(goal_visibly_satisfied("open downloads", &explorer).is_some());
    }

    #[tokio::test]
    async fn web_launch_waits_without_typing_into_unrelated_window_and_can_stop() {
        let orch = AgentOrchestrator::new();
        let provider = Arc::new(MockProvider::new(vec![
            AgentAction::OpenUrl { url: "https://example.org".into() },
            AgentAction::TypeText { text: "wrong window".into(), press_enter: true },
        ]));
        let env = Arc::new(MockEnv::new());
        let task = orch.run_task(
            "Search the example site".into(), provider.clone(), env.clone(),
            "test".into(), "test".into(), true, 70, 5,
        );
        let stop = async {
            while env.executed.lock().unwrap().is_empty() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
            orch.stop();
        };
        tokio::time::timeout(Duration::from_secs(2), async {
            let _ = tokio::join!(task, stop);
        }).await.unwrap();
        assert_eq!(env.executed.lock().unwrap().len(), 1);
        assert_eq!(provider.seen_hints().len(), 1);
    }

    #[tokio::test]
    async fn direct_search_opens_one_url_and_stops_even_if_a_folder_has_focus() {
        let orch = AgentOrchestrator::new();
        let provider = Arc::new(MockProvider::new(vec![
            AgentAction::OpenApp { name: "explorer".into() },
            AgentAction::ClickXy { x: 100, y: 200 },
        ]));
        let url = "https://www.twitch.tv/search?term=kai+cenat";
        let env = Arc::new(MockEnv {
            loaded_search: Some(url.into()),
            ..MockEnv::new()
        });
        let status = orch.run_task(
            "Open twich adn search for kai cenat".into(),
            provider.clone(), env.clone(), "test".into(), "test".into(), true, 70, 1,
        ).await.unwrap();
        assert_eq!(status.phase, AgentPhase::Done);
        assert_eq!(status.steps_completed, 1);
        assert!(provider.seen_hints().is_empty());
        let actions = env.executed.lock().unwrap();
        assert!(matches!(actions.as_slice(), [AgentAction::OpenUrl { url: target }] if target == url));
    }

    #[tokio::test]
    async fn queued_input_respects_pause_resume_stop_and_takeover() {
        let control = AgentOrchestrator::new();
        let mock = Arc::new(MockEnv::new());
        let env: Arc<dyn AgentEnvironment> = mock.clone();
        let action = AgentAction::PressKey { key: "enter".into() };
        control.pause();
        control.resume();
        assert!(execute_blocking(&control, &env, &action, &[], 70).await.is_err());
        control.needs_refresh.store(false, Ordering::SeqCst);
        control.stop();
        assert!(execute_blocking(&control, &env, &action, &[], 70).await.is_err());
        mock.set_aborted("mouse_takeover");
        assert!(execute_blocking(&AgentOrchestrator::new(), &env, &action, &[], 70).await.is_err());
        assert!(mock.executed.lock().unwrap().is_empty());
    }

    #[test]
    fn browser_name_in_document_or_other_browser_tab_is_not_completion() {
        let mut screen = MockEnv::new().observe().unwrap();
        for title in ["Chrome - Notepad", "Chrome - Mozilla Firefox", "Chrome profile picker"] {
            screen.foreground_title = title.into();
            assert!(goal_visibly_satisfied("open chrome", &screen).is_none());
        }
        screen.foreground_title = "New tab - Google Chrome".into();
        assert!(goal_visibly_satisfied("open chrome", &screen).is_some());
    }

    #[test]
    fn provider_history_copies_only_the_visible_tail_without_truncating_the_trace() {
        let orch = AgentOrchestrator::new();
        let env = MockEnv::new();
        for n in 1..=50 {
            orch.record_step(&env, n, &AgentAction::Wait { ms: 0 });
        }
        let short = orch.provider_history();
        assert_eq!(short.len(), crate::providers::prompts::MAX_HISTORY_STEPS_IN_PROMPT);
        assert_eq!(short.last().unwrap().step, 50);
        assert_eq!(short.first().unwrap().step, 51 - short.len() as u32);
        assert_eq!(orch.history().len(), 50);
    }

    #[test]
    fn typed_content_is_not_echoed_into_trace_but_approval_is_informed() {
        let a = AgentAction::TypeText { text: "draft-example".into(), press_enter: true };
        assert_eq!(trace_action_detail(&a, None), "Type 13 characters + Enter");
        assert!(format_action_detail(&a, None).contains("draft-example"));
    }

    #[test]
    fn focused_field_switch_is_progress_but_geometry_or_id_churn_is_not() {
        let env = MockEnv::new();
        *env.draft_values.lock().unwrap() = ["x".to_string()].into();
        let before = env.observe().unwrap();
        let mut after = before.clone();
        after.elements[0].id += 1;
        after.elements[0].bounds[1] += 15;
        assert!(!after.gained_text_focus(&before));
        after.elements[0].name = "Subject".into();
        assert!(after.gained_text_focus(&before));
        let draft = AgentAction::TypeText { text: "hello".into(), press_enter: false };
        assert!(!draft_value_unchanged(&draft, &before, &after));
        let mut inaccessible = before.clone();
        inaccessible.elements[0].value = None;
        assert!(!draft_value_unchanged(&draft, &before, &inaccessible));
        let submitted = AgentAction::TypeText { text: "hello".into(), press_enter: true };
        assert!(!draft_value_unchanged(&submitted, &before, &before));
    }

    #[tokio::test]
    async fn draft_outcome_uses_bounded_local_evidence_before_model_done() {
        for (values, phase, calls) in [
            (["", "", ""], AgentPhase::Paused, 1),
            (["old", "old", "old Bonjour"], AgentPhase::Done, 2),
        ] {
            let env = Arc::new(MockEnv::new());
            *env.draft_values.lock().unwrap() = values.map(String::from).into();
            let provider = Arc::new(MockProvider::new(vec![
                AgentAction::TypeText { text: "Bonjour".into(), press_enter: false },
                AgentAction::Done { summary: "Draft written".into() },
            ]));
            let status = AgentOrchestrator::new().run_task(
                "Draft Bonjour".into(), provider.clone(), env.clone(),
                "mock".into(), "mock".into(), false, 70, 1,
            ).await.unwrap();
            assert_eq!(status.phase, phase);
            assert_eq!(env.executed.lock().unwrap().len(), 1);
            assert_eq!(provider.seen_hints().len(), calls);
            assert_eq!(*env.dispatched_focus.lock().unwrap(), [true]);
            assert!(env.draft_values.lock().unwrap().is_empty());
        }
    }

    #[tokio::test]
    async fn happy_path_multi_step_completion() {
        let orch = AgentOrchestrator::new();
        let provider = Arc::new(MockProvider::new(vec![
            AgentAction::ClickElement { id: 1 },
            AgentAction::TypeText {
                text: "hello".into(),
                press_enter: false,
            },
            AgentAction::Done {
                summary: "Completed task".into(),
            },
        ]));
        let env = Arc::new(MockEnv::new());

        let result = orch
            .run_task(
                "Type hello".into(),
                provider,
                env.clone(),
                "gemini-flash".into(),
                "gemini-2.5-flash".into(),
                true,
                70,
                2,
            )
            .await
            .expect("task should succeed");

        assert_eq!(result.phase, AgentPhase::Done);
        assert_eq!(result.steps_completed, 2);
        assert_eq!(result.last_action, "Completed task");
        assert!(result.error_message.is_none());
        assert_eq!(env.executed.lock().unwrap().len(), 2);
        assert_eq!(env.ripples.lock().unwrap().len(), 1);
        assert_eq!(*env.active_transitions.lock().unwrap(), vec![true, false]);
        assert_eq!(orch.history().len(), 3);
    }

    #[tokio::test]
    async fn stops_different_clicks_despite_hover_changes() {
        let orch = AgentOrchestrator::new();
        let actions = (1..=10).map(|i| AgentAction::ClickXy { x: i * 80, y: 350 }).collect();
        let provider = Arc::new(MockProvider::new(actions));
        let env = Arc::new(MockEnv::new().with_changed_seq(vec![true; 12]));
        let result = orch.run_task(
            "Open refresh rate".into(), provider.clone(), env.clone(), "test".into(),
            "test".into(), false, 70, 25,
        ).await;
        // Stops early after 2 stalled blind coordinate clicks + 1 ignored refusal
        assert!(result.unwrap_err().contains("blind coordinate clicks"));
        assert_eq!(env.executed.lock().unwrap().len(), 2);
        assert!(provider.seen_hints()[2].as_deref().unwrap().contains("Settings search"));
    }

    #[tokio::test]
    async fn blocks_fourth_unchanged_click_and_over_budget_actions() {
        for (limit, expected) in [(1, 1), (10, 3)] {
            let orch = AgentOrchestrator::new();
            let provider = Arc::new(MockProvider::new(vec![AgentAction::ClickElement { id: 1 }; 4]));
            let env = Arc::new(MockEnv::new().with_changed_seq(vec![false; 5]));
            let _ = orch.run_task(
                "Click open".into(), provider, env.clone(), "test".into(), "test".into(),
                false, 70, limit,
            ).await;
            assert_eq!(orch.status().phase, AgentPhase::Error);
            assert_eq!(env.executed.lock().unwrap().len(), expected);
        }
    }

    #[tokio::test]
    async fn loop_detector_injects_hint_after_three_repeats() {
        let orch = AgentOrchestrator::new();
        let repeat = AgentAction::ClickElement { id: 1 };
        let provider = Arc::new(MockProvider::new(vec![
            repeat.clone(),
            repeat.clone(),
            repeat.clone(),
            AgentAction::Done {
                summary: "Recovered".into(),
            },
            AgentAction::Done {
                summary: "Recovered after recheck".into(),
            },
        ]));
        let env = Arc::new(MockEnv::new().with_changed_seq(vec![true, false, false, false]));

        let result = orch
            .run_task(
                "Click open".into(),
                provider.clone(),
                env,
                "gemini-flash".into(),
                "gemini-2.5-flash".into(),
                false,
                70,
                10,
            )
            .await
            .expect("task should succeed");

        assert_eq!(result.phase, AgentPhase::Done);
        let hints = provider.seen_hints();
        assert_eq!(hints.len(), 5);
        assert!(hints[0].is_none());
        assert!(hints[1].is_none());
        assert!(hints[2].as_deref().unwrap().contains("Stop guessing"));
        assert!(hints[3].as_deref().unwrap().contains("click_element:1"));
        assert!(hints[4].as_deref().unwrap().contains("Done rejected"));
    }

    #[tokio::test]
    async fn high_risk_allow_once_executes_and_cancel_stops() {
        // Case 1: AllowOnce executes the risky action and continues.
        let orch = Arc::new(AgentOrchestrator::new());
        let provider = Arc::new(MockProvider::new(vec![
            AgentAction::ClickElement { id: 2 },
            AgentAction::Done {
                summary: "Deleted after approval".into(),
            },
        ]));
        let env = Arc::new(MockEnv::new().with_risk_keyword("Delete"));

        let orch_responder = orch.clone();
        let env_responder = env.clone();
        let responder = tokio::spawn(async move {
            loop {
                let req = env_responder.confirm_requests.lock().unwrap().first().cloned();
                if let Some(req) = req {
                    orch_responder
                        .respond_confirmation(&req.request_id, ConfirmDecision::AllowOnce)
                        .expect("respond should succeed");
                    break;
                }
                tokio::select! {
                    _ = env_responder.confirm_notify.notified() => {}
                    _ = tokio::time::sleep(Duration::from_millis(10)) => {}
                }
            }
        });

        let result = orch
            .run_task(
                "Delete item".into(),
                provider,
                env.clone(),
                "gemini-flash".into(),
                "gemini-2.5-flash".into(),
                true,
                70,
                10,
            )
            .await
            .expect("task should succeed");
        responder.await.unwrap();

        assert_eq!(result.phase, AgentPhase::Done);
        assert_eq!(env.executed.lock().unwrap().len(), 1);

        // Case 2: Cancel skips execution and exits cleanly.
        let orch2 = Arc::new(AgentOrchestrator::new());
        let provider2 = Arc::new(MockProvider::new(vec![
            AgentAction::ClickElement { id: 2 },
            AgentAction::Done {
                summary: "Should never reach".into(),
            },
        ]));
        let env2 = Arc::new(MockEnv::new().with_risk_keyword("Delete"));

        let orch2_responder = orch2.clone();
        let env2_responder = env2.clone();
        let responder2 = tokio::spawn(async move {
            loop {
                let req = env2_responder.confirm_requests.lock().unwrap().first().cloned();
                if let Some(req) = req {
                    orch2_responder
                        .respond_confirmation(&req.request_id, ConfirmDecision::Cancel)
                        .expect("cancel should succeed");
                    break;
                }
                tokio::select! {
                    _ = env2_responder.confirm_notify.notified() => {}
                    _ = tokio::time::sleep(Duration::from_millis(10)) => {}
                }
            }
        });

        let result2 = orch2
            .run_task(
                "Delete item".into(),
                provider2,
                env2.clone(),
                "gemini-flash".into(),
                "gemini-2.5-flash".into(),
                true,
                70,
                10,
            )
            .await
            .expect("cancelled task returns Ok");
        responder2.await.unwrap();

        assert_eq!(result2.phase, AgentPhase::Idle);
        assert_eq!(result2.last_action, "Cancelled by user");
        assert!(env2.executed.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn immediate_abort_exits_without_calling_provider() {
        let orch = AgentOrchestrator::new();
        let provider = Arc::new(MockProvider::new(vec![AgentAction::Done {
            summary: "Should not run".into(),
        }]));
        let env = Arc::new(MockEnv::new());
        env.set_aborted("Double-Esc pressed");

        let result = orch
            .run_task(
                "Anything".into(),
                provider.clone(),
                env.clone(),
                "gemini-flash".into(),
                "gemini-2.5-flash".into(),
                true,
                70,
                10,
            )
            .await
            .expect("abort should return Ok");

        assert_eq!(result.phase, AgentPhase::Paused);
        assert_eq!(result.error_message.as_deref(), Some("Double-Esc pressed"));
        assert!(provider.seen_hints().is_empty());
        assert_eq!(*env.active_transitions.lock().unwrap(), vec![true, false]);
    }

    #[tokio::test]
    async fn discards_action_planned_before_pause() {
        struct PausingProvider(Arc<AgentOrchestrator>, AtomicBool);
        impl VisionProvider for PausingProvider {
            fn next_action<'a>(&'a self, _: &'a ModelRequest<'a>) -> BoxFuture<'a, Result<AgentAction, String>> {
                Box::pin(async move {
                    if self.1.swap(false, Ordering::SeqCst) {
                        self.0.pause();
                        self.0.resume();
                        Ok(AgentAction::ClickElement { id: 1 })
                    } else {
                        Ok(AgentAction::Done { summary: "Already open".into() })
                    }
                })
            }

            fn test_connection(&self) -> BoxFuture<'_, Result<String, String>> {
                unreachable!()
            }
        }

        let orch = Arc::new(AgentOrchestrator::new());
        let env = Arc::new(MockEnv::new());
        let result = orch.run_task(
            "Open".into(), Arc::new(PausingProvider(orch.clone(), AtomicBool::new(true))), env.clone(),
            "test".into(), "test".into(), false, 70, 1,
        ).await.unwrap();
        assert_eq!(result.phase, AgentPhase::Done);
        assert!(env.executed.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn stopping_interrupts_in_flight_provider() {
        struct PendingProvider;
        impl VisionProvider for PendingProvider {
            fn next_action<'a>(&'a self, _: &'a ModelRequest<'a>) -> BoxFuture<'a, Result<AgentAction, String>> {
                Box::pin(std::future::pending())
            }

            fn test_connection(&self) -> BoxFuture<'_, Result<String, String>> {
                unreachable!()
            }
        }

        let orch = AgentOrchestrator::new();
        let env = Arc::new(MockEnv::new());
        let run = orch.run_task(
            "Open".into(), Arc::new(PendingProvider), env.clone(),
            "test".into(), "test".into(), false, 70, 1,
        );
        let stop = async {
            while orch.status().phase != AgentPhase::Thinking {
                tokio::task::yield_now().await;
            }
            orch.stop();
        };
        let (result, ()) = tokio::time::timeout(Duration::from_secs(2), async {
            tokio::join!(run, stop)
        }).await.expect("Stop should not wait for a network response");
        assert_eq!(result.unwrap().phase, AgentPhase::Paused);
        assert!(!orch.is_running());
        assert!(env.executed.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn rejects_concurrent_run_task() {
        let orch = Arc::new(AgentOrchestrator::new());
        let provider = Arc::new(MockProvider::new(vec![AgentAction::ClickElement { id: 2 }]));
        let env = Arc::new(MockEnv::new().with_risk_keyword("Delete"));

        let orch_task = orch.clone();
        let env_task = env.clone();
        let handle = tokio::spawn(async move {
            orch_task
                .run_task(
                    "First task".into(),
                    provider,
                    env_task,
                    "gemini-live".into(),
                    "gemini-live-1".into(),
                    true,
                    70,
                    5,
                )
                .await
        });

        // Wait until first task reaches confirmation wait (with bounded timeout).
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if !env.confirm_requests.lock().unwrap().is_empty() {
                    break;
                }
                tokio::select! {
                    _ = env.confirm_notify.notified() => {}
                    _ = tokio::time::sleep(Duration::from_millis(10)) => {}
                }
            }
        })
        .await
        .expect("first task should reach confirmation wait");
        assert!(orch.is_running());

        let second = orch
            .run_task(
                "Second task".into(),
                Arc::new(MockProvider::new(vec![AgentAction::Done {
                    summary: "nope".into(),
                }])),
                Arc::new(MockEnv::new()),
                "gemini-live".into(),
                "gemini-live-1".into(),
                true,
                70,
                5,
            )
            .await;
        assert!(second.is_err());

        orch.stop();
        let _ = handle.await.unwrap();
        assert!(!orch.is_running());
    }

    #[tokio::test]
    async fn single_parse_error_recovers_and_completes() {
        let orch = AgentOrchestrator::new();
        let provider = Arc::new(MockProvider::with_responses(vec![
            Err("Failed to parse valid AgentAction JSON from model output: oops".into()),
            Ok(AgentAction::Done {
                summary: "Recovered".into(),
            }),
        ]));
        let env = Arc::new(MockEnv::new());

        let result = orch
            .run_task(
                "Do something".into(),
                provider.clone(),
                env,
                "gemini-flash".into(),
                "gemini-2.5-flash".into(),
                false,
                70,
                1,
            )
            .await
            .expect("single parse error should recover");

        assert_eq!(result.phase, AgentPhase::Done);
        assert_eq!(result.last_action, "Recovered");
        let hints = provider.seen_hints();
        assert_eq!(hints.len(), 2);
        assert!(hints[0].is_none());
        assert!(hints[1]
            .as_deref()
            .unwrap()
            .contains("not valid JSON matching an AgentAction schema"));
    }

    #[tokio::test]
    async fn three_consecutive_parse_errors_fail_with_error_phase() {
        let orch = AgentOrchestrator::new();
        let parse_err = "Failed to parse valid AgentAction JSON from model output: bad";
        let provider = Arc::new(MockProvider::with_responses(vec![
            Err(parse_err.into()),
            Err(parse_err.into()),
            Err(parse_err.into()),
            Ok(AgentAction::Done {
                summary: "Should not reach".into(),
            }),
        ]));
        let env = Arc::new(MockEnv::new());

        let err = orch
            .run_task(
                "Do something".into(),
                provider.clone(),
                env,
                "gemini-flash".into(),
                "gemini-2.5-flash".into(),
                false,
                70,
                10,
            )
            .await
            .expect_err("three consecutive parse errors should fail");

        assert!(err.contains("Failed to parse valid AgentAction JSON"));
        assert_eq!(orch.status().phase, AgentPhase::Error);
        assert_eq!(provider.seen_hints().len(), 3);
    }

    #[test]
    fn goal_visibly_satisfied_rejects_creative_and_compound_goals() {
        let mut paint = MockEnv::new().observe().unwrap();
        paint.foreground_title = "Untitled - Paint".into();
        assert!(goal_visibly_satisfied("open paint and draw a house", &paint).is_none());
        assert!(goal_visibly_satisfied("open paint and sketch a cat", &paint).is_none());

        let mut chrome = MockEnv::new().observe().unwrap();
        chrome.foreground_title = "New Tab - Google Chrome".into();
        assert!(goal_visibly_satisfied("open chrome and search weather", &chrome).is_none());
        assert!(goal_visibly_satisfied("open chrome and visit gemini", &chrome).is_none());
        assert!(goal_visibly_satisfied("open chrome then maximize", &chrome).is_none());
        assert!(goal_visibly_satisfied("open downloads to verify files", &chrome).is_none());
        assert!(goal_visibly_satisfied("open settings\nand click bluetooth", &chrome).is_none());

        // Browser tabs discussing an app must not satisfy opening that desktop app or Windows Settings.
        let mut browser_article = MockEnv::new().observe().unwrap();
        browser_article.foreground_title = "How to fix Notepad - Google Chrome".into();
        assert!(goal_visibly_satisfied("open notepad", &browser_article).is_none());
        browser_article.foreground_title = "Release Notes - GitHub - Google Chrome".into();
        assert!(goal_visibly_satisfied("open notes", &browser_article).is_none());
        browser_article.foreground_title = "Chrome Settings - Google Chrome".into();
        assert!(goal_visibly_satisfied("open settings", &browser_article).is_none());
        // Exact web-app tab segment still satisfies opening that web app.
        browser_article.foreground_title = "Gmail - Google Chrome".into();
        assert!(goal_visibly_satisfied("open gmail", &browser_article).is_some());
    }

    #[test]
    fn recoverable_execution_errors_match_input_validation_messages() {
        for msg in [
            "UI element [4] not found in current view",
            "Unsupported virtual key: 'page_down'",
            "Unsupported virtual key in hotkey: 'ctrl+alt'",
            "Hotkey requires at least one key",
            "Browser profile missing or ambiguous. Specify its unique name or directory.",
            "Invalid web address",
            "Target is behind OpenFall. Move the command bar and retry.",
        ] {
            assert!(is_recoverable_execution_error(msg), "should recover: {msg}");
        }
        for fatal in [
            "Cursor moved away from the click target. Click cancelled.",
            "Text entered, but focus changed or the task stopped. Enter was cancelled.",
            "SendInput injected 0/2 events",
        ] {
            assert!(!is_recoverable_execution_error(fatal), "must not silently retry: {fatal}");
        }
    }

    #[tokio::test]
    async fn confirmation_request_includes_resolved_target_label() {
        let orch = Arc::new(AgentOrchestrator::new());
        let provider = Arc::new(MockProvider::new(vec![
            AgentAction::ClickElement { id: 2 },
            AgentAction::Done {
                summary: "Done".into(),
            },
        ]));
        let env = Arc::new(MockEnv::new().with_risk_keyword("Delete"));

        let orch_responder = orch.clone();
        let env_responder = env.clone();
        let responder = tokio::spawn(async move {
            loop {
                let req = env_responder.confirm_requests.lock().unwrap().first().cloned();
                if let Some(req) = req {
                    orch_responder
                        .respond_confirmation(&req.request_id, ConfirmDecision::AllowOnce)
                        .expect("respond should succeed");
                    break;
                }
                tokio::select! {
                    _ = env_responder.confirm_notify.notified() => {}
                    _ = tokio::time::sleep(Duration::from_millis(10)) => {}
                }
            }
        });

        let _ = orch
            .run_task(
                "Delete item".into(),
                provider,
                env.clone(),
                "gemini-flash".into(),
                "gemini-2.5-flash".into(),
                true,
                70,
                5,
            )
            .await
            .expect("task should complete");
        responder.await.unwrap();

        let reqs = env.confirm_requests.lock().unwrap();
        assert_eq!(reqs.len(), 1);
        assert!(
            reqs[0].detail.contains("Delete All"),
            "expected resolved label in confirmation detail, got: {}",
            reqs[0].detail
        );
    }

    #[tokio::test]
    async fn stops_instead_of_executing_third_duplicate_submission() {
        let orch = AgentOrchestrator::new();
        let dup = AgentAction::TypeText {
            text: "same text".into(),
            press_enter: true,
        };
        let provider = Arc::new(MockProvider::new(vec![
            dup.clone(),
            dup.clone(),
            dup.clone(),
            dup.clone(),
        ]));
        let env = Arc::new(MockEnv::new());

        let err = orch
            .run_task(
                "Submit once".into(),
                provider,
                env.clone(),
                "gemini-flash".into(),
                "gemini-2.5-flash".into(),
                false,
                70,
                10,
            )
            .await
            .expect_err("repeated duplicate submission should stop with error");

        assert!(err.contains("duplicating a repeated text submission"));
        assert_eq!(env.executed.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn allow_task_is_scoped_to_risk_class() {
        struct MultiRiskEnv {
            inner: MockEnv,
        }
        impl AgentEnvironment for MultiRiskEnv {
            fn observe(&self) -> Result<ObservedScreen, String> {
                self.inner.observe()
            }
            fn execute(&self, action: &AgentAction, elements: &[UiElement], speed: u8) -> Result<Option<(i32, i32)>, String> {
                self.inner.execute(action, elements, speed)
            }
            fn check_risk(&self, _: &AgentAction, _: Option<&str>) -> Option<String> {
                unreachable!()
            }
            fn check_risk_class(&self, action: &AgentAction, _: Option<&str>) -> Option<(RiskClass, String)> {
                match action {
                    AgentAction::ClickElement { id: 1 } => Some((RiskClass::Delete, "Delete action".into())),
                    AgentAction::ClickElement { id: 2 } => Some((RiskClass::Send, "Send action".into())),
                    _ => None,
                }
            }
            fn is_aborted(&self) -> bool { self.inner.is_aborted() }
            fn abort_reason(&self) -> Option<String> { self.inner.abort_reason() }
            fn set_active(&self, active: bool) { self.inner.set_active(active) }
            fn on_status(&self, st: &AgentStatus) { self.inner.on_status(st) }
            fn on_step(&self, s: &StepRecord) { self.inner.on_step(s) }
            fn on_confirm_request(&self, req: &ConfirmRequest) { self.inner.on_confirm_request(req) }
            fn on_ripple(&self, x: i32, y: i32, label: Option<&str>) { self.inner.on_ripple(x, y, label) }
        }

        let orch = Arc::new(AgentOrchestrator::new());
        let env = Arc::new(MultiRiskEnv { inner: MockEnv::new() });
        let provider = Arc::new(MockProvider::new(vec![
            AgentAction::ClickElement { id: 1 }, // Delete -> AllowTask
            AgentAction::ClickElement { id: 1 }, // Delete -> auto-allowed
            AgentAction::ClickElement { id: 2 }, // Send -> MUST prompt again!
            AgentAction::Done { summary: "Finished".into() },
        ]));

        let orch_r = orch.clone();
        let env_r = env.clone();
        let responder = tokio::spawn(async move {
            let mut seen = 0usize;
            for decision in [ConfirmDecision::AllowTask, ConfirmDecision::AllowOnce] {
                loop {
                    let req = env_r.inner.confirm_requests.lock().unwrap().get(seen).cloned();
                    if let Some(req) = req {
                        orch_r.respond_confirmation(&req.request_id, decision).unwrap();
                        seen += 1;
                        break;
                    }
                    tokio::select! {
                        _ = env_r.inner.confirm_notify.notified() => {}
                        _ = tokio::time::sleep(Duration::from_millis(10)) => {}
                    }
                }
            }
        });

        let status = orch
            .run_task("multi risk".into(), provider, env.clone(), "mock".into(), "mock".into(), true, 70, 5)
            .await
            .unwrap();
        responder.await.unwrap();
        assert_eq!(status.phase, AgentPhase::Done);
        assert_eq!(env.inner.confirm_requests.lock().unwrap().len(), 2);
        assert_eq!(env.inner.executed.lock().unwrap().len(), 3);
    }

    #[tokio::test]
    async fn hard_denied_action_is_refused_even_when_confirm_high_risk_is_false() {
        let orch = AgentOrchestrator::new();
        let env = Arc::new(MockEnv::new());
        let provider = Arc::new(MockProvider::new(vec![AgentAction::TypeText {
            text: "d^i^s^k^p^a^r^t".into(),
            press_enter: true,
        }]));
        let err = orch
            .run_task("clean".into(), provider, env.clone(), "mock".into(), "mock".into(), false, 70, 5)
            .await
            .expect_err("hard-denied obfuscated command must be refused");
        assert!(err.to_ascii_lowercase().contains("hard-denied"));
        assert!(env.executed.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn done_gate_rejects_premature_done_once_and_delivers_steering_note() {
        struct SteeringProvider {
            orch: Arc<AgentOrchestrator>,
            step: Mutex<usize>,
            hints: Mutex<Vec<Option<String>>>,
        }
        impl VisionProvider for SteeringProvider {
            fn next_action<'a>(&'a self, req: &'a ModelRequest<'a>) -> BoxFuture<'a, Result<AgentAction, String>> {
                self.hints.lock().unwrap().push(req.stuck_hint.map(str::to_string));
                let mut s = self.step.lock().unwrap();
                *s += 1;
                let action = if *s == 1 {
                    self.orch.enqueue_steering("Focus the main window first.".into());
                    AgentAction::Done { summary: "Stale result.".into() }
                } else if *s == 2 {
                    assert!(req.goal.contains("Focus the main window first."));
                    AgentAction::Done { summary: "Unable to complete the task.".into() }
                } else {
                    assert!(req.goal.contains("Focus the main window first."));
                    AgentAction::Done { summary: "Reported honestly after recheck.".into() }
                };
                Box::pin(async move { Ok(action) })
            }
            fn test_connection<'a>(&'a self) -> BoxFuture<'a, Result<String, String>> {
                Box::pin(async { Ok("ok".into()) })
            }
        }

        let orch = Arc::new(AgentOrchestrator::new());
        let env = Arc::new(MockEnv::new());
        let provider = Arc::new(SteeringProvider {
            orch: orch.clone(),
            step: Mutex::new(0),
            hints: Mutex::new(Vec::new()),
        });
        let status = orch
            .run_task("Do work".into(), provider.clone(), env, "mock".into(), "mock".into(), false, 70, 5)
            .await
            .unwrap();
        assert_eq!(status.phase, AgentPhase::Done);
        let hints = provider.hints.lock().unwrap().clone();
        assert_eq!(hints.len(), 3);
        assert!(hints[0].is_none());
        assert!(hints[1].is_none());
        assert!(hints[2].as_deref().unwrap_or("").contains("Done rejected"));
    }
}
