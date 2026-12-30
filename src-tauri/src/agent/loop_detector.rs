use crate::agent::{AgentAction, ObservedScreen};
use std::collections::{BTreeSet, VecDeque};

const DEFAULT_HISTORY_CAP: usize = 12;
const REPEAT_THRESHOLD: usize = 3;
const STALL_NO_CHANGE_THRESHOLD: usize = 6;
const STALLED_CLICK_LIMIT: usize = 6;
const SETTINGS_STEP_LIMIT: usize = 8;

#[derive(Clone, Debug)]
struct Page {
    title: String,
    controls: BTreeSet<(String, String)>,
}

impl Page {
    fn from_screen(screen: &ObservedScreen) -> Self {
        // Ignore badges, focus, hover geometry and the taskbar clock.
        let controls = screen.elements.iter()
            .filter(|e| e.bounds[1] < 930 && !e.name.is_empty())
            .map(|e| (e.role.clone(), e.name.clone()))
            .collect();
        Self { title: screen.foreground_title.clone(), controls }
    }

    fn resembles(&self, other: &Self) -> bool {
        let size = self.controls.len().max(other.controls.len());
        self.title == other.title
            && self.controls.symmetric_difference(&other.controls).count() <= size / 4
    }
}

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
    pages: VecDeque<Page>,
    stalled_clicks: usize,
    stalled_settings_steps: usize,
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
            pages: VecDeque::new(),
            stalled_clicks: 0,
            stalled_settings_steps: 0,
            history: VecDeque::with_capacity(cap.max(REPEAT_THRESHOLD)),
            cap: cap.max(REPEAT_THRESHOLD),
        }
    }

    pub fn reset(&mut self) {
        self.history.clear();
        self.pages.clear();
        self.stalled_settings_steps = 0;
        self.stalled_clicks = 0;
    }

    pub fn len(&self) -> usize {
        self.history.len()
    }

    pub fn is_empty(&self) -> bool {
        self.history.is_empty()
    }

    pub(super) fn stall_reason(&self) -> Option<&'static str> {
        if self.stalled_clicks >= STALLED_CLICK_LIMIT {
            Some("Stopped after six clicks without confirmed progress. Open the target section or specify the control to use.")
        } else if self.stalled_settings_steps >= SETTINGS_STEP_LIMIT {
            Some("Stopped after eight steps without locating a new Settings target. Specify the page or control to use.")
        } else {
            None
        }
    }

    pub(super) fn observe_transition(
        &mut self,
        action: &AgentAction,
        goal: &str,
        before: &ObservedScreen,
        after: &ObservedScreen,
    ) -> Option<String> {
        if self.pages.is_empty() {
            self.pages.push_back(Page::from_screen(before));
        }
        let page = Page::from_screen(after);
        let new_page = !self.pages.iter().any(|old| old.resembles(&page));
        // Navigating to unrelated Settings panes can replace every control.
        // Only credit a previously unseen target label for Settings navigation.
        let settings = crate::uia::is_settings_goal(goal);
        let progress = if settings {
            after.elements.iter().any(|el| {
                el.bounds[1] < 930 && crate::uia::priority(el, goal) == 0
                    && self.pages.iter().all(|old| !old.controls.iter().any(|(_, name)| name == &el.name))
            })
        } else {
            new_page
        };
        if new_page || progress {
            if self.pages.len() >= self.cap {
                self.pages.pop_front();
            }
            self.pages.push_back(page);
        }
        if settings && !progress {
            self.stalled_settings_steps += 1;
        }
        if progress {
            self.stalled_settings_steps = 0;
            self.stalled_clicks = 0;
        } else if matches!(action, AgentAction::ClickElement { .. } | AgentAction::ClickXy { .. }
            | AgentAction::DoubleClickXy { .. } | AgentAction::RightClickXy { .. }) {
            self.stalled_clicks += 1;
        }
        let hint = self.record_and_check(action, after.changed || new_page);
        if self.stall_reason().is_some() {
            return Some("Navigation limit reached. Return done only if the full goal is visible, otherwise ask_user or fail. No more actions.".into());
        }
        if self.stalled_clicks >= 2 || self.stalled_settings_steps >= 3 {
            let recovery = "No progress toward the target confirmed. Stop guessing clicks. Compare the page heading with the goal. If satisfied return done. Otherwise use Settings search, Ctrl+F where supported, Tab or scroll in the relevant pane. If unsure ask_user or fail.";
            return Some(match hint {
                Some(h) => format!("{h} {recovery}"),
                None => recovery.into(),
            });
        }
        hint
    }

    pub fn would_repeat_without_progress(&self, action: &AgentAction) -> bool {
        // Stop thrashing across random coordinates/elements after six consecutive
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
    fn settings_progress_requires_new_relevant_controls() {
        let mut detector = LoopDetector::new();
        let goal = "open refresh rate in settings";
        let screen = |id: u32, label: &str| ObservedScreen {
            width: 1920, height: 1080, jpeg_base64: String::new(),
            foreground_title: "Settings".into(), changed: true,
            elements: vec![crate::uia::UiElement {
                id, name: label.into(), role: "hyperlink".into(), value: None,
                bounds: [10, 10, 200, 50],
            }],
        };
        let mut before = screen(1, "Home");
        for (i, label) in ["Sound", "Bluetooth", "Apps", "Sound", "Network"].iter().enumerate() {
            let after = screen(i as u32 + 2, label);
            detector.observe_transition(&AgentAction::ClickElement { id: before.elements[0].id },
                goal, &before, &after);
            before = after;
        }
        assert_eq!(detector.stalled_clicks, 5);
        let target = screen(8, "Advanced display");
        detector.observe_transition(&AgentAction::Scroll { delta_y: -360 }, goal, &before, &target);
        assert_eq!(detector.stalled_clicks, 0);
        let renumbered = screen(12, "Advanced display");
        detector.observe_transition(&AgentAction::ClickElement { id: 8 }, goal, &target, &renumbered);
        assert_eq!(detector.stalled_clicks, 1);
        assert!(detector.stall_reason().is_none());
        for i in 1..SETTINGS_STEP_LIMIT {
            detector.observe_transition(&AgentAction::Wait { ms: i as u64 * 100 },
                goal, &renumbered, &renumbered);
        }
        assert!(detector.stall_reason().unwrap().contains("eight steps"));
        detector.reset();
        assert!(detector.stall_reason().is_none());
    }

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
