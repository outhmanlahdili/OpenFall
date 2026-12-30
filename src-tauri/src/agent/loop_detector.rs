use crate::agent::AgentAction;
use std::collections::VecDeque;

const DEFAULT_HISTORY_CAP: usize = 12;
const REPEAT_THRESHOLD: usize = 3;
const STALL_NO_CHANGE_THRESHOLD: usize = 6;
const XY_BUCKET_SIZE: u32 = 25;

/// Quantizes `click_xy` / `double_click_xy` / `right_click_xy` to a 25-unit grid
/// so jittery clicks around the same dead target are detected as repeats.
fn action_bucket_signature(action: &AgentAction) -> String {
    match action {
        AgentAction::ClickXy { x, y } => {
            format!("click_xy:{},{}", x / XY_BUCKET_SIZE, y / XY_BUCKET_SIZE)
        }
        AgentAction::DoubleClickXy { x, y } => {
            format!("double_click_xy:{},{}", x / XY_BUCKET_SIZE, y / XY_BUCKET_SIZE)
        }
        AgentAction::RightClickXy { x, y } => {
            format!("right_click_xy:{},{}", x / XY_BUCKET_SIZE, y / XY_BUCKET_SIZE)
        }
        _ => action.signature(),
    }
}

/// Tracks a rolling history of `(action_signature, screen_changed)` pairs and
/// emits corrective hints when the agent appears stuck in a loop.
#[derive(Debug, Clone)]
pub struct LoopDetector {
    history: VecDeque<(String, bool)>,
    cap: usize,
}

impl Default for LoopDetector {
    fn default() -> Self {
        Self::new()
    }
}

impl LoopDetector {
    pub fn new() -> Self {
        Self::with_capacity(DEFAULT_HISTORY_CAP)
    }

    pub fn with_capacity(cap: usize) -> Self {
        Self {
            history: VecDeque::with_capacity(cap.max(REPEAT_THRESHOLD)),
            cap: cap.max(REPEAT_THRESHOLD),
        }
    }

    pub fn reset(&mut self) {
        self.history.clear();
    }

    pub fn len(&self) -> usize {
        self.history.len()
    }

    pub fn is_empty(&self) -> bool {
        self.history.is_empty()
    }

    pub fn would_repeat_without_progress(&self, action: &AgentAction) -> bool {
        // Stop thrashing across random coordinates/elements after 5 consecutive
        // non-wait actions produce zero visible screen change.
        if !matches!(action, AgentAction::Wait { .. }) {
            let mut unchanged_non_waits = 0usize;
            for (sig, changed) in self.history.iter().rev() {
                if *changed {
                    break;
                }
                if !sig.starts_with("wait:") {
                    unchanged_non_waits += 1;
                    if unchanged_non_waits >= STALL_NO_CHANGE_THRESHOLD {
                        return true;
                    }
                }
            }
        }
        let signature = action_bucket_signature(action);
        // Catch unchanged A-A-A and A-B-A-B-A-B cycles before repeating them.
        [1, 2].into_iter().any(|period| {
            let Some(start) = self.history.len().checked_sub(period * REPEAT_THRESHOLD) else {
                return false;
            };
            self.history[start].0 == signature
                && self.history.iter().skip(start).enumerate().all(|(i, (sig, changed))| {
                    !changed && sig == &self.history[start + i % period].0
                })
        })
    }

