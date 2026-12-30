use crate::agent::AgentAction;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::Instant;

pub mod privacy;
pub use privacy::{check_sensitive_window, is_sensitive_window, DEFAULT_BLOCKED_WINDOW_KEYWORDS};

#[cfg(windows)]
mod hooks;

/// Tracks double-Esc presses within a configurable window (default 500ms).
#[derive(Debug, Default)]
pub struct DoubleEscDetector {
    last_press_ms: Option<u64>,
    window_ms: u64,
}

impl DoubleEscDetector {
    pub fn new(window_ms: u64) -> Self {
        Self {
            last_press_ms: None,
            window_ms,
        }
    }

    pub fn register_esc(&mut self, now_ms: u64) -> bool {
        if let Some(prev) = self.last_press_ms {
            if now_ms < prev {
                self.last_press_ms = Some(now_ms);
                return false;
            }
            if now_ms - prev <= self.window_ms {
                self.last_press_ms = None;
                return true;
            }
        }
        self.last_press_ms = Some(now_ms);
        false
    }

    pub fn reset(&mut self) {
        self.last_press_ms = None;
    }
}

fn contains_risky_keyword(lower_text: &str, keyword: &str) -> bool {
    // Multi-word / CLI patterns match directly anywhere in the text.
    if keyword.contains([' ', '/', '-']) {
        return lower_text.contains(keyword);
    }
    // Single-word keywords require a non-alphanumeric boundary before the word
    // so benign labels like "Information" ("format") or "Ascending" ("send")
    // do not trigger false confirmation modals.
    let mut start = 0;
    while let Some(rel) = lower_text[start..].find(keyword) {
        let idx = start + rel;
        let preceded_by_word_char = lower_text[..idx]
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric);
        if !preceded_by_word_char {
            return true;
        }
        start = idx + keyword.len();
    }
    false
}

/// Checks whether a proposed action should require explicit user confirmation.
pub fn is_high_risk_action(action: &AgentAction, target_label: Option<&str>) -> bool {
    const RISKY_KEYWORDS: &[&str] = &[
        "delete",
        "remove",
        "format",
        "uninstall",
        "pay",
        "purchase",
        "checkout",
        "send",
        "transfer",
        "empty recycle bin",
        "empty trash",
        "factory reset",
        "rm -rf",
        "del /",
        "erase /",
        "rmdir /s",
        "rd /s",
        "remove-item",
        "drop table",
        "truncate table",
        "git push --force",
        "git reset --hard",
        "diskpart",
    ];

    if let AgentAction::Hotkey { keys } = action {
        let has_shift = keys.iter().any(|k| k.trim().eq_ignore_ascii_case("shift"));
        let has_delete = keys.iter().any(|k| {
            let trimmed = k.trim();
            trimmed.eq_ignore_ascii_case("delete") || trimmed.eq_ignore_ascii_case("del")
        });
        if has_shift && has_delete {
            return true;
        }
    }

    if let Some(label) = target_label {
        let lower = label.to_lowercase();
        if RISKY_KEYWORDS.iter().any(|kw| contains_risky_keyword(&lower, kw)) {
            return true;
        }
    }

    if let AgentAction::TypeText { text, .. } = action {
        let lower = text.to_lowercase();
        if RISKY_KEYWORDS.iter().any(|kw| contains_risky_keyword(&lower, kw)) {
            return true;
        }
    }

    false
}

#[derive(Debug, Default)]
pub(crate) struct MouseTakeoverDetector {
    threshold_px: i32,
    anchor_pos: Option<(i32, i32)>,
}

impl MouseTakeoverDetector {
    #[cfg(any(windows, test))]
    pub(crate) fn new(threshold_px: i32) -> Self {
        Self {
            threshold_px,
            anchor_pos: None,
        }
    }

    #[cfg(any(windows, test))]
    pub(crate) fn on_physical_event(
        &mut self,
        current: (i32, i32),
        agent_active: bool,
        already_aborted: bool,
    ) -> bool {
        if !agent_active || already_aborted {
            self.anchor_pos = None;
            return false;
        }
        match self.anchor_pos {
            Some(anchor) => {
                if exceeds_distance(anchor, current, self.threshold_px) {
                    self.anchor_pos = None;
                    return true;
                }
                false
            }
            None => {
                self.anchor_pos = Some(current);
                false
            }
        }
    }

    #[cfg(any(windows, test))]
    pub(crate) fn reset(&mut self) {
        self.anchor_pos = None;
    }
}

/// Returns true if the Euclidean distance between `anchor` and `current` strictly exceeds `threshold_px`.
pub(crate) fn exceeds_distance(anchor: (i32, i32), current: (i32, i32), threshold_px: i32) -> bool {
    if threshold_px <= 0 {
        return false;
    }
    let dx = (current.0 as i64) - (anchor.0 as i64);
    let dy = (current.1 as i64) - (anchor.1 as i64);
    let t = threshold_px as i64;
    dx * dx + dy * dy > t * t
}

