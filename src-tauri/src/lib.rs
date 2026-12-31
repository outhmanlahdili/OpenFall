pub mod agent;
pub mod audio;
pub mod capture;
pub mod input;
pub mod providers;
pub mod safety;
pub mod storage;
pub mod uia;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use agent::{
    ActionOutcome, AgentAction, AgentEnvironment, AgentOrchestrator, AgentPhase, AgentStatus,
    ConfirmDecision, ConfirmRequest, NotRunReason, ObservedScreen, StepRecord, VerificationStatus,
};
use audio::{
    classify_voice_intent, is_clear_voice_instruction, AudioMetrics, SttProvider, VoiceController,
    VoiceIntent, VoiceState, DEFAULT_GEMINI_BASE_URL, DEFAULT_GROQ_MODEL, SPECTRUM_BANDS,
};
use capture::gate::ChangeGate;
use capture::settle::{wait_until_settled_with, ChurnTracker, SettleConfig};
use capture::{normalized_to_physical, physical_to_normalized};
#[cfg(windows)]
use input::pointer;
use providers::{build_provider, default_presets, GeminiLiveProvider, ProviderPreset, VisionProvider};
use safety::{
    check_visible_sensitive_windows, classify_risk, is_hard_denied_action, RiskClass,
    SafetyWatchdog, TypedSecretScrubber,
};
use serde::Serialize;
use storage::{AppSettings, KeyVault, SettingsStore, VoiceMode};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton as TrayMouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use uia::UiElement;

#[derive(Debug, Clone, Serialize)]
struct OverlayActivePayload {
    active: bool,
}

#[derive(Debug, Clone, Serialize)]
struct OverlayRipplePayload {
    x: i32,
    y: i32,
    label: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
struct VoiceStatePayload {
    state: VoiceState,
    level: f32,
    bands: [f32; SPECTRUM_BANDS],
    transcript: Option<String>,
    live_session: bool,
    mode: VoiceMode,
    guidance: Option<String>,
}

pub struct AppState {
    settings_store: SettingsStore,
    orchestrator: Arc<AgentOrchestrator>,
    task_slot: Arc<tokio::sync::Mutex<()>>,
    watchdog: SafetyWatchdog,
    voice: VoiceController,
    live_session_cancel: Mutex<Option<Arc<AtomicBool>>>,
    prev_sample: Arc<Mutex<Option<Vec<u8>>>>,
    change_gate: Arc<Mutex<ChangeGate>>,
    /// Shared persistent Gemini Live session reused across tasks and Test Connection
    /// to avoid burning the strict free-tier daily session handshake quota.
    live_provider: Mutex<Option<(String, String, Arc<GeminiLiveProvider>)>>,
}

struct WindowsAgentEnv {
    cursor: Mutex<(i32, i32)>,
    goal: String,
    observed_view: Mutex<(usize, u32, u32)>,
    app: AppHandle,
    settings_store: SettingsStore,
    watchdog: SafetyWatchdog,
    prev_sample: Arc<Mutex<Option<Vec<u8>>>>,
    change_gate: Arc<Mutex<ChangeGate>>,
    churn_tracker: Mutex<ChurnTracker>,
    secret_scrubber: Arc<TypedSecretScrubber>,
}

/// Computes a safe physical position for the floating pill so it does not
/// overlap `target` (`(left, top, right, bottom)` in physical pixels).
/// Returns `None` if the pill already clears the target rectangle plus a 12px margin.
pub fn compute_non_overlapping_pill_pos(
    target: (i32, i32, i32, i32),
    pill_pos: (i32, i32),
    pill_size: (u32, u32),
    screen: (u32, u32),
) -> Option<(i32, i32)> {
    let margin = 12i32;
    let pw = pill_size.0 as i32;
    let ph = pill_size.1 as i32;
    let sw = screen.0 as i32;
    let sh = screen.1 as i32;
    let (tl, tt, tr, tb) = target;
    let (px, py) = pill_pos;

    let overlaps = |x: i32, y: i32| {
        x - margin < tr && x + pw + margin > tl && y - margin < tb && y + ph + margin > tt
    };
    if !overlaps(px, py) {
        return None;
    }

    let max_x = (sw - pw - margin).max(margin);
    let max_y = (sh - ph - 64).max(margin); // keep above typical taskbar height
    let center_x = ((sw - pw) / 2).clamp(margin, max_x);
    let target_cy = (tt + tb) / 2;

    let mut candidates = if target_cy >= sh / 2 {
        vec![
            (center_x, margin),
            (margin, margin),
            (max_x, margin),
            (center_x, max_y),
        ]
    } else {
        vec![
            (center_x, max_y),
            (max_x, max_y),
            (margin, max_y),
            (center_x, margin),
        ]
    };
    candidates.push((margin, (sh - ph - margin).max(margin)));
    candidates.push((max_x, (sh - ph - margin).max(margin)));

    candidates.into_iter().find(|&(cx, cy)| !overlaps(cx, cy))
}

impl WindowsAgentEnv {
    fn cursor_position(&self) -> (i32, i32) {
        *self.cursor.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn show_cursor(&self, (x, y): (i32, i32)) {
        *self.cursor.lock().unwrap_or_else(|e| e.into_inner()) = (x, y);
        let _ = self.app.emit("overlay:cursor", tauri::PhysicalPosition::new(x, y));
    }

    fn glide(
        &self,
        destination: (i32, i32),
        speed: u8,
        mut on_move: impl FnMut((i32, i32)) -> Result<(), String>,
    ) -> Result<(), String> {
        let start = self.cursor_position();
        let dx = (destination.0 - start.0) as f64;
        let dy = (destination.1 - start.1) as f64;
        let length = dx.hypot(dy);
        let steps = (length / (speed.clamp(10, 100) as f64 * 0.85)).ceil().clamp(1.0, 36.0) as u32;
        for point in input::lerp_cursor_path(start, destination, steps) {
            if self.is_aborted() {
                return Err("Pointer action stopped.".into());
            }
            on_move(point)?;
            self.show_cursor(point);
            std::thread::sleep(Duration::from_millis(12));
        }
        Ok(())
    }

    fn resolve_target(&self, action: &AgentAction, elements: &[UiElement], w: u32, h: u32) -> Result<Option<(i32, i32)>, String> {
        match action {
            AgentAction::ClickElement { id } => {
                let elem = elements
                    .iter()
                    .find(|e| e.id == *id)
                    .ok_or_else(|| format!("UI element [{id}] not found in current view"))?;
                Ok(Some(elem.physical_center(w, h)))
            }
            AgentAction::ClickXy { x, y }
            | AgentAction::DoubleClickXy { x, y }
            | AgentAction::RightClickXy { x, y } => Ok(Some(normalized_to_physical(*x, *y, w, h))),
            _ => Ok(None),
        }
    }

    fn format_blocked_window_error(matches: &[safety::BlockedWindowMatch]) -> String {
        let first = &matches[0];
        let who = first.exe_name.as_deref().unwrap_or("sensitive window");
        format!(
            "Paused for privacy: visible sensitive window '{who}' (\"{}\") is on screen.",
            first.title
        )
    }

    fn observe_once(&self) -> Result<Option<ObservedScreen>, String> {
        let total_started = Instant::now();
        let settings = self.settings_store.load();

        // Pre-capture privacy check across ALL visible windows (blocks side-by-side vaults).
        let pre_blocked = check_visible_sensitive_windows(&settings.blocked_window_keywords);
        if !pre_blocked.is_empty() {
            if let Ok(mut gate) = self.change_gate.lock() {
                gate.clear_sensitive();
            }
            return Err(Self::format_blocked_window_error(&pre_blocked));
        }

        let prev = self
            .prev_sample
            .lock()
            .ok()
            .and_then(|g| g.clone());

        let foreground = capture::foreground_id();
        let (screen_w, screen_h) = capture::get_screen_dimensions();
        let width = if uia::is_settings_goal(&self.goal) { 1440 } else { 1024 };

        let (raw_res, uia_res, capture_ms, uia_ms) = std::thread::scope(|s| {
            let goal = &self.goal;
            let uia_handle = s.spawn(move || {
                let uia_started = Instant::now();
                let els = uia::capture_for_goal(screen_w, screen_h, 96, goal).unwrap_or_default();
                (els, uia_started.elapsed().as_millis() as u64)
            });

            let cap_started = Instant::now();
            #[cfg(windows)]
            let raw_res = (|| {
                let pill = self.app.get_webview_window("pill")
                    .ok_or("Cannot exclude the command bar from capture.")?;
                let hwnd = pill.hwnd().map_err(|e| e.to_string())?;
                capture::capture_agent_screen(prev.as_deref(), width, 0.0012, hwnd)
            })();
            #[cfg(not(windows))]
            let raw_res = capture::capture_raw_screen(prev.as_deref(), width, 0.0012);
            let capture_ms = cap_started.elapsed().as_millis() as u64;

            let (els, uia_ms) = uia_handle.join().unwrap_or_else(|_| (Vec::new(), 0));
            (raw_res, els, capture_ms, uia_ms)
        });

        let mut raw = raw_res?;

        // Post-capture privacy check across ALL visible windows AND foreground title.
        let post_blocked = check_visible_sensitive_windows(&settings.blocked_window_keywords);
        if !post_blocked.is_empty() {
            raw.clear_sensitive();
            if let Ok(mut gate) = self.change_gate.lock() {
                gate.clear_sensitive();
            }
            drop(raw);
            return Err(Self::format_blocked_window_error(&post_blocked));
        }
        if let Some(kw) =
            safety::check_sensitive_window(&raw.foreground_title, &settings.blocked_window_keywords)
        {
            let title = raw.foreground_title.clone();
            raw.clear_sensitive();
            if let Ok(mut gate) = self.change_gate.lock() {
                gate.clear_sensitive();
            }
            drop(raw);
            return Err(format!(
                "Paused for privacy: blocked sensitive window matching '{kw}' (\"{title}\")"
            ));
        }

        let elements = uia_res;

        if foreground != capture::foreground_id()
            || capture::get_screen_dimensions() != (raw.width, raw.height)
            || (raw.width, raw.height) != (screen_w, screen_h)
        {
            raw.clear_sensitive();
            return Ok(None);
        }
        *self.observed_view.lock().unwrap_or_else(|e| e.into_inner()) =
            (foreground, raw.width, raw.height);

        // Run 3-stage ChangeGate (includes caret-blink suppression).
        let verdict = self
            .change_gate
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .check_rgb(&raw.resized);
        raw.changed = verdict.changed;

        let cursor_norm = Some(self.cursor_position())
            .filter(|&(x, y)| (x as u32) < raw.width && (y as u32) < raw.height)
            .map(|(cx, cy)| physical_to_normalized(cx, cy, raw.width, raw.height));

        let jpeg_started = Instant::now();
        let mut frame = raw.finalize_jpeg(&elements, cursor_norm)?;
        let jpeg_ms = jpeg_started.elapsed().as_millis() as u64;

        tracing::info!(
            capture_ms,
            uia_ms,
            jpeg_ms,
            total_observe_ms = total_started.elapsed().as_millis() as u64,
            elements = elements.len(),
            jpeg_bytes = frame.jpeg_bytes.len(),
            changed = frame.changed,
            diff_score = verdict.score,
            "Observed desktop"
        );

        let sample_hash = frame.take_sample_hash();
        if let Ok(mut guard) = self.prev_sample.lock() {
            *guard = Some(sample_hash);
        }

        Ok(Some(ObservedScreen {
            width: frame.width,
            height: frame.height,
            jpeg_base64: frame.jpeg_base64,
            changed: frame.changed,
            foreground_title: frame.foreground_title,
            elements,
        }))
    }

    fn settle_adaptive(&self, quiet_ms: u64, max_ms: u64, poll_ms: u64) {
        let initial_fg = capture::foreground_id();
        let initial_title = capture::foreground_title();
        let mut last_fg = initial_fg;
        let mut last_title = initial_title;
        let mut tracker = self
            .churn_tracker
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let (w, h) = capture::get_screen_dimensions();
        let cfg = SettleConfig {
            quiet_ms,
            max_ms,
            poll_ms,
        };
        let _ = wait_until_settled_with(
            cfg,
            w,
            h,
            &mut tracker,
            || self.is_aborted(),
            || {
                let fg = capture::foreground_id();
                let title = capture::foreground_title();
                let changed = fg != last_fg || title != last_title;
                if changed {
                    last_fg = fg;
                    last_title = title;
                }
                capture::gate::ChangeVerdict {
                    changed,
                    score: if changed { 1.0 } else { 0.0 },
                    changed_rect: changed.then_some((0, 0, w, h)),
                }
            },
        );
    }

    fn ensure_pill_clear_of(&self, x: i32, y: i32, screen_w: u32, screen_h: u32) -> Result<(), String> {
        self.ensure_pill_clear_of_rect(x, y, x.saturating_add(1), y.saturating_add(1), screen_w, screen_h)
    }

    fn ensure_pill_clear_of_rect(
        &self,
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
        screen_w: u32,
        screen_h: u32,
    ) -> Result<(), String> {
        let Some(pill) = self.app.get_webview_window("pill") else {
            return Ok(());
        };
        if !pill.is_visible().map_err(|e| e.to_string())? {
            return Ok(());
        }
        let pos = pill.outer_position().map_err(|e| e.to_string())?;
        let size = pill.outer_size().map_err(|e| e.to_string())?;
        let target = (left, top, right, bottom);
        if let Some((nx, ny)) = compute_non_overlapping_pill_pos(
            target,
            (pos.x, pos.y),
            (size.width, size.height),
            (screen_w, screen_h),
        ) {
            tracing::info!(from_x = pos.x, from_y = pos.y, to_x = nx, to_y = ny, "Auto-repositioning command bar clear of target");
            pill.set_position(tauri::PhysicalPosition::new(nx, ny))
                .map_err(|e| format!("Failed to move command bar clear of target: {e}"))?;
            std::thread::sleep(Duration::from_millis(25));
        }
        let final_pos = pill.outer_position().map_err(|e| e.to_string())?;
        let overlaps = left < final_pos.x.saturating_add(size.width as i32)
            && right > final_pos.x
            && top < final_pos.y.saturating_add(size.height as i32)
            && bottom > final_pos.y;
        if overlaps {
            return Err("Target is behind OpenFall. Move the command bar and retry.".into());
        }
        Ok(())
    }
}

impl AgentEnvironment for WindowsAgentEnv {
    fn observe(&self) -> Result<ObservedScreen, String> {
        // Window activation can settle during capture. Discard the entire mixed
        // observation and repeat both the privacy and focus checks once.
        if let Some(screen) = self.observe_once()? {
            return Ok(screen);
        }
        self.observe_once()?.ok_or_else(|| {
            "Active window or display kept changing during capture. Focus the target and retry.".into()
        })
    }