    pub fn record_and_check(&mut self, action: &AgentAction, screen_changed: bool) -> Option<String> {
        let sig = action_bucket_signature(action);
        if self.history.len() >= self.cap {
            self.history.pop_front();
        }
        self.history.push_back((sig, screen_changed));

        if self.history.len() < REPEAT_THRESHOLD {
            return None;
        }

        let recent: Vec<&(String, bool)> = self.history.iter().rev().take(REPEAT_THRESHOLD).collect();
        let repeated_action = recent.iter().all(|(s, _)| s == &recent[0].0);
        let no_screen_change = recent.iter().all(|(_, changed)| !*changed);

        match (repeated_action, no_screen_change) {
            (true, true) => Some(format!(
                "You repeated '{}' {} times in a row and the screen did not change. If the goal is satisfied, emit done now. Otherwise choose a verified alternative or ask_user/fail.",
                recent[0].0, REPEAT_THRESHOLD
            )),
            (true, false) => Some(format!(
                "You repeated the exact same action '{}' {} times consecutively. Choose a different strategy or check whether the goal is already complete.",
                recent[0].0, REPEAT_THRESHOLD
            )),
            (false, true) => Some(format!(
                "The screen did not visibly change after the last {} actions. Verify window focus, try clicking a different UI element or using a keyboard shortcut, wait if content is loading, or emit ask_user/fail.",
                REPEAT_THRESHOLD
            )),
            (false, false) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stops_alternating_cycles_only_without_progress() {
        let mut detector = LoopDetector::new();
        let a = AgentAction::ClickElement { id: 1 };
        let b = AgentAction::Wait { ms: 250 };
        for _ in 0..3 {
            detector.record_and_check(&a, false);
            detector.record_and_check(&b, false);
        }
        assert!(detector.would_repeat_without_progress(&a));
        assert!(!detector.would_repeat_without_progress(&b));
        detector.record_and_check(&a, true);
        assert!(!detector.would_repeat_without_progress(&b));
    }

    #[test]
    fn detects_three_identical_actions() {
        let mut detector = LoopDetector::new();
        let action = AgentAction::ClickElement { id: 5 };

        assert!(detector.record_and_check(&action, true).is_none());
        assert!(detector.record_and_check(&action, true).is_none());
        let hint = detector
            .record_and_check(&action, true)
            .expect("third identical action should trigger hint");
        assert!(hint.contains("click_element:5"));
    }

    #[test]
    fn detects_three_unchanged_frames_with_different_actions() {
        let mut detector = LoopDetector::new();

        assert!(detector
            .record_and_check(&AgentAction::ClickXy { x: 100, y: 100 }, false)
            .is_none());
        assert!(detector
            .record_and_check(&AgentAction::ClickXy { x: 200, y: 200 }, false)
            .is_none());
        let hint = detector
            .record_and_check(&AgentAction::PressKey { key: "enter".into() }, false)
            .expect("three unchanged frames should trigger hint");
        assert!(hint.contains("did not visibly change"));
    }

    #[test]
    fn caps_history_at_twelve() {
        let mut detector = LoopDetector::new();
        for i in 0..20 {
            let _ = detector.record_and_check(&AgentAction::ClickElement { id: i }, true);
        }
        assert_eq!(detector.len(), 12);
    }

    #[test]
    fn stops_nearby_coordinate_clicks_without_progress() {
        let mut detector = LoopDetector::new();
        detector.record_and_check(&AgentAction::ClickXy { x: 402, y: 301 }, false);
        detector.record_and_check(&AgentAction::ClickXy { x: 408, y: 305 }, false);
        detector.record_and_check(&AgentAction::ClickXy { x: 405, y: 309 }, false);
        assert!(detector.would_repeat_without_progress(&AgentAction::ClickXy { x: 412, y: 315 }));
    }

    #[test]
    fn stops_after_six_consecutive_unchanged_actions() {
        let mut detector = LoopDetector::new();
        for i in 1..=6 {
            detector.record_and_check(&AgentAction::ClickElement { id: i }, false);
        }
        assert!(detector.would_repeat_without_progress(&AgentAction::ClickElement { id: 99 }));
        detector.record_and_check(&AgentAction::ClickElement { id: 7 }, true);
        assert!(!detector.would_repeat_without_progress(&AgentAction::ClickElement { id: 99 }));
    }

    #[test]
    fn resets_cleanly() {
        let mut detector = LoopDetector::new();
        let action = AgentAction::Wait { ms: 250 };
        let _ = detector.record_and_check(&action, false);
        let _ = detector.record_and_check(&action, false);
        detector.reset();
        assert!(detector.is_empty());
        assert!(detector.record_and_check(&action, false).is_none());
    }
}