#[cfg(any(windows, test))]
pub(crate) fn current_timestamp_ms() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// Hardware-level safety watchdog that monitors double-Esc and physical mouse takeover.
///
/// On Windows, [`SafetyWatchdog::start`] installs low-level `WH_KEYBOARD_LL` and
/// `WH_MOUSE_LL` hooks on a dedicated OS thread with a Win32 message loop.
/// Mouse takeover only fires when `agent_active` is `true` and ignores injected
/// events (`LLMHF_INJECTED`) emitted by OpenFall itself.
#[derive(Clone)]
pub struct SafetyWatchdog {
    double_esc_window_ms: u64,
    mouse_takeover_px: i32,
    abort_flag: Arc<AtomicBool>,
    agent_active: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
    abort_reason: Arc<Mutex<Option<String>>>,
    thread_id: Arc<AtomicU32>,
    thread_handle: Arc<Mutex<Option<JoinHandle<()>>>>,
}

impl SafetyWatchdog {
    pub fn new(double_esc_window_ms: u64, mouse_takeover_px: i32) -> Self {
        Self {
            double_esc_window_ms,
            mouse_takeover_px,
            abort_flag: Arc::new(AtomicBool::new(false)),
            agent_active: Arc::new(AtomicBool::new(false)),
            running: Arc::new(AtomicBool::new(false)),
            abort_reason: Arc::new(Mutex::new(None)),
            thread_id: Arc::new(AtomicU32::new(0)),
            thread_handle: Arc::new(Mutex::new(None)),
        }
    }

    pub fn start(&self) -> Result<(), String> {
        if self
            .running
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Ok(());
        }

        #[cfg(windows)]
        {
            match hooks::start_hooks(
                self.double_esc_window_ms,
                self.mouse_takeover_px,
                Arc::clone(&self.abort_flag),
                Arc::clone(&self.agent_active),
                Arc::clone(&self.running),
                Arc::clone(&self.abort_reason),
                Arc::clone(&self.thread_id),
            ) {
                Ok(handle) => {
                    if let Ok(mut guard) = self.thread_handle.lock() {
                        *guard = Some(handle);
                    }
                    Ok(())
                }
                Err(err) => {
                    self.running.store(false, Ordering::SeqCst);
                    Err(err)
                }
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (self.double_esc_window_ms, self.mouse_takeover_px);
            Ok(())
        }
    }