    fn lightweight_foreground(&self) -> Option<(usize, String)> {
        Some((capture::foreground_id(), capture::foreground_title()))
    }

    fn execute(
        &self,
        action: &AgentAction,
        elements: &[UiElement],
        speed_percent: u8,
    ) -> Result<Option<(i32, i32)>, String> {
        match self.execute_outcome(action, elements, speed_percent)? {
            ActionOutcome::Ran { cursor, .. } => Ok(cursor),
            ActionOutcome::NotRun { message, .. } => Err(message),
            ActionOutcome::Refused { message, .. } => Err(message),
            ActionOutcome::Stopped { abort_reason } => Err(abort_reason),
        }
    }

    fn execute_outcome(
        &self,
        action: &AgentAction,
        elements: &[UiElement],
        speed_percent: u8,
    ) -> Result<ActionOutcome, String> {
        if let Some(reason) = is_hard_denied_action(action) {
            return Ok(ActionOutcome::Refused {
                risk_class: RiskClass::Shell,
                message: self.secret_scrubber.scrub(&reason),
            });
        }
        if self.is_aborted() {
            return Ok(ActionOutcome::Stopped {
                abort_reason: self
                    .abort_reason()
                    .unwrap_or_else(|| "Stopped by user".into()),
            });
        }

        let (w, h) = capture::get_screen_dimensions();
        let view = *self.observed_view.lock().unwrap_or_else(|e| e.into_inner());
        let requires_same_view = !matches!(
            action,
            AgentAction::OpenApp { .. } | AgentAction::OpenUrl { .. } | AgentAction::Wait { .. }
        );
        if requires_same_view && view != (capture::foreground_id(), w, h) {
            return Ok(ActionOutcome::NotRun {
                reason: NotRunReason::ForegroundChanged,
                message: "Observed window or display not found in current view".into(),
            });
        }
        match action {
            AgentAction::ClickElement { .. }
            | AgentAction::ClickXy { .. }
            | AgentAction::DoubleClickXy { .. }
            | AgentAction::RightClickXy { .. } => {
                let (x, y) = match self.resolve_target(action, elements, w, h) {
                    Ok(Some(coords)) => coords,
                    Ok(None) => {
                        return Ok(ActionOutcome::NotRun {
                            reason: NotRunReason::ValidationError,
                            message: "Missing click coordinates".into(),
                        });
                    }
                    Err(message) => {
                        return Ok(ActionOutcome::NotRun {
                            reason: NotRunReason::StaleTarget,
                            message,
                        });
                    }
                };
                self.ensure_pill_clear_of(x, y, w, h)?;
                self.glide((x, y), speed_percent, |_| Ok(()))?;
                let clicked_el = match action {
                    AgentAction::ClickElement { id } => {
                        let Some(el) = elements
                            .iter()
                            .find(|e| e.id == *id && e.matches_point(x, y, w, h))
                        else {
                            return Ok(ActionOutcome::NotRun {
                                reason: NotRunReason::StaleTarget,
                                message: format!("UI element [{id}] not found in current view"),
                            });
                        };
                        Some(el)
                    }
                    _ => None,
                };
                if self.is_aborted() {
                    return Ok(ActionOutcome::Stopped {
                        abort_reason: self
                            .abort_reason()
                            .unwrap_or_else(|| "Stopped by user".into()),
                    });
                }
                if capture::foreground_id() != view.0
                    || capture::get_screen_dimensions() != (w, h)
                {
                    return Ok(ActionOutcome::NotRun {
                        reason: NotRunReason::StaleTarget,
                        message: "Click target not found in current view".into(),
                    });
                }
                #[cfg(windows)]
                pointer::Target::at((x, y))?.click(
                    matches!(action, AgentAction::RightClickXy { .. }),
                    matches!(action, AgentAction::DoubleClickXy { .. }),
                )?;
                #[cfg(not(windows))]
                return Err("Independent pointer requires Windows.".into());

                // Bounded foreground-only SetFocus fallback when clicking an editable
                // wrapper control failed to leave focus inside a writable field.
                #[cfg(windows)]
                if let Some(el) = clicked_el {
                    let is_editable = el.editable_kind != uia::EditableKind::None
                        || matches!(el.role.as_str(), "edit" | "combo_box" | "document");
                    if is_editable && capture::foreground_id() == view.0 && !self.is_aborted() {
                        if let Some(binding) = uia::FocusBinding::bind(el, w, h) {
                            let _ = binding.try_set_focus_fallback();
                        }
                    }
                }
                let _ = clicked_el;
                self.settle_adaptive(50, 90, 20);
                Ok(ActionOutcome::Ran {
                    cursor: Some((x, y)),
                    verification: VerificationStatus::NotApplicable,
                    evidence: "click dispatched".into(),
                    draft_before: None,
                    draft_after: None,
                    doubled_text: false,
                })
            }
            AgentAction::TypeText { text, press_enter } => {
                if input::is_user_modifier_held() {
                    return Ok(ActionOutcome::NotRun {
                        reason: NotRunReason::UserModifierHeld,
                        message: "User modifier key is held; typing aborted to prevent unintended shortcuts.".into(),
                    });
                }
                let fg_title = capture::foreground_title();
                if !fg_title.trim().eq_ignore_ascii_case("run") {
                    self.secret_scrubber.record(text);
                }
                #[cfg(windows)]
                let (binding, is_rich_or_doc) = match elements.iter().find(|el| el.focused_text_input) {
                    Some(field) => {
                        let rich = field.editable_kind == uia::EditableKind::TextPattern
                            || matches!(field.role.as_str(), "document" | "group" | "custom" | "pane");
                        let Some(b) = uia::FocusBinding::bind(field, w, h) else {
                            return Ok(ActionOutcome::NotRun {
                                reason: NotRunReason::StaleTarget,
                                message: "Focused text input not found in current view".into(),
                            });
                        };
                        (Some(b), rich)
                    }
                    None if *press_enter => {
                        return Ok(ActionOutcome::NotRun {
                            reason: NotRunReason::NoVerifiedSubmitTarget,
                            message: "No verified writable field for a type-and-submit request. Nothing was typed or sent; focus the intended editor first.".into(),
                        });
                    }
                    None if uia::fallback_focus_is_unsafe() => {
                        return Ok(ActionOutcome::NotRun {
                            reason: NotRunReason::UnsafeTarget,
                            message: "Typing was blocked: the focused control is protected, disabled, read-only, or not an editor.".into(),
                        });
                    }
                    None => (None, false),
                };
                #[cfg(not(windows))]
                let is_rich_or_doc = false;

                let expected_identity = uia::current_window_identity();
                if capture::foreground_id() != view.0
                    || capture::get_screen_dimensions() != (w, h)
                {
                    return Ok(ActionOutcome::NotRun {
                        reason: NotRunReason::ForegroundChanged,
                        message: "Focused text input not found in current view".into(),
                    });
                }
                if self.is_aborted() {
                    return Ok(ActionOutcome::Stopped {
                        abort_reason: self
                            .abort_reason()
                            .unwrap_or_else(|| "Stopped by user".into()),
                    });
                }
                let cluster_count = input::plan_type_text_clusters(text).len();
                let pacing = input::TypePacing::for_target(is_rich_or_doc, cluster_count);
                if let Err(err) = input::type_text_paced(
                    text,
                    pacing,
                    Some(&expected_identity),
                    || self.is_aborted(),
                ) {
                    let clean = self.secret_scrubber.scrub(&err);
                    if self.is_aborted() {
                        return Ok(ActionOutcome::Stopped { abort_reason: clean });
                    }
                    if clean.contains("UIPI") || clean.contains("elevation mismatch") {
                        return Ok(ActionOutcome::NotRun {
                            reason: NotRunReason::UipiBlocked,
                            message: clean,
                        });
                    }
                    if clean.contains("User modifier key") {
                        return Ok(ActionOutcome::NotRun {
                            reason: NotRunReason::UserModifierHeld,
                            message: clean,
                        });
                    }
                    return Err(clean);
                }

                if *press_enter {
                    std::thread::sleep(Duration::from_millis(40));
                    #[cfg(windows)]
                    let verified = binding
                        .as_ref()
                        .is_some_and(|field| field.holds_draft(text, w, h));
                    #[cfg(not(windows))]
                    let verified = false;
                    if !verified
                        || self.is_aborted()
                        || capture::foreground_id() != view.0
                        || capture::get_screen_dimensions() != (w, h)
                    {
                        return Err("Typing was attempted, but the exact draft and focus could not be verified. Enter was not pressed. Check the draft before retrying.".into());
                    }
                    input::press_key("enter")?;
                    self.settle_adaptive(80, 180, 25);
                    Ok(ActionOutcome::Ran {
                        cursor: None,
                        verification: VerificationStatus::Verified,
                        evidence: "draft verified before Enter".into(),
                        draft_before: None,
                        draft_after: None,
                        doubled_text: false,
                    })
                } else {
                    self.settle_adaptive(40, 80, 20);
                    Ok(ActionOutcome::Ran {
                        cursor: None,
                        verification: VerificationStatus::Unverified,
                        evidence: "typed without Enter; awaiting readback".into(),
                        draft_before: None,
                        draft_after: None,
                        doubled_text: false,
                    })
                }
            }
            AgentAction::PressKey { key } => {
                input::press_key(key)?;
                self.settle_adaptive(40, 80, 20);
                Ok(ActionOutcome::Ran {
                    cursor: None,
                    verification: VerificationStatus::NotApplicable,
                    evidence: String::new(),
                    draft_before: None,
                    draft_after: None,
                    doubled_text: false,
                })
            }
            AgentAction::Hotkey { keys } => {
                input::hotkey(keys)?;
                self.settle_adaptive(40, 80, 20);
                Ok(ActionOutcome::Ran {
                    cursor: None,
                    verification: VerificationStatus::NotApplicable,
                    evidence: String::new(),
                    draft_before: None,
                    draft_after: None,
                    doubled_text: false,
                })
            }
            AgentAction::Scroll { delta_y } => {
                #[cfg(windows)]
                {
                    let position = pointer::scroll_position(self.cursor_position(), w, h);
                    self.ensure_pill_clear_of(position.0, position.1, w, h)?;
                    self.glide(position, speed_percent, |_| Ok(()))?;
                    if self.is_aborted() || capture::foreground_id() != view.0 {
                        return Err("Scroll target not found in current view".into());
                    }
                    pointer::Target::at(position)?.scroll(*delta_y)?;
                }
                #[cfg(not(windows))]
                return Err("Independent pointer requires Windows.".into());
                self.settle_adaptive(40, 80, 20);
                Ok(ActionOutcome::Ran {
                    cursor: None,
                    verification: VerificationStatus::NotApplicable,
                    evidence: String::new(),
                    draft_before: None,
                    draft_after: None,
                    doubled_text: false,
                })
            }
            AgentAction::Drag {
                from_x,
                from_y,
                to_x,
                to_y,
            } => {
                let (fx, fy) = normalized_to_physical(*from_x, *from_y, w, h);
                let (tx, ty) = normalized_to_physical(*to_x, *to_y, w, h);
                self.ensure_pill_clear_of_rect(
                    fx.min(tx),
                    fy.min(ty),
                    fx.max(tx).saturating_add(1),
                    fy.max(ty).saturating_add(1),
                    w,
                    h,
                )?;
                #[cfg(windows)]
                {
                    self.glide((fx, fy), speed_percent, |_| Ok(()))?;
                    if self.is_aborted() || view != (capture::foreground_id(), w, h)
                        || capture::get_screen_dimensions() != (w, h)
                    {
                        return Err("Drag target not found in current view".into());
                    }
                    let mut target = pointer::Target::at((fx, fy))?;
                    target.press(false)?;
                    self.glide((tx, ty), speed_percent, |point| target.drag_to(point))?;
                    target.release()?;
                }
                #[cfg(not(windows))]
                return Err("Independent pointer requires Windows.".into());
                self.settle_adaptive(60, 120, 25);
                Ok(ActionOutcome::Ran {
                    cursor: Some((tx, ty)),
                    verification: VerificationStatus::NotApplicable,
                    evidence: String::new(),
                    draft_before: None,
                    draft_after: None,
                    doubled_text: false,
                })
            }
            AgentAction::OpenApp { name } => {
                input::open_app(name)?;
                uia::invalidate_taskbar_cache();
                // Wait for the launched app to actually take foreground instead
                // of exiting early on taskbar/fade animations.
                let launch_started = Instant::now();
                let mut fg_changed = false;
                while launch_started.elapsed() < Duration::from_millis(2000) && !self.is_aborted() {
                    let cur = capture::foreground_id();
                    if cur != 0 && cur != view.0 {
                        fg_changed = true;
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(40));
                }
                if fg_changed {
                    self.settle_adaptive(80, 250, 30);
                } else {
                    self.settle_adaptive(140, 900, 50);
                }
                if !self.is_aborted() && capture::foreground_id() != view.0 && input::maximize_foreground_if_resizable() {
                    self.settle_adaptive(40, 120, 20);
                }
                Ok(ActionOutcome::Ran {
                    cursor: None,
                    verification: VerificationStatus::NotApplicable,
                    evidence: String::new(),
                    draft_before: None,
                    draft_after: None,
                    doubled_text: false,
                })
            }
            AgentAction::OpenUrl { url } => {
                input::open_url(url)?;
                uia::invalidate_taskbar_cache();
                self.settle_adaptive(140, 900, 50);
                Ok(ActionOutcome::Ran {
                    cursor: None,
                    verification: VerificationStatus::NotApplicable,
                    evidence: String::new(),
                    draft_before: None,
                    draft_after: None,
                    doubled_text: false,
                })
            }
            AgentAction::Wait { ms } => {
                let mut remaining = (*ms).min(10_000);
                while remaining > 0 && !self.is_aborted() {
                    let slice = remaining.min(50);
                    std::thread::sleep(Duration::from_millis(slice));
                    remaining -= slice;
                }
                Ok(ActionOutcome::Ran {
                    cursor: None,
                    verification: VerificationStatus::NotApplicable,
                    evidence: String::new(),
                    draft_before: None,
                    draft_after: None,
                    doubled_text: false,
                })
            }
            AgentAction::AskUser { .. } | AgentAction::Done { .. } | AgentAction::Fail { .. } => {
                Ok(ActionOutcome::Ran {
                    cursor: None,
                    verification: VerificationStatus::NotApplicable,
                    evidence: String::new(),
                    draft_before: None,
                    draft_after: None,
                    doubled_text: false,
                })
            }
        }
    }

    fn check_risk(&self, action: &AgentAction, target_label: Option<&str>) -> Option<String> {
        self.check_risk_class(action, target_label)
            .map(|(_, reason)| reason)
    }

    fn check_risk_class(
        &self,
        action: &AgentAction,
        target_label: Option<&str>,
    ) -> Option<(RiskClass, String)> {
        if let AgentAction::ClickXy { x, y }
        | AgentAction::DoubleClickXy { x, y }
        | AgentAction::RightClickXy { x, y } = action
        {
            let (_, w, h) = *self.observed_view.lock().unwrap_or_else(|e| e.into_inner());
            let (px, py) = normalized_to_physical(*x, *y, w, h);
            let (_role, hit_name, dialog_text) = uia::hit_test_risk_context(px, py);
            let label = hit_name.as_deref().or(target_label);
            return classify_risk(action, label, dialog_text.as_deref());
        }
        classify_risk(action, target_label, None)
    }

    #[cfg(windows)]
    fn browser_search_loaded(&self, site: &str, query: &str, url: &reqwest::Url) -> bool {
        uia::browser_search_loaded(site, query, url, &self.settings_store.load().blocked_window_keywords)
    }

    fn is_aborted(&self) -> bool {
        self.watchdog.is_aborted()
    }

    fn abort_reason(&self) -> Option<String> {
        self.watchdog.abort_reason()
    }