    pub fn stop(&self) {
        let was_running = self.running.swap(false, Ordering::SeqCst);
        let tid = self.thread_id.swap(0, Ordering::SeqCst);

        #[cfg(windows)]
        {
            if was_running && tid != 0 {
                hooks::post_quit(tid);
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (was_running, tid);
        }

        let handle = self
            .thread_handle
            .lock()
            .ok()
            .and_then(|mut guard| guard.take());
        if let Some(join_handle) = handle {
            let _ = join_handle.join();
        }
    }

    pub fn set_agent_active(&self, active: bool) {
        self.agent_active.store(active, Ordering::SeqCst);
        #[cfg(windows)]
        hooks::reset_mouse_anchor();
    }

    pub fn reset_abort(&self) {
        self.abort_flag.store(false, Ordering::SeqCst);
        if let Ok(mut guard) = self.abort_reason.lock() {
            *guard = None;
        }
        #[cfg(windows)]
        hooks::reset_detectors();
    }

    pub fn is_aborted(&self) -> bool {
        self.abort_flag.load(Ordering::SeqCst)
    }

    pub fn abort_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.abort_flag)
    }

    pub fn abort_reason(&self) -> Option<String> {
        self.abort_reason.lock().ok().and_then(|g| g.clone())
    }

    pub fn trigger_abort(&self, reason: impl Into<String>) {
        if let Ok(mut guard) = self.abort_reason.lock() {
            *guard = Some(reason.into());
        }
        self.abort_flag.store(true, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn double_esc_triggers_within_window() {
        let mut detector = DoubleEscDetector::new(500);
        assert!(!detector.register_esc(1000));
        assert!(detector.register_esc(1350));
        // Resets after firing
        assert!(!detector.register_esc(1400));
    }

    #[test]
    fn double_esc_triggers_on_exact_boundary_and_resets() {
        let mut detector = DoubleEscDetector::new(500);
        assert!(!detector.register_esc(1000));
        assert!(detector.register_esc(1500));

        assert!(!detector.register_esc(2000));
        detector.reset();
        assert!(!detector.register_esc(2100));
    }

    #[test]
    fn double_esc_ignores_slow_presses() {
        let mut detector = DoubleEscDetector::new(500);
        assert!(!detector.register_esc(1000));
        assert!(!detector.register_esc(1800));
    }

    #[test]
    fn flags_high_risk_actions() {
        assert!(is_high_risk_action(
            &AgentAction::ClickElement { id: 4 },
            Some("Delete Forever")
        ));
        assert!(is_high_risk_action(
            &AgentAction::TypeText {
                text: "rm -rf ./data".into(),
                press_enter: false,
            },
            None
        ));
        assert!(!is_high_risk_action(
            &AgentAction::ClickElement { id: 2 },
            Some("Save Draft")
        ));
    }

    #[test]
    fn flags_all_risky_keywords_case_insensitively() {
        let risky_labels = [
            "DELETE account",
            "Remove member",
            "FORMAT drive C:",
            "Uninstall App",
            "Pay Now",
            "Complete Purchase",
            "Proceed to Checkout",
            "Send Email",
            "Wire Transfer",
        ];
        for label in risky_labels {
            assert!(
                is_high_risk_action(&AgentAction::ClickXy { x: 10, y: 10 }, Some(label)),
                "expected label '{label}' to be flagged high risk"
            );
        }

        let risky_commands = ["DEL /F /Q temp.txt", "Remove-Item -Recurse ./build"];
        for cmd in risky_commands {
            assert!(
                is_high_risk_action(
                    &AgentAction::TypeText {
                        text: cmd.into(),
                        press_enter: true,
                    },
                    None
                ),
                "expected command '{cmd}' to be flagged high risk"
            );
        }
    }

    #[test]
    fn allows_safe_actions_and_missing_labels() {
        assert!(!is_high_risk_action(
            &AgentAction::ClickXy { x: 500, y: 500 },
            None
        ));
        assert!(!is_high_risk_action(
            &AgentAction::Scroll { delta_y: -120 },
            Some("Settings")
        ));
        assert!(!is_high_risk_action(
            &AgentAction::PressKey { key: "tab".into() },
            Some("Cancel")
        ));
        assert!(!is_high_risk_action(
            &AgentAction::TypeText {
                text: "hello world".into(),
                press_enter: false,
            },
            Some("Search box")
        ));
    }

    #[test]
    fn distance_check_uses_euclidean_threshold() {
        assert!(!exceeds_distance((100, 100), (140, 100), 40));
        assert!(exceeds_distance((100, 100), (141, 100), 40));
        assert!(exceeds_distance((0, 0), (30, 30), 40)); // sqrt(1800) ~= 42.4 > 40
        assert!(!exceeds_distance((0, 0), (20, 20), 40)); // sqrt(800) ~= 28.3 <= 40
        assert!(!exceeds_distance((0, 0), (999, 999), 0));
    }

    #[test]
    fn watchdog_abort_lifecycle() {
        let watchdog = SafetyWatchdog::new(500, 40);
        let flag = watchdog.abort_flag();
        assert!(!watchdog.is_aborted());
        assert!(!flag.load(Ordering::SeqCst));
        assert_eq!(watchdog.abort_reason(), None);

        watchdog.trigger_abort("manual_stop");
        assert!(watchdog.is_aborted());
        assert!(flag.load(Ordering::SeqCst));
        assert_eq!(watchdog.abort_reason().as_deref(), Some("manual_stop"));

        watchdog.reset_abort();
        assert!(!watchdog.is_aborted());
        assert!(!flag.load(Ordering::SeqCst));
        assert_eq!(watchdog.abort_reason(), None);
    }

    #[test]
    fn double_esc_resets_instead_of_firing_if_clock_goes_backwards() {
        let mut detector = DoubleEscDetector::new(500);
        assert!(!detector.register_esc(2000));
        assert!(!detector.register_esc(1500));
        assert!(detector.register_esc(1900));
    }

    #[test]
    fn mouse_takeover_detector_tracks_anchor_and_resets_when_inactive() {
        let mut detector = MouseTakeoverDetector::new(40);
        assert!(!detector.on_physical_event((100, 100), false, false));
        assert!(!detector.on_physical_event((500, 500), false, false));
        // First physical move while active sets anchor
        assert!(!detector.on_physical_event((100, 100), true, false));
        // Sub-threshold jitter does not fire
        assert!(!detector.on_physical_event((120, 120), true, false));
        // Exceeding distance fires and clears anchor
        assert!(detector.on_physical_event((150, 100), true, false));
        assert!(!detector.on_physical_event((150, 100), true, false));
        // Becoming inactive clears anchor
        assert!(!detector.on_physical_event((400, 400), false, false));
        assert!(!detector.on_physical_event((400, 400), true, false));
    }

    #[test]
    fn high_risk_word_boundaries_avoid_false_positives_and_catch_shift_delete() {
        for safe_label in ["Information", "System Information", "Sort ascending", "Descending"] {
            assert!(
                !is_high_risk_action(&AgentAction::ClickXy { x: 1, y: 1 }, Some(safe_label)),
                "did not expect '{safe_label}' to be flagged high risk"
            );
        }
        assert!(is_high_risk_action(
            &AgentAction::ClickXy { x: 1, y: 1 },
            Some("Empty Recycle Bin")
        ));
        assert!(is_high_risk_action(
            &AgentAction::Hotkey {
                keys: vec!["shift".into(), "delete".into()],
            },
            None
        ));
        assert!(is_high_risk_action(
            &AgentAction::TypeText {
                text: "git push --force origin main".into(),
                press_enter: true,
            },
            None
        ));
        assert!(is_high_risk_action(
            &AgentAction::TypeText {
                text: "DROP TABLE users;".into(),
                press_enter: true,
            },
            None
        ));
    }
}