    fn set_active(&self, active: bool) {
        self.watchdog.set_agent_active(active);
        let _ = self.app.emit("overlay:active", OverlayActivePayload { active });
        if let Some(overlay) = self.app.get_webview_window("overlay") {
            if active {
                let _ = overlay.set_ignore_cursor_events(true);
                self.show_cursor(self.cursor_position());
                let _ = overlay.show();
            } else {
                let _ = overlay.hide();
            }
        }
    }

    fn on_status(&self, status: &AgentStatus) {
        let mut scrubbed = status.clone();
        if !scrubbed.last_action.starts_with("Open app ") {
            scrubbed.last_action = self.secret_scrubber.scrub(&scrubbed.last_action);
        }
        scrubbed.error_message = scrubbed
            .error_message
            .as_deref()
            .map(|e| self.secret_scrubber.scrub(e));
        let _ = self.app.emit("agent:status", &scrubbed);
    }

    fn on_step(&self, step: &StepRecord) {
        let mut scrubbed = step.clone();
        if scrubbed.action_label != "open_app" {
            scrubbed.detail = self.secret_scrubber.scrub(&scrubbed.detail);
        }
        let _ = self.app.emit("agent:step", &scrubbed);
    }

    fn on_confirm_request(&self, req: &ConfirmRequest) {
        let _ = self.app.emit("agent:confirm", req);
    }

    fn on_ripple(&self, x: i32, y: i32, label: Option<&str>) {
        let _ = self.app.emit(
            "overlay:ripple",
            OverlayRipplePayload {
                x,
                y,
                label: label.map(str::to_string),
            },
        );
    }
}

fn find_preset(provider_id: &str) -> Result<ProviderPreset, String> {
    default_presets()
        .into_iter()
        .find(|p| p.id == provider_id)
        .ok_or_else(|| format!("Unknown provider preset: {provider_id}"))
}

fn resolve_provider_api_key(provider_id: &str) -> Result<Option<String>, String> {
    if let Some(key) = KeyVault::get_key(provider_id)? {
        if !key.trim().is_empty() {
            return Ok(Some(key));
        }
    }
    // Share Google AI Studio keys seamlessly between Gemini Live and Gemini Flash presets.
    let fallback_id = match provider_id {
        "gemini-live" => Some("gemini-flash"),
        "gemini-flash" => Some("gemini-live"),
        _ => None,
    };
    if let Some(alt) = fallback_id {
        if let Some(key) = KeyVault::get_key(alt)? {
            if !key.trim().is_empty() {
                return Ok(Some(key));
            }
        }
    }
    Ok(None)
}

fn resolve_stt_provider(settings: &AppSettings) -> Result<SttProvider, String> {
    match settings.stt_provider_id.as_str() {
        "gemini-flash" => {
            let api_key = resolve_provider_api_key("gemini-flash")?
                .ok_or_else(|| "No API key saved for Gemini Flash STT.".to_string())?;
            Ok(SttProvider::GeminiFlashAudio {
                base_url: DEFAULT_GEMINI_BASE_URL.to_string(),
                api_key,
                model: "gemini-2.5-flash".to_string(),
            })
        }
        "openai-compatible" => {
            let base_url = settings
                .custom_base_url
                .clone()
                .filter(|u| !u.trim().is_empty())
                .ok_or_else(|| "Configure a Custom Base URL for OpenAI-compatible STT.".to_string())?;
            let api_key = KeyVault::get_key("custom-openai")?.unwrap_or_default();
            Ok(SttProvider::OpenAiCompatWhisper {
                base_url,
                api_key,
                model: "whisper-1".to_string(),
            })
        }
        _ => {
            if let Some(api_key) = KeyVault::get_key("groq-whisper")? {
                if !api_key.trim().is_empty() {
                    return Ok(SttProvider::GroqWhisper {
                        api_key,
                        model: DEFAULT_GROQ_MODEL.to_string(),
                    });
                }
            }
            // Fall back to Gemini Flash Audio if the user only configured a Gemini key.
            if let Some(api_key) = resolve_provider_api_key("gemini-flash")? {
                return Ok(SttProvider::GeminiFlashAudio {
                    base_url: DEFAULT_GEMINI_BASE_URL.to_string(),
                    api_key,
                    model: "gemini-2.5-flash".to_string(),
                });
            }
            Err("No STT API key saved. Add a Groq Whisper key or a Gemini API key in Settings.".to_string())
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_voice_state(
    app: &AppHandle,
    state: VoiceState,
    level: f32,
    bands: [f32; SPECTRUM_BANDS],
    live_session: bool,
    mode: VoiceMode,
    transcript: Option<String>,
    guidance: Option<String>,
) {
    let _ = app.emit(
        "voice:state",
        VoiceStatePayload {
            state,
            level,
            bands,
            transcript,
            live_session,
            mode,
            guidance,
        },
    );
}

fn spawn_voice_level_callback(app: AppHandle) -> Arc<dyn Fn(AudioMetrics) + Send + Sync> {
    let last_emit = Arc::new(Mutex::new(Instant::now() - Duration::from_secs(1)));
    Arc::new(move |metrics| {
        let should_emit = match last_emit.try_lock() {
            Ok(mut guard) => {
                if guard.elapsed() >= Duration::from_millis(33) {
                    *guard = Instant::now();
                    true
                } else {
                    false
                }
            }
            Err(_) => false,
        };
        if should_emit {
            let _ = app.emit_to("pill", "voice:meter", metrics);
        }
    })
}

async fn finish_voice_recording_internal(app: &AppHandle) -> Result<String, String> {
    let Some(state) = app.try_state::<AppState>() else {
        return Err("Application state unavailable.".into());
    };
    let settings = state.settings_store.load();
    let provider = match resolve_stt_provider(&settings) {
        Ok(p) => p,
        Err(err) => {
            state.voice.cancel_recording();
            emit_voice_state(
                app,
                VoiceState::Idle,
                0.0,
                [0.0; SPECTRUM_BANDS],
                false,
                VoiceMode::PushToTalk,
                None,
                None,
            );
            return Err(err);
        }
    };

    emit_voice_state(
        app,
        VoiceState::Transcribing,
        0.0,
        [0.0; SPECTRUM_BANDS],
        false,
        VoiceMode::PushToTalk,
        None,
        None,
    );

    let transcript = match state.voice.stop_and_transcribe(&provider).await {
        Ok(t) => t,
        Err(err) => {
            emit_voice_state(
                app,
                VoiceState::Idle,
                0.0,
                [0.0; SPECTRUM_BANDS],
                false,
                VoiceMode::PushToTalk,
                None,
                None,
            );
            return Err(err);
        }
    };

    let phase = state.orchestrator.status().phase;
    let agent_busy = matches!(
        phase,
        AgentPhase::Observing | AgentPhase::Thinking | AgentPhase::Acting | AgentPhase::Confirming
    );

    match classify_voice_intent(&transcript, agent_busy) {
        VoiceIntent::Stop => {
            state.watchdog.trigger_abort("voice_stop");
            state.orchestrator.stop();
        }
        VoiceIntent::Pause => state.orchestrator.pause(),
        VoiceIntent::Resume => {
            state.orchestrator.resume();
        }
        VoiceIntent::Steer(text) => {
            state.orchestrator.enqueue_steering(text);
        }
        VoiceIntent::NewTask(_) => {}
    }

    emit_voice_state(
        app,
        VoiceState::Idle,
        0.0,
        [0.0; SPECTRUM_BANDS],
        false,
        VoiceMode::PushToTalk,
        (!transcript.trim().is_empty()).then(|| transcript.clone()),
        None,
    );

    Ok(transcript)
}

fn spawn_live_utterance_dispatcher(
    app: AppHandle,
    provider: SttProvider,
    mut rx: tokio::sync::mpsc::UnboundedReceiver<Vec<u8>>,
    cancel: Arc<AtomicBool>,
) {
    tauri::async_runtime::spawn(async move {
        while let Some(wav_bytes) = rx.recv().await {
            if cancel.load(Ordering::SeqCst) {
                break;
            }
            let Some(state) = app.try_state::<AppState>() else {
                break;
            };
            if !state.voice.is_live_active() {
                break;
            }

            emit_voice_state(
                &app,
                VoiceState::Transcribing,
                0.0,
                [0.0; SPECTRUM_BANDS],
                true,
                VoiceMode::Live,
                None,
                None,
            );

            let result = tokio::time::timeout(
                Duration::from_secs(12),
                state.voice.transcribe_wav(&provider, wav_bytes),
            ).await.unwrap_or_else(|_| Err("Voice transcription timed out. Please repeat the command.".into()));
            let transcript = match result {
                Ok(t) => t,
                Err(err) => {

                    if !cancel.load(Ordering::SeqCst) && state.voice.is_live_active() {
                        emit_voice_state(
                            &app,
                            VoiceState::Recording,
                            0.0,
                            [0.0; SPECTRUM_BANDS],
                            true,
                            VoiceMode::Live,
                            None,
                            None,
                        );
                        let _ = app.emit_to("pill", "voice:error", err);
                    }
                    continue;
                }
            };

            if cancel.load(Ordering::SeqCst) || !state.voice.is_live_active() {
                break;
            }

            let trimmed = transcript.trim().to_string();
            if !is_clear_voice_instruction(&trimmed) {

                emit_voice_state(
                    &app,
                    VoiceState::Recording,
                    0.0,
                    [0.0; SPECTRUM_BANDS],
                    true,
                    VoiceMode::Live,
                    None,
                    Some("No clear command heard. Please try again.".into()),
                );
                continue;
            }

            let agent_busy = state.orchestrator.is_running();

            let guidance = match classify_voice_intent(&trimmed, agent_busy) {
                VoiceIntent::Stop => {
                    tracing::info!("Live voice command: stop");
                    state.watchdog.trigger_abort("voice_stop");
                    state.orchestrator.stop();
                    Some("Stopped by voice — still listening".to_string())
                }
                VoiceIntent::Pause => {
                    tracing::info!("Live voice command: pause");
                    state.orchestrator.pause();
                    Some("Paused — say resume or stop".to_string())
                }
                VoiceIntent::Resume => {
                    tracing::info!("Live voice command: resume");
                    state.orchestrator.resume();
                    Some("Resumed".to_string())
                }
                VoiceIntent::Steer(correction) => {
                    state.orchestrator.enqueue_steering(correction);
                    Some("Listening for more instructions...".into())
                }
                VoiceIntent::NewTask(instruction) => {
                    if let Err(err) = start_task_internal(instruction, app.clone()).await {
                        let _ = app.emit_to("pill", "voice:error", err);
                    }
                    None
                }
            };

            if !cancel.load(Ordering::SeqCst) && state.voice.is_live_active() {
                emit_voice_state(
                    &app,
                    VoiceState::Recording,
                    0.0,
                    [0.0; SPECTRUM_BANDS],
                    true,
                    VoiceMode::Live,
                    Some(trimmed),
                    guidance,
                );
            }
        }
        // A disconnected mic closes the sender without a user stop request.
        if !cancel.load(Ordering::SeqCst) {
            if let Some(state) = app.try_state::<AppState>() {
                let mut session = state.live_session_cancel.lock().unwrap_or_else(|e| e.into_inner());
                if session.as_ref().is_some_and(|active| Arc::ptr_eq(active, &cancel)) {
                    session.take();
                    let error = state.voice.stop_live_session().err()
                        .unwrap_or_else(|| "Microphone stopped. Start voice again.".into());
                    emit_voice_state(&app, VoiceState::Idle, 0.0, [0.0; SPECTRUM_BANDS],
                        false, VoiceMode::Live, None, None);
                    let _ = app.emit_to("pill", "voice:error", error);
                }
            }
        }
    });
}

#[tauri::command]
fn list_provider_presets() -> Vec<ProviderPreset> {
    default_presets()
}

#[tauri::command]
fn get_agent_status(state: State<'_, AppState>) -> AgentStatus {
    state.orchestrator.status()
}

#[tauri::command]
fn get_settings(state: State<'_, AppState>) -> AppSettings {
    state.settings_store.load()
}

#[tauri::command]
fn save_settings(
    settings: AppSettings,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    if let Some(url) = settings.custom_base_url.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        providers::openai_compat::validate_base_url(url)?;
    }
    state.settings_store.save(&settings)?;
    let _ = app.emit("settings:updated", &settings);
    Ok(())
}

#[tauri::command]
fn save_api_key(
    provider_id: String,
    api_key: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    KeyVault::set_key(&provider_id, &api_key)?;
    if matches!(provider_id.as_str(), "gemini-live" | "gemini-flash") {
        *state.live_provider.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    Ok(())
}

#[tauri::command]
fn has_api_key(provider_id: String) -> Result<bool, String> {
    Ok(resolve_provider_api_key(&provider_id)?.is_some())
}

#[tauri::command]
fn delete_api_key(provider_id: String, state: State<'_, AppState>) -> Result<(), String> {
    KeyVault::delete_key(&provider_id)?;
    if matches!(provider_id.as_str(), "gemini-live" | "gemini-flash") {
        *state.live_provider.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    Ok(())
}

#[tauri::command]
fn resize_pill(height: u32, app: AppHandle) -> Result<(), String> {
    let clamped = height.clamp(60, 480);
    if let Some(pill) = app.get_webview_window("pill") {
        pill.set_size(tauri::LogicalSize::new(480.0, clamped as f64))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn get_or_build_provider(
    state: &AppState,
    preset: &ProviderPreset,
    api_key: Option<String>,
    model_override: Option<String>,
    base_url_override: Option<String>,
) -> Result<Arc<dyn VisionProvider>, String> {
    let resolved_model = model_override
        .clone()
        .map(|m| m.trim().to_string())
        .filter(|m| !m.is_empty())
        .unwrap_or_else(|| preset.default_model.clone());
    let resolved_base = base_url_override
        .clone()
        .map(|u| u.trim().to_string())
        .filter(|u| !u.is_empty())
        .unwrap_or_else(|| preset.base_url.clone());

    if preset.kind == providers::ProviderKind::GeminiNative
        && (preset.id == "gemini-live" || resolved_model.to_ascii_lowercase().contains("live"))
    {
        let key = api_key
            .filter(|k| !k.trim().is_empty())
            .ok_or_else(|| format!("API key required for provider '{}'", preset.id))?;
        let mut guard = state.live_provider.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((ref cached_base, ref cached_model, ref cached)) = *guard {
            if cached_base == &resolved_base && cached_model == &resolved_model && cached.uses_key(&key) {
                return Ok(cached.clone());
            }
        }
        let fresh = Arc::new(GeminiLiveProvider::new(&resolved_base, key, resolved_model.clone())?);
        *guard = Some((resolved_base, resolved_model, fresh.clone()));
        return Ok(fresh);
    }

    build_provider(preset, api_key, model_override, base_url_override)
}

#[tauri::command]
async fn list_provider_models(
    provider_id: String,
    base_url: Option<String>,
) -> Result<Vec<providers::ModelOption>, String> {
    let preset = find_preset(&provider_id)?;
    let api_key = resolve_provider_api_key(&provider_id)?;
    providers::fetch_provider_models(&preset, api_key, base_url).await
}

#[tauri::command]
async fn test_provider_connection(
    provider_id: String,
    model: String,
    base_url: Option<String>,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let preset = find_preset(&provider_id)?;
    let api_key = resolve_provider_api_key(&provider_id)?;
    let model_override = (!model.trim().is_empty()).then_some(model);
    let base_url_override = base_url.filter(|u| preset.id == "custom-openai" && !u.trim().is_empty());
    let provider =
        get_or_build_provider(&state, &preset, api_key, model_override, base_url_override)?;
    provider.test_connection().await
}

fn reserve_task(slot: &Arc<tokio::sync::Mutex<()>>) -> Result<tokio::sync::OwnedMutexGuard<()>, String> {
    slot.clone().try_lock_owned().map_err(|_| "A task is already running. Stop it first.".into())
}

async fn start_task_internal(prompt: String, app: AppHandle) -> Result<(), String> {
    let Some(state) = app.try_state::<AppState>() else {
        return Err("Application state unavailable.".into());
    };
    let trimmed = prompt.trim().to_string();
    if trimmed.is_empty() {
        return Err("Prompt cannot be empty.".into());
    }
    // Reserve before resolving credentials or resetting the shared watchdog.
    let task_slot = reserve_task(&state.task_slot)?;
    state.watchdog.reset_abort();

    let settings = state.settings_store.load();
    let preset = find_preset(&settings.active_provider_id)?;
    if !preset.supports_vision {
        return Err("Choose a vision provider in Settings. This preset supports voice input only.".into());
    }
    let api_key = resolve_provider_api_key(&settings.active_provider_id)?;
    let model_override = (!settings.active_model.trim().is_empty()).then(|| settings.active_model.clone());
    let base_url_override = if settings.active_provider_id == "custom-openai" {
        settings.custom_base_url.clone()
    } else {
        None
    };

    let provider =
        get_or_build_provider(&state, &preset, api_key, model_override, base_url_override)?;
    let active_model = if settings.active_model.trim().is_empty() {
        preset.default_model.clone()
    } else {
        settings.active_model.clone()
    };

    if let Ok(mut guard) = state.prev_sample.lock() {
        *guard = None;
    }
    if let Ok(mut gate) = state.change_gate.lock() {
        gate.clear_sensitive();
    }

    let (width, height) = capture::get_screen_dimensions();
    #[cfg(windows)]
    let initial_cursor = pointer::foreground_center(width, height);
    #[cfg(not(windows))]
    let initial_cursor = ((width / 2) as i32, (height / 2) as i32);
    let env = Arc::new(WindowsAgentEnv {
        cursor: Mutex::new(initial_cursor),
        goal: trimmed.to_lowercase(),
        observed_view: Mutex::default(),
        app: app.clone(),
        settings_store: state.settings_store.clone(),
        watchdog: state.watchdog.clone(),
        prev_sample: state.prev_sample.clone(),
        change_gate: state.change_gate.clone(),
        churn_tracker: Mutex::new(ChurnTracker::new()),
        secret_scrubber: state.orchestrator.secret_scrubber(),
    });
    let orchestrator = state.orchestrator.clone();
    let scrubber = state.orchestrator.secret_scrubber();
    let provider_id = settings.active_provider_id.clone();
    let confirm_high_risk = settings.confirm_high_risk;
    let speed_percent = settings.mouse_speed_percent;
    let max_steps = settings.max_steps;

    tokio::spawn(async move {
        let _task_slot = task_slot;
        if let Err(err) = orchestrator
            .run_task(
                trimmed,
                provider,
                env,
                provider_id,
                active_model,
                confirm_high_risk,
                speed_percent,
                max_steps,
            )
            .await
        {
            tracing::error!("Agent task failed: {}", scrubber.scrub(&err));
        }
    });

    Ok(())
}

#[tauri::command]
async fn start_task(prompt: String, app: AppHandle) -> Result<(), String> {
    start_task_internal(prompt, app).await
}

#[tauri::command]
fn pause_task(state: State<'_, AppState>) -> Result<(), String> {
    state.orchestrator.pause();
    Ok(())
}

#[tauri::command]
fn resume_task(state: State<'_, AppState>) -> Result<(), String> {
    state.orchestrator.resume();
    Ok(())
}

#[tauri::command]
fn stop_task(state: State<'_, AppState>) -> Result<(), String> {
    state.watchdog.trigger_abort("user_stopped");
    state.orchestrator.stop();
    Ok(())
}

#[tauri::command]
fn respond_confirmation(
    request_id: String,
    decision: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let parsed = match decision.as_str() {
        "allow_once" => ConfirmDecision::AllowOnce,
        "allow_task" => ConfirmDecision::AllowTask,
        "cancel" => ConfirmDecision::Cancel,
        other => return Err(format!("Invalid confirmation decision: {other}")),
    };
    state.orchestrator.respond_confirmation(&request_id, parsed)
}

#[tauri::command]
fn start_voice_recording(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let settings = state.settings_store.load();
    match settings.voice_mode {
        VoiceMode::Live => {
            // Fail fast if no STT key is saved before opening the mic.
            let stt_provider = resolve_stt_provider(&settings)?;
            let (std_tx, std_rx) = std::sync::mpsc::channel::<Vec<u8>>();
            let (tokio_tx, tokio_rx) = tokio::sync::mpsc::unbounded_channel::<Vec<u8>>();
            let cancel = Arc::new(AtomicBool::new(false));
            state.voice.start_live_session(
                spawn_voice_level_callback(app.clone()),
                std_tx,
            )?;
            *state
                .live_session_cancel
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = Some(Arc::clone(&cancel));

            let bridge_cancel = Arc::clone(&cancel);
            std::thread::Builder::new()
                .name("openfall-live-vad-bridge".to_string())
                .spawn(move || {
                    while let Ok(wav) = std_rx.recv() {
                        if bridge_cancel.load(Ordering::SeqCst) || tokio_tx.send(wav).is_err() {
                            break;
                        }
                    }
                })
                .map_err(|e| format!("Failed to spawn live voice bridge thread: {e}"))?;

            emit_voice_state(
                &app,
                VoiceState::Recording,
                0.0,
                [0.0; SPECTRUM_BANDS],
                true,
                VoiceMode::Live,
                None,
                Some("Live — speak naturally".to_string()),
            );
            spawn_live_utterance_dispatcher(app, stt_provider, tokio_rx, cancel);
            Ok(())
        }
        VoiceMode::PushToTalk => {
            state.voice.start_recording(spawn_voice_level_callback(app.clone()))?;
            emit_voice_state(
                &app,
                VoiceState::Recording,
                0.0,
                [0.0; SPECTRUM_BANDS],
                false,
                VoiceMode::PushToTalk,
                None,
                None,
            );
            Ok(())
        }
    }
}

#[tauri::command]
async fn stop_voice_recording(app: AppHandle) -> Result<String, String> {
    let is_live = app
        .try_state::<AppState>()
        .is_some_and(|s| s.voice.is_live_active());
    if is_live {
        if let Some(state) = app.try_state::<AppState>() {
            if let Some(cancel) = state
                .live_session_cancel
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take()
            {
                cancel.store(true, Ordering::SeqCst);
            }
            let _ = state.voice.stop_live_session();
            let mode = state.settings_store.load().voice_mode;
            emit_voice_state(
                &app,
                VoiceState::Idle,
                0.0,
                [0.0; SPECTRUM_BANDS],
                false,
                mode,
                None,
                None,
            );
        }
        return Ok(String::new());
    }
    finish_voice_recording_internal(&app).await
}

#[tauri::command]
fn open_settings_window(app: AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("settings") {
        win.show().map_err(|e| e.to_string())?;
        win.set_focus().map_err(|e| e.to_string())?;
        Ok(())
    } else {
        Err("Settings window not found.".into())
    }
}

#[tauri::command]
fn reset_agent_history(state: State<'_, AppState>) -> Result<(), String> {
    let _slot = reserve_task(&state.task_slot)?;
    state.orchestrator.reset_history();
    Ok(())
}

fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let toggle_pill = MenuItem::with_id(app, "toggle_pill", "Toggle OpenFall", true, None::<&str>)?;
    let pause_resume = MenuItem::with_id(app, "pause_resume", "Pause / Resume", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", "Settings...", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&toggle_pill, &pause_resume, &settings, &quit])?;

    let mut builder = TrayIconBuilder::new()
        .menu(&menu)
        .tooltip("OpenFall — Computer Use Agent")
        .on_menu_event(|app, event| match event.id().as_ref() {
            "toggle_pill" => {
                if let Some(pill) = app.get_webview_window("pill") {
                    if pill.is_visible().unwrap_or(false) {
                        let _ = pill.hide();
                    } else {
                        let _ = pill.show();
                        let _ = pill.set_focus();
                    }
                }
            }
            "pause_resume" => {
                if let Some(state) = app.try_state::<AppState>() {
                    if state.orchestrator.is_running() {
                        if state.orchestrator.status().phase == AgentPhase::Paused {
                            state.orchestrator.resume();
                        } else {
                            state.orchestrator.pause();
                        }
                    }
                }
            }
            "settings" => {
                let _ = open_settings_window(app.clone());
            }
            "quit" => {
                if let Some(state) = app.try_state::<AppState>() {
                    state.watchdog.stop();
                }
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: TrayMouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let app = tray.app_handle();
                if let Some(pill) = app.get_webview_window("pill") {
                    let _ = pill.show();
                    let _ = pill.set_focus();
                }
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    let _ = builder.build(app)?;
    Ok(())
}

fn default_ptt_shortcut() -> Shortcut {
    Shortcut::new(Some(Modifiers::CONTROL), Code::Space)
}

fn parse_ptt_shortcut(spec: &str) -> Shortcut {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return default_ptt_shortcut();
    }
    let mut mods = Modifiers::empty();
    let mut key: Option<Code> = None;
    for part in trimmed.split('+').map(str::trim).filter(|p| !p.is_empty()) {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => mods |= Modifiers::CONTROL,
            "alt" | "option" => mods |= Modifiers::ALT,
            "shift" => mods |= Modifiers::SHIFT,
            "super" | "meta" | "win" | "windows" | "cmd" => mods |= Modifiers::SUPER,
            "space" | "spacebar" => key = Some(Code::Space),
            "f1" => key = Some(Code::F1),
            "f2" => key = Some(Code::F2),
            "f3" => key = Some(Code::F3),
            "f4" => key = Some(Code::F4),
            "f5" => key = Some(Code::F5),
            "f6" => key = Some(Code::F6),
            "f7" => key = Some(Code::F7),
            "f8" => key = Some(Code::F8),
            "f9" => key = Some(Code::F9),
            "f10" => key = Some(Code::F10),
            "f11" => key = Some(Code::F11),
            "f12" => key = Some(Code::F12),
            other if other.len() == 1 => {
                let c = other.as_bytes()[0];
                if let Some(code) = match c {
                    b'a' => Some(Code::KeyA),
                    b'b' => Some(Code::KeyB),
                    b'c' => Some(Code::KeyC),
                    b'd' => Some(Code::KeyD),
                    b'e' => Some(Code::KeyE),
                    b'f' => Some(Code::KeyF),
                    b'g' => Some(Code::KeyG),
                    b'h' => Some(Code::KeyH),
                    b'i' => Some(Code::KeyI),
                    b'j' => Some(Code::KeyJ),
                    b'k' => Some(Code::KeyK),
                    b'l' => Some(Code::KeyL),
                    b'm' => Some(Code::KeyM),
                    b'n' => Some(Code::KeyN),
                    b'o' => Some(Code::KeyO),
                    b'p' => Some(Code::KeyP),
                    b'q' => Some(Code::KeyQ),
                    b'r' => Some(Code::KeyR),
                    b's' => Some(Code::KeyS),
                    b't' => Some(Code::KeyT),
                    b'u' => Some(Code::KeyU),
                    b'v' => Some(Code::KeyV),
                    b'w' => Some(Code::KeyW),
                    b'x' => Some(Code::KeyX),
                    b'y' => Some(Code::KeyY),
                    b'z' => Some(Code::KeyZ),
                    b'0' => Some(Code::Digit0),
                    b'1' => Some(Code::Digit1),
                    b'2' => Some(Code::Digit2),
                    b'3' => Some(Code::Digit3),
                    b'4' => Some(Code::Digit4),
                    b'5' => Some(Code::Digit5),
                    b'6' => Some(Code::Digit6),
                    b'7' => Some(Code::Digit7),
                    b'8' => Some(Code::Digit8),
                    b'9' => Some(Code::Digit9),
                    _ => None,
                } {
                    key = Some(code);
                } else {
                    tracing::warn!("Invalid ptt_hotkey '{trimmed}'; falling back to Ctrl+Space");
                    return default_ptt_shortcut();
                }
            }
            _ => {
                tracing::warn!("Invalid ptt_hotkey '{trimmed}'; falling back to Ctrl+Space");
                return default_ptt_shortcut();
            }
        }
    }
    let Some(code) = key else {
        tracing::warn!("Invalid ptt_hotkey '{trimmed}' (missing key); falling back to Ctrl+Space");
        return default_ptt_shortcut();
    };
    let modifiers = (!mods.is_empty()).then_some(mods);
    Shortcut::new(modifiers, code)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    capture::ensure_dpi_aware();

    let env_filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("openfall_lib=info,warn"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(env_filter)
        .try_init();

    let settings_store = SettingsStore::new().unwrap_or_else(|_| {
        SettingsStore::with_path(std::env::temp_dir().join("openfall-settings.json"))
    });
    let initial_settings = settings_store.load();
    let watchdog = SafetyWatchdog::new(initial_settings.double_esc_window_ms, 40);
    let _ = watchdog.start();

    let state = AppState {
        settings_store,
        orchestrator: Arc::new(AgentOrchestrator::new()),
        task_slot: Arc::default(),
        watchdog: watchdog.clone(),
        voice: VoiceController::new(),
        live_session_cancel: Mutex::new(None),
        prev_sample: Arc::new(Mutex::new(None)),
        change_gate: Arc::new(Mutex::new(ChangeGate::default())),
        live_provider: Mutex::new(None),
    };

    let ptt_shortcut = parse_ptt_shortcut(&initial_settings.ptt_hotkey);
    let fallback_shortcut = default_ptt_shortcut();
    let active_shortcut = std::sync::Arc::new(Mutex::new(ptt_shortcut));
    let handler_shortcut = Arc::clone(&active_shortcut);

    tauri::Builder::default()
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(move |app, shortcut, event| {
                    let expected = *handler_shortcut.lock().unwrap_or_else(|e| e.into_inner());
                    if shortcut == &expected && event.state() == ShortcutState::Pressed {
                        if let Some(pill) = app.get_webview_window("pill") {
                            let _ = pill.show();
                            let _ = pill.set_focus();
                        }
                        if let Some(app_state) = app.try_state::<AppState>() {
                            if app_state.voice.is_live_active() {
                                let app_clone = app.clone();
                                tauri::async_runtime::spawn(async move {
                                    if let Err(err) = stop_voice_recording(app_clone.clone()).await {
                                        let _ = app_clone.emit_to("pill", "voice:error", err);
                                    }
                                });
                            } else {
                                match app_state.voice.state() {
                                    VoiceState::Idle => {
                                        if let Err(err) = start_voice_recording(app.clone(), app_state) {
                                            let _ = app.emit_to("pill", "voice:error", err);
                                        }
                                    }
                                    VoiceState::Recording => {
                                        let app_clone = app.clone();
                                        tauri::async_runtime::spawn(async move {
                                            if let Err(err) =
                                                finish_voice_recording_internal(&app_clone).await
                                            {
                                                let _ = app_clone.emit_to("pill", "voice:error", err);
                                            }
                                        });
                                    }
                                    VoiceState::Transcribing => {}
                                }
                            }
                        }
                    }
                })
                .build(),
        )
        .manage(state)
        .setup(move |app| {
            // Keep overlay excluded from screen capture and click-through; keep pill visible in user screenshots.
            if let Some(overlay) = app.get_webview_window("overlay") {
                let _ = overlay.set_content_protected(true);
                let _ = overlay.set_ignore_cursor_events(true);
            }
            // Hide Settings instead of destroying it when the user clicks X.
            if let Some(settings_win) = app.get_webview_window("settings") {
                let win_clone = settings_win.clone();
                settings_win.on_window_event(move |event| {
                    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        let _ = win_clone.hide();
                    }
                });
            }
            if let Err(err) = app.global_shortcut().register(ptt_shortcut) {
                if ptt_shortcut != fallback_shortcut {
                    tracing::warn!(
                        "Could not register configured ptt_hotkey '{}': {err}; falling back to Ctrl+Space",
                        initial_settings.ptt_hotkey
                    );
                    if let Err(fb_err) = app.global_shortcut().register(fallback_shortcut) {
                        tracing::warn!("Could not register fallback Ctrl+Space global shortcut: {fb_err}");
                    } else {
                        *active_shortcut.lock().unwrap_or_else(|e| e.into_inner()) = fallback_shortcut;
                    }
                } else {
                    tracing::warn!("Could not register Ctrl+Space global shortcut: {err}");
                }
            }
            if let Err(err) = setup_tray(app.handle()) {
                tracing::warn!("Could not initialize system tray: {err}");
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            list_provider_presets,
            list_provider_models,
            get_agent_status,
            get_settings,
            save_settings,
            save_api_key,
            has_api_key,
            delete_api_key,
            test_provider_connection,
            start_task,
            pause_task,
            resume_task,
            stop_task,
            respond_confirmation,
            start_voice_recording,
            stop_voice_recording,
            open_settings_window,
            reset_agent_history,
            resize_pill,
        ])
        .build(tauri::generate_context!())
        .expect("error while building OpenFall")
        .run(move |_app, event| {
            if matches!(event, tauri::RunEvent::ExitRequested { .. } | tauri::RunEvent::Exit) {
                watchdog.stop();
            }
        });
}

#[cfg(test)]
mod tests {
    use super::compute_non_overlapping_pill_pos;

    #[test]
    fn task_slot_excludes_duplicate_launches_before_worker_start() {
        let slot = Default::default();
        let first = super::reserve_task(&slot).unwrap();
        assert!(super::reserve_task(&slot).is_err());
        drop(first);
        assert!(super::reserve_task(&slot).is_ok());
    }

    #[test]
    fn pill_repositioning_stays_clear_across_quadrants_and_dpi() {
        let cases = [
            // 100% DPI 1920x1080
            ((480u32, 60u32), (1920u32, 1080u32)),
            // 125% DPI
            ((600, 75), (1920, 1080)),
            // 150% DPI 2560x1600
            ((720, 90), (2560, 1600)),
            // 200% DPI 3840x2160
            ((960, 120), (3840, 2160)),
        ];

        for (pill_size, screen) in cases {
            let sw = screen.0 as i32;
            let sh = screen.1 as i32;
            // Non-overlapping target returns None
            let far_pill = (20, sh - pill_size.1 as i32 - 80);
            assert_eq!(
                compute_non_overlapping_pill_pos((sw - 100, 20, sw - 20, 60), far_pill, pill_size, screen),
                None
            );

            // Targets in all 4 quadrants covered by the pill force a valid non-overlapping move
            let quadrants = [
                (100, 100, 260, 160),
                (sw - 300, 100, sw - 100, 160),
                (100, sh - 200, 260, sh - 120),
                (sw - 300, sh - 200, sw - 100, sh - 120),
            ];
            for target in quadrants {
                let overlapping_pill = (target.0, target.1);
                let moved = compute_non_overlapping_pill_pos(target, overlapping_pill, pill_size, screen)
                    .expect("overlapping pill must reposition");
                assert!(moved.0 >= 0 && moved.1 >= 0);
                assert!(moved.0 + pill_size.0 as i32 <= sw);
                assert!(moved.1 + pill_size.1 as i32 <= sh);
                let overlaps = moved.0 - 12 < target.2
                    && moved.0 + pill_size.0 as i32 + 12 > target.0
                    && moved.1 - 12 < target.3
                    && moved.1 + pill_size.1 as i32 + 12 > target.1;
                assert!(!overlaps, "moved pill {moved:?} still overlaps {target:?}");
            }
        }
    }

    #[test]
    fn pill_repositioning_clears_full_drag_rectangle() {
        let screen = (2560u32, 1600u32);
        let pill_size = (720u32, 90u32);
        // Diagonal Paint stroke passing directly through the centered pill near the top/middle
        let drag_rect = (700, 500, 1750, 1150);
        let centered_pill = (920, 719);
        let moved = compute_non_overlapping_pill_pos(drag_rect, centered_pill, pill_size, screen)
            .expect("pill overlapping drag stroke must move clear");
        let overlaps = moved.0 < drag_rect.2
            && moved.0 + pill_size.0 as i32 > drag_rect.0
            && moved.1 < drag_rect.3
            && moved.1 + pill_size.1 as i32 > drag_rect.1;
        assert!(!overlaps, "moved pill {moved:?} still overlaps drag rect {drag_rect:?}");
    }
}
