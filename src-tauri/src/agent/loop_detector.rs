use crate::agent::{AgentAction, ObservedScreen};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

const DEFAULT_HISTORY_CAP: usize = 12;
const VISITED_PAGES_CAP: usize = 24;
const REPEAT_THRESHOLD: usize = 3;
const STALL_NO_CHANGE_THRESHOLD: usize = 6;
const STALLED_CLICK_LIMIT: usize = 6;
const SETTINGS_STEP_LIMIT: usize = 8;
const UNRELATED_NAV_WARN: usize = 3;
const UNRELATED_NAV_LIMIT: usize = 6;
const REVISITED_NAV_WARN: usize = 2;
const DEAD_ACTION_THRESHOLD: usize = 2;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Page {
    title: String,
    controls: BTreeSet<(String, String, String)>,
}

impl Page {
    fn from_screen(screen: &ObservedScreen) -> Self {
        // Ignore badges, focus, hover geometry, and the taskbar clock.
        // Preserve `value` for edit/combo_box controls so typing counts as progress.
        let controls = screen
            .elements
            .iter()
            .filter(|e| e.bounds[1] < 930 && (!e.name.is_empty() || matches!(e.role.as_str(), "edit" | "combo_box")))
            .map(|e| {
                let value = if matches!(e.role.as_str(), "edit" | "combo_box" | "checkbox" | "radio_button" | "slider") {
                    e.value.clone().unwrap_or_default()
                } else {
                    String::new()
                };
                (e.role.clone(), e.name.clone(), value)
            })
            .collect();
        Self {
            title: screen.foreground_title.clone(),
            controls,
        }
    }

    fn resembles(&self, other: &Self) -> bool {
        let size = self.controls.len().max(other.controls.len());
        self.title == other.title
            && self.controls.symmetric_difference(&other.controls).count() <= size / 4
    }

    fn significant_nav_from(&self, other: &Self) -> bool {
        if self.title != other.title {
            return true;
        }
        let max_len = self.controls.len().max(other.controls.len());
        let diff = self.controls.symmetric_difference(&other.controls).count();
        diff >= 3 && diff * 100 > max_len * 35
    }
}

const XY_BUCKET_SIZE: u32 = 25;

/// Quantizes `click_xy` / `double_click_xy` / `right_click_xy` to a 25-unit grid
/// so jittery clicks around the same dead target are detected as repeats, and
/// buckets `wait` so varying durations cannot stall forever on unchanged screens.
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
        AgentAction::Wait { .. } => "wait".to_string(),
        _ => action.signature(),
    }
}

fn canonical_app_launch_key(name: &str) -> String {
    match crate::input::resolve_app_target(name) {
        Ok((program, args)) if args.is_empty() => format!("app:{}", program.to_ascii_lowercase()),
        Ok((program, args)) => {
            format!("app:{}:{}", program.to_ascii_lowercase(), args.join("|").to_ascii_lowercase())
        }
        Err(_) => format!("app:{}", name.trim().to_ascii_lowercase()),
    }
}

fn contains_word_ci(haystack: &str, needle: &str) -> bool {
    let needle = needle.trim();
    if needle.is_empty() {
        return false;
    }
    if needle.contains(|c: char| !c.is_alphanumeric()) {
        return haystack.to_ascii_lowercase().contains(&needle.to_ascii_lowercase());
    }
    haystack
        .split(|c: char| !c.is_alphanumeric())
        .any(|tok| tok.eq_ignore_ascii_case(needle))
}

/// Tracks a rolling history of `(action_signature, screen_changed)` pairs and
/// emits corrective hints when the agent appears stuck in a loop.
#[derive(Debug, Clone)]
pub struct LoopDetector {
    history: VecDeque<(String, bool)>,
    cap: usize,
    pages: VecDeque<Page>,
    visited_pages: VecDeque<Page>,
    stalled_clicks: usize,
    stalled_xy_clicks: usize,
    stalled_settings_steps: usize,
    unrelated_navs: usize,
    revisited_navs: usize,
    launched_targets: Vec<(String, u32)>,
    submitted_texts: BTreeSet<(String, Option<Vec<i32>>, String)>,
    dead_actions: BTreeMap<String, usize>,
    last_page: Option<Page>,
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
            visited_pages: VecDeque::new(),
            stalled_clicks: 0,
            stalled_xy_clicks: 0,
            stalled_settings_steps: 0,
            unrelated_navs: 0,
            revisited_navs: 0,
            launched_targets: Vec::new(),
            submitted_texts: BTreeSet::new(),
            dead_actions: BTreeMap::new(),
            last_page: None,
            history: VecDeque::with_capacity(cap.max(REPEAT_THRESHOLD)),
            cap: cap.max(REPEAT_THRESHOLD),
        }
    }

    pub fn reset(&mut self) {
        self.history.clear();
        self.pages.clear();
        self.visited_pages.clear();
        self.stalled_settings_steps = 0;
        self.stalled_clicks = 0;
        self.stalled_xy_clicks = 0;
        self.unrelated_navs = 0;
        self.revisited_navs = 0;
        self.launched_targets.clear();
        self.submitted_texts.clear();
        self.dead_actions.clear();
        self.last_page = None;
    }

    pub fn len(&self) -> usize {
        self.history.len()
    }

    pub fn is_empty(&self) -> bool {
        self.history.is_empty()
    }

    pub fn should_block_blind_xy(&self, action: &AgentAction) -> bool {
        matches!(
            action,
            AgentAction::ClickXy { .. }
                | AgentAction::DoubleClickXy { .. }
                | AgentAction::RightClickXy { .. }
        ) && self.stalled_xy_clicks >= 2
            && self.stalled_clicks >= 2
    }

    pub fn would_repeat_launch(&self, action: &AgentAction, foreground_title: &str) -> bool {
        let fg = foreground_title.trim().to_ascii_lowercase();
        match action {
            AgentAction::OpenApp { name } => {
                let key = canonical_app_launch_key(name);
                let count = self
                    .launched_targets
                    .iter()
                    .find(|(k, _)| k == &key)
                    .map_or(0, |(_, c)| *c);
                let target = name.trim().to_ascii_lowercase();
                let target_stem = target.strip_suffix(".exe").unwrap_or(&target);
                count >= 2 || (count >= 1 && contains_word_ci(&fg, target_stem))
            }
            AgentAction::OpenUrl { url } => {
                let key = format!("url:{}", url.trim().to_ascii_lowercase());
                let count = self
                    .launched_targets
                    .iter()
                    .find(|(k, _)| k == &key)
                    .map_or(0, |(_, c)| *c);
                count >= 2 || self.history.back().is_some_and(|(last, _)| last == &action.signature())
            }
            _ => false,
        }
    }

    pub fn would_duplicate_submission(&self, action: &AgentAction, foreground_title: &str) -> bool {
        self.would_duplicate_submission_in_field(action, foreground_title, None)
    }

    /// Checks whether `action` would repeat an identical text submission in the
    /// same window and field (`runtime_id`). Distinct non-empty `runtime_id`s in
    /// the same window are tracked independently so filling a second input field
    /// is never falsely blocked.
    pub fn would_duplicate_submission_in_field(
        &self,
        action: &AgentAction,
        foreground_title: &str,
        runtime_id: Option<&[i32]>,
    ) -> bool {
        match action {
            AgentAction::TypeText { text, .. } => {
                let normalized = text.trim();
                if normalized.is_empty() {
                    return false;
                }
                let rid = runtime_id
                    .filter(|r| !r.is_empty())
                    .map(|r| r.to_vec());
                let key = (
                    foreground_title.trim().to_ascii_lowercase(),
                    rid,
                    normalized.to_string(),
                );
                self.submitted_texts.contains(&key)
            }
            _ => false,
        }
    }

    /// Returns `true` after an action signature fails to produce progress on
    /// `DEAD_ACTION_THRESHOLD` (2) consecutive attempts on the current view.
    pub fn is_dead_action(&self, action: &AgentAction) -> bool {
        if matches!(action, AgentAction::Wait { .. }) {
            return false;
        }
        let sig = action_bucket_signature(action);
        self.dead_actions
            .get(&sig)
            .is_some_and(|&count| count >= DEAD_ACTION_THRESHOLD)
    }

    /// Returns a tailored recovery hint explaining why an action is blocked as dead.
    pub fn why_text(&self, action: &AgentAction) -> Option<String> {
        let sig = action_bucket_signature(action);
        let count = self.dead_actions.get(&sig).copied().unwrap_or(0);
        if count < DEAD_ACTION_THRESHOLD {
            return None;
        }
        let label = if matches!(action, AgentAction::TypeText { .. }) {
            action.label().to_string()
        } else {
            sig
        };
        let advice = match action {
            AgentAction::ClickElement { .. } => {
                "That element did not respond twice. Try a different control, scroll it into view, use keyboard navigation (Tab/Enter), or verify focus."
            }
            AgentAction::ClickXy { .. }
            | AgentAction::DoubleClickXy { .. }
            | AgentAction::RightClickXy { .. } => {
                "That coordinate region produced no progress twice. Use a numbered UI element ID, direct navigation (open_app/open_url), or ask_user/fail."
            }
            AgentAction::TypeText { .. } => {
                "Typing produced no confirmed progress twice. Check that the intended field is focused and writable before retrying."
            }
            AgentAction::Scroll { .. } => {
                "Scrolling that direction produced no change twice. You may be at the end of the pane or need to focus the scrollable region first."
            }
            _ => {
                "That action produced no progress twice. Choose a different strategy or call ask_user/fail."
            }
        };
        Some(format!("Action '{label}' marked dead after {count} no-progress attempts. {advice}"))
    }

    pub(super) fn stall_reason(&self) -> Option<&'static str> {
        if self.stalled_clicks >= STALLED_CLICK_LIMIT {
            Some("Stopped after six clicks without confirmed progress. Open the target section or specify the control to use.")
        } else if self.stalled_settings_steps >= SETTINGS_STEP_LIMIT {
            Some("Stopped after eight steps without locating a new Settings target. Specify the page or control to use.")
        } else if self.unrelated_navs >= UNRELATED_NAV_LIMIT {
            Some("Stopped after repeated navigation away from the goal without reaching the target. Specify the page or control to use.")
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
        let before_page = match self.last_page.take() {
            Some(cached) if cached.title == before.foreground_title => cached,
            _ => Page::from_screen(before),
        };
        if self.pages.is_empty() {
            self.pages.push_back(before_page.clone());
            self.visited_pages.push_back(before_page.clone());
        }

        // Record launches and exact text entries scoped by (window, runtime_id, text).
        match action {
            AgentAction::OpenApp { name } => {
                let key = canonical_app_launch_key(name);
                if let Some((_, c)) = self.launched_targets.iter_mut().find(|(k, _)| k == &key) {
                    *c += 1;
                } else {
                    self.launched_targets.push((key, 1));
                }
            }
            AgentAction::OpenUrl { url } => {
                let key = format!("url:{}", url.trim().to_ascii_lowercase());
                if let Some((_, c)) = self.launched_targets.iter_mut().find(|(k, _)| k == &key) {
                    *c += 1;
                } else {
                    self.launched_targets.push((key, 1));
                }
            }
            AgentAction::TypeText { text, .. } if !text.trim().is_empty() => {
                let rid = before
                    .elements
                    .iter()
                    .find(|e| e.focused_text_input)
                    .and_then(|e| e.runtime_id.clone())
                    .filter(|r| !r.is_empty());
                self.submitted_texts.insert((
                    before.foreground_title.trim().to_ascii_lowercase(),
                    rid,
                    text.trim().to_string(),
                ));
            }
            _ => {}
        }

        let page = Page::from_screen(after);
        if !self.visited_pages.iter().any(|old| old.resembles(&before_page)) {
            if self.visited_pages.len() >= VISITED_PAGES_CAP {
                self.visited_pages.pop_front();
            }
            self.visited_pages.push_back(before_page.clone());
        }
        let same_as_before = before_page.resembles(&page);
        let revisited = !same_as_before && self.visited_pages.iter().any(|old| old.resembles(&page));
        let new_page = !self.pages.iter().any(|old| old.resembles(&page));

        let settings = crate::uia::is_settings_goal(goal);
        let new_goal_control = after.elements.iter().any(|el| {
            el.bounds[1] < 930
                && crate::uia::priority(el, goal) == 0
                && self
                    .pages
                    .iter()
                    .all(|old| !old.controls.iter().any(|(_, name, _)| name == &el.name))
        });
        let title_matches_goal = {
            let title_lower = after.foreground_title.to_ascii_lowercase();
            let before_title_lower = before.foreground_title.to_ascii_lowercase();
            let goal_lower = goal.to_ascii_lowercase();
            title_lower != before_title_lower
                && goal_lower.split(|c: char| !c.is_alphanumeric()).any(|word| {
                    word.len() >= 3
                        && !matches!(
                            word,
                            "the" | "open" | "and" | "settings" | "windows" | "find" | "show" | "for"
                        )
                        && contains_word_ci(&title_lower, word)
                })
        };
        let typed_progress = matches!(action, AgentAction::TypeText { .. }) && (after.changed || !same_as_before);

        let gained_focus = after.gained_text_focus(before);
        let progress = if settings {
            new_goal_control || title_matches_goal || typed_progress
        } else {
            gained_focus
                || title_matches_goal
                || new_goal_control
                || typed_progress
                || (matches!(
                    action,
                    AgentAction::Drag { .. }
                        | AgentAction::PressKey { .. }
                        | AgentAction::OpenApp { .. }
                        | AgentAction::OpenUrl { .. }
                        | AgentAction::Hotkey { .. }
                        | AgentAction::Scroll { .. }
                ) && (after.changed || !same_as_before))
                || (new_page && page.significant_nav_from(&before_page))
        };

        if new_page || progress {
            if self.pages.len() >= self.cap {
                self.pages.pop_front();
            }
            self.pages.push_back(page.clone());
        }
        if !same_as_before && !revisited {
            if self.visited_pages.len() >= VISITED_PAGES_CAP {
                self.visited_pages.pop_front();
            }
            self.visited_pages.push_back(page.clone());
        }
        self.last_page = Some(page);

        let sig = action_bucket_signature(action);
        if progress {
            self.dead_actions.clear();
        } else if !matches!(action, AgentAction::Wait { .. }) {
            *self.dead_actions.entry(sig).or_insert(0) += 1;
        }

        if settings && !progress {
            self.stalled_settings_steps += 1;
        }
        if revisited {
            self.revisited_navs += 1;
        } else if progress {
            self.revisited_navs = 0;
        }

        let is_click = matches!(
            action,
            AgentAction::ClickElement { .. }
                | AgentAction::ClickXy { .. }
                | AgentAction::DoubleClickXy { .. }
                | AgentAction::RightClickXy { .. }
        );
        let is_xy = matches!(
            action,
            AgentAction::ClickXy { .. }
                | AgentAction::DoubleClickXy { .. }
                | AgentAction::RightClickXy { .. }
        );

        if progress {
            self.stalled_settings_steps = 0;
            self.stalled_clicks = 0;
            self.stalled_xy_clicks = 0;
            self.unrelated_navs = 0;
        } else {
            if is_click {
                self.stalled_clicks += 1;
            }
            if is_xy {
                self.stalled_xy_clicks += 1;
            }
            if !matches!(
                action,
                AgentAction::Wait { .. }
                    | AgentAction::Drag { .. }
                    | AgentAction::TypeText { .. }
                    | AgentAction::PressKey { .. }
            ) && (!same_as_before || revisited)
            {
                self.unrelated_navs += 1;
            }
        }

        let hint = self.record_and_check(action, after.changed || new_page || gained_focus);
        if self.stall_reason().is_some() {
            return Some("Navigation limit reached. Return done only if the full goal is visible, otherwise ask_user or fail. No more actions.".into());
        }
        let click_warn = if settings || !after.changed || is_xy {
            self.stalled_clicks >= 2
        } else {
            self.stalled_clicks >= 3
        };
        let why = self.why_text(action);
        if self.revisited_navs >= REVISITED_NAV_WARN
            || self.unrelated_navs >= UNRELATED_NAV_WARN
            || click_warn
            || self.stalled_settings_steps >= 3
        {
            let recovery = if self.revisited_navs >= REVISITED_NAV_WARN {
                "You returned to a previously visited page without progress. Stop looping between pages — use direct navigation (open_url/open_app), verified search, or ask_user/fail."
            } else {
                "No progress toward the target confirmed. Stop guessing clicks. Compare the page heading with the goal. If satisfied return done. Otherwise use Settings search, Ctrl+F where supported, Tab or scroll in the relevant pane. If unsure ask_user or fail."
            };
            let mut combined = match hint {
                Some(h) => format!("{h} {recovery}"),
                None => recovery.into(),
            };
            if let Some(why) = why {
                combined.push(' ');
                combined.push_str(&why);
            }
            return Some(combined);
        }
        if let Some(why) = why {
            return Some(match hint {
                Some(h) => format!("{h} {why}"),
                None => why,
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
                if !sig.starts_with("wait") {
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

        // Retain useful numeric target IDs but never echo draft text.
        let hint_label = if matches!(action, AgentAction::TypeText { .. }) {
            action.label()
        } else {
            recent[0].0.as_str()
        };
        match (repeated_action, no_screen_change) {
            (true, true) => Some(format!(
                "You repeated '{}' {} times in a row and the screen did not change. If the goal is satisfied, emit done now. Otherwise choose a verified alternative or ask_user/fail.",
                hint_label, REPEAT_THRESHOLD
            )),
            (true, false) => Some(format!(
                "You repeated the exact same action '{}' {} times consecutively. Choose a different strategy or check whether the goal is already complete.",
                hint_label, REPEAT_THRESHOLD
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
    fn repeated_typing_hints_never_echo_the_typed_value() {
        let mut detector = LoopDetector::new();
        let action = AgentAction::TypeText { text: "private draft".into(), press_enter: false };
        for _ in 1..REPEAT_THRESHOLD { detector.record_and_check(&action, false); }
        let hint = detector.record_and_check(&action, false).unwrap();
        assert!(hint.contains("type_text"));
        assert!(!hint.contains("private draft"));
    }

    #[test]
    fn settings_progress_requires_new_relevant_controls() {
        let mut detector = LoopDetector::new();
        let goal = "open refresh rate in settings";
        let screen = |id: u32, label: &str| ObservedScreen {
            width: 1920, height: 1080, jpeg_base64: String::new(),
            foreground_title: "Settings".into(), changed: true,
            elements: vec![crate::uia::UiElement {
                focused_text_input: false,
                id, name: label.into(), role: "hyperlink".into(), value: None,
                bounds: [10, 10, 200, 50],
                ..Default::default()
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
        let target = screen(8, "Refresh rate");
        detector.observe_transition(&AgentAction::Scroll { delta_y: -360 }, goal, &before, &target);
        assert_eq!(detector.stalled_clicks, 0);
        let renumbered = screen(12, "Refresh rate");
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

    #[test]
    fn detects_revisited_pages_and_blocks_duplicate_launch_and_submission() {
        let mut detector = LoopDetector::new();
        let make_screen = |title: &str, name: &str| ObservedScreen {
            width: 1920,
            height: 1080,
            jpeg_base64: String::new(),
            changed: true,
            foreground_title: title.into(),
            elements: vec![crate::uia::UiElement {
                focused_text_input: false,
                id: 1,
                role: "button".into(),
                name: name.into(),
                value: None,
                bounds: [200, 100, 400, 150],
                ..Default::default()
            }],
        };

        let a = make_screen("App A", "Alpha");
        let link = AgentAction::OpenUrl { url: "https://example.com/search?q=one".into() };
        detector.observe_transition(&link, "search", &a, &a);
        assert!(detector.would_repeat_launch(&link, "Documents"));
        assert!(!detector.would_repeat_launch(&AgentAction::OpenUrl {
            url: "https://example.com/search?q=two".into(),
        }, "Documents"));
        let open_notepad = AgentAction::OpenApp { name: "notepad".into() };
        detector.observe_transition(&open_notepad, "open notepad and type hello", &a, &make_screen("Untitled - Notepad", "Editor"));
        assert!(detector.would_repeat_launch(&open_notepad, "Untitled - Notepad"));

        let type_hello = AgentAction::TypeText { text: "hello world".into(), press_enter: false };
        let notepad = make_screen("Untitled - Notepad", "Editor");
        detector.observe_transition(&type_hello, "open notepad and type hello", &notepad, &notepad);
        assert!(detector.would_duplicate_submission(&type_hello, "Untitled - Notepad"));
        assert!(!detector.would_duplicate_submission(&type_hello, "Other App"));

        // Oscillating between already-visited Settings pages triggers revisited warning
        let s1 = make_screen("Settings", "Sound");
        let s2 = make_screen("Settings", "Network");
        let s3 = make_screen("Settings", "Privacy");
        let click = AgentAction::ClickElement { id: 1 };
        detector.observe_transition(&click, "open bluetooth in settings", &s1, &s2);
        detector.observe_transition(&click, "open bluetooth in settings", &s2, &s1);
        detector.observe_transition(&click, "open bluetooth in settings", &s1, &s3);
        let hint = detector.observe_transition(&click, "open bluetooth in settings", &s3, &s1);
        assert!(hint.as_deref().unwrap_or("").contains("previously visited"));
    }

    #[test]
    fn focusing_a_chat_composer_counts_once_even_without_pixel_changes() {
        let mut detector = LoopDetector::new();
        let mut chat = ObservedScreen {
            width: 2560,
            height: 1530,
            jpeg_base64: String::new(),
            changed: false,
            foreground_title: "Antigravity".into(),
            elements: vec![crate::uia::UiElement {
                focused_text_input: false,
                id: 1,
                role: "combo_box".into(),
                name: "Message input".into(),
                value: None,
                bounds: [350, 893, 795, 933],
                ..Default::default()
            }],
        };
        let before = chat.clone();
        chat.elements[0].focused_text_input = true;
        let click = AgentAction::ClickElement { id: 1 };
        detector.observe_transition(&click, "draft a greeting", &before, &chat);
        assert_eq!(detector.stalled_clicks, 0);
        detector.observe_transition(&click, "draft a greeting", &chat, &chat);
        assert_eq!(detector.stalled_clicks, 1);
    }

    #[test]
    fn blocks_blind_xy_guesses_after_two_stalled_coordinate_clicks() {
        let mut detector = LoopDetector::new();
        let screen = ObservedScreen {
            width: 1920,
            height: 1080,
            jpeg_base64: String::new(),
            changed: false,
            foreground_title: "Settings".into(),
            elements: vec![crate::uia::UiElement {
                focused_text_input: false,
                id: 1,
                role: "button".into(),
                name: "Sound".into(),
                value: None,
                bounds: [200, 100, 400, 150],
                ..Default::default()
            }],
        };
        let xy1 = AgentAction::ClickXy { x: 100, y: 100 };
        let xy2 = AgentAction::ClickXy { x: 500, y: 500 };
        assert!(!detector.should_block_blind_xy(&xy1));
        detector.observe_transition(&xy1, "open bluetooth in settings", &screen, &screen);
        assert!(!detector.should_block_blind_xy(&xy2));
        detector.observe_transition(&xy2, "open bluetooth in settings", &screen, &screen);
        assert!(detector.should_block_blind_xy(&AgentAction::ClickXy { x: 800, y: 300 }));
        assert!(!detector.should_block_blind_xy(&AgentAction::Scroll { delta_y: -360 }));
    }

    #[test]
    fn stops_unrelated_navigation_outside_settings() {
        let mut detector = LoopDetector::new();
        let mut current = ObservedScreen {
            width: 1920,
            height: 1080,
            jpeg_base64: String::new(),
            changed: true,
            foreground_title: "Explorer".into(),
            elements: vec![crate::uia::UiElement {
                focused_text_input: false,
                id: 1,
                role: "list_item".into(),
                name: "Home".into(),
                value: None,
                bounds: [200, 100, 400, 150],
                ..Default::default()
            }],
        };
        let goal = "open bluetooth in settings";
        for label in ["Music", "Pictures", "Videos", "Music", "Pictures", "Videos"] {
            let next = ObservedScreen {
                foreground_title: "Explorer".into(),
                elements: vec![crate::uia::UiElement {
                    focused_text_input: false,
                    id: 1,
                    role: "list_item".into(),
                    name: label.into(),
                    value: None,
                    bounds: [200, 100, 400, 150],
                    ..Default::default()
                }],
                ..current.clone()
            };
            detector.observe_transition(&AgentAction::ClickElement { id: 1 }, goal, &current, &next);
            current = next;
        }
        assert!(detector.stall_reason().is_some());
    }

    #[test]
    fn browser_minor_click_churn_does_not_reset_stalled_clicks() {
        let mut detector = LoopDetector::new();
        let make_browser = |extra: Option<&str>| {
            let mut elements = Vec::new();
            for i in 1..=8 {
                elements.push(crate::uia::UiElement {
                    focused_text_input: false,
                    id: i,
                    role: "button".into(),
                    name: format!("Tab {i}"),
                    value: None,
                    bounds: [i * 80, 10, i * 80 + 60, 40],
                    ..Default::default()
                });
            }
            if let Some(name) = extra {
                elements.push(crate::uia::UiElement {
                    focused_text_input: false,
                    id: 9,
                    role: "menu_item".into(),
                    name: name.into(),
                    value: None,
                    bounds: [400, 100, 520, 140],
                    ..Default::default()
                });
            }
            ObservedScreen {
                width: 1920,
                height: 1080,
                jpeg_base64: String::new(),
                changed: true,
                foreground_title: "New Tab - Google Chrome".into(),
                elements,
            }
        };
        let click = AgentAction::ClickElement { id: 1 };
        let b0 = make_browser(None);
        let b1 = make_browser(Some("Hover tooltip A"));
        let b2 = make_browser(Some("Hover tooltip B"));
        detector.observe_transition(&click, "ask gemini which year it is", &b0, &b1);
        assert_eq!(detector.stalled_clicks, 1);
        detector.observe_transition(&click, "ask gemini which year it is", &b1, &b2);
        assert_eq!(detector.stalled_clicks, 2);

        // Real navigation (title change) resets stalled_clicks
        let mut nav = make_browser(None);
        nav.foreground_title = "Google Gemini - Google Chrome".into();
        detector.observe_transition(&click, "ask gemini which year it is", &b2, &nav);
        assert_eq!(detector.stalled_clicks, 0);
    }

    #[test]
    fn drag_and_canvas_drawing_credit_progress_without_tripping_nav_limit() {
        let mut detector = LoopDetector::new();
        let make_paint = |title: &str, changed: bool| ObservedScreen {
            width: 2560,
            height: 1600,
            jpeg_base64: String::new(),
            changed,
            foreground_title: title.into(),
            elements: vec![
                crate::uia::UiElement {
                    focused_text_input: false,
                    id: 1,
                    role: "button".into(),
                    name: "Rectangle".into(),
                    value: None,
                    bounds: [500, 140, 520, 165],
                    ..Default::default()
                },
                crate::uia::UiElement {
                    focused_text_input: false,
                    id: 2,
                    role: "button".into(),
                    name: "Triangle".into(),
                    value: None,
                    bounds: [525, 140, 545, 165],
                    ..Default::default()
                },
            ],
        };
        let desktop = make_paint("Desktop", true);
        let paint = make_paint("Untitled - Paint", true);

        detector.observe_transition(
            &AgentAction::OpenApp { name: "paint".into() },
            "open paint and draw a house",
            &desktop,
            &paint,
        );
        assert_eq!(detector.stalled_clicks, 0);

        let steps = [
            AgentAction::ClickElement { id: 1 },
            AgentAction::Drag { from_x: 350, from_y: 450, to_x: 650, to_y: 750 },
            AgentAction::ClickElement { id: 2 },
            AgentAction::Drag { from_x: 320, from_y: 300, to_x: 680, to_y: 460 },
            AgentAction::ClickElement { id: 1 },
            AgentAction::Drag { from_x: 470, from_y: 600, to_x: 530, to_y: 750 },
            AgentAction::Drag { from_x: 380, from_y: 520, to_x: 440, to_y: 580 },
            AgentAction::ClickElement { id: 1 },
            AgentAction::Drag { from_x: 560, from_y: 520, to_x: 620, to_y: 580 },
        ];
        for action in &steps {
            let hint = detector.observe_transition(
                action,
                "open paint and draw a house",
                &paint,
                &paint,
            );
            assert!(
                hint.as_deref().is_none_or(|h| !h.contains("Navigation limit")),
                "unexpected nav limit on {action:?}: {hint:?}"
            );
            assert!(detector.stall_reason().is_none());
        }
        assert_eq!(detector.stalled_clicks, 0);
        assert_eq!(detector.unrelated_navs, 0);
    }

    #[test]
    fn type_text_and_press_key_with_pixel_change_credit_progress() {
        let mut detector = LoopDetector::new();
        let canvas = ObservedScreen {
            width: 1920,
            height: 1080,
            jpeg_base64: String::new(),
            changed: true,
            foreground_title: "Untitled - Paint".into(),
            elements: vec![crate::uia::UiElement {
                focused_text_input: false,
                id: 1,
                role: "button".into(),
                name: "Brush".into(),
                value: None,
                bounds: [400, 120, 440, 160],
                ..Default::default()
            }],
        };
        detector.observe_transition(
            &AgentAction::TypeText { text: "hello".into(), press_enter: false },
            "draw label",
            &canvas,
            &canvas,
        );
        detector.observe_transition(
            &AgentAction::PressKey { key: "escape".into() },
            "draw label",
            &canvas,
            &canvas,
        );
        assert_eq!(detector.stalled_clicks, 0);
        assert_eq!(detector.unrelated_navs, 0);
    }

    #[test]
    fn canonicalizes_app_launch_aliases_and_uses_word_boundaries() {
        let mut detector = LoopDetector::new();
        let desktop = ObservedScreen {
            width: 1920,
            height: 1080,
            jpeg_base64: String::new(),
            changed: true,
            foreground_title: "Desktop".into(),
            elements: vec![],
        };
        let encoder = ObservedScreen {
            foreground_title: "Encoder Utility".into(),
            ..desktop.clone()
        };
        // Launching "code" should not match substring "Encoder".
        detector.observe_transition(
            &AgentAction::OpenApp { name: "code".into() },
            "open code",
            &desktop,
            &encoder,
        );
        assert!(!detector.would_repeat_launch(&AgentAction::OpenApp { name: "code".into() }, "Encoder Utility"));

        // Aliases for Chrome share the same launch counter.
        let chrome = ObservedScreen {
            foreground_title: "New Tab - Google Chrome".into(),
            ..desktop.clone()
        };
        detector.observe_transition(
            &AgentAction::OpenApp { name: "google chrome".into() },
            "open chrome",
            &desktop,
            &chrome,
        );
        assert!(detector.would_repeat_launch(&AgentAction::OpenApp { name: "chrome.exe".into() }, "New Tab - Google Chrome"));
    }

    #[test]
    fn detects_repeated_waits_with_varying_durations() {
        let mut detector = LoopDetector::new();
        assert!(detector.record_and_check(&AgentAction::Wait { ms: 200 }, false).is_none());
        assert!(detector.record_and_check(&AgentAction::Wait { ms: 500 }, false).is_none());
        let hint = detector
            .record_and_check(&AgentAction::Wait { ms: 1000 }, false)
            .expect("varying unchanged waits should trigger repeat hint");
        assert!(hint.contains("wait"));
        assert!(detector.would_repeat_without_progress(&AgentAction::Wait { ms: 1500 }));
    }

    #[test]
    fn mixed_case_goal_title_change_credits_progress() {
        let mut detector = LoopDetector::new();
        let before = ObservedScreen {
            width: 1920,
            height: 1080,
            jpeg_base64: String::new(),
            changed: true,
            foreground_title: "Desktop".into(),
            elements: vec![],
        };
        let after = ObservedScreen {
            foreground_title: "Untitled - Notepad".into(),
            ..before.clone()
        };
        detector.observe_transition(
            &AgentAction::ClickElement { id: 1 },
            "Open Notepad",
            &before,
            &after,
        );
        assert_eq!(detector.stalled_clicks, 0);
    }

    #[test]
    fn duplicate_submission_is_scoped_by_runtime_id_per_field() {
        let mut detector = LoopDetector::new();
        let make_field_screen = |rid: Vec<i32>| ObservedScreen {
            width: 1920,
            height: 1080,
            jpeg_base64: String::new(),
            changed: true,
            foreground_title: "Compose - Mail".into(),
            elements: vec![crate::uia::UiElement {
                focused_text_input: true,
                id: 1,
                role: "edit".into(),
                name: "Input".into(),
                value: None,
                bounds: [100, 100, 500, 140],
                runtime_id: Some(rid),
                ..Default::default()
            }],
        };

        let field_a = make_field_screen(vec![42, 1]);
        let field_b = make_field_screen(vec![42, 2]);
        let type_hi = AgentAction::TypeText { text: "hello".into(), press_enter: false };

        detector.observe_transition(&type_hi, "fill two fields", &field_a, &field_a);
        assert!(detector.would_duplicate_submission_in_field(&type_hi, "Compose - Mail", Some(&[42, 1])));
        assert!(!detector.would_duplicate_submission_in_field(&type_hi, "Compose - Mail", Some(&[42, 2])));
        // Unknown runtime_id stays distinct from a known field runtime_id
        assert!(!detector.would_duplicate_submission_in_field(&type_hi, "Compose - Mail", None));
        let _ = field_b;
    }

    #[test]
    fn dead_actions_track_two_no_progress_attempts_with_tailored_why_text() {
        let mut detector = LoopDetector::new();
        let screen = ObservedScreen {
            width: 1920,
            height: 1080,
            jpeg_base64: String::new(),
            changed: false,
            foreground_title: "App".into(),
            elements: vec![crate::uia::UiElement {
                id: 5,
                role: "button".into(),
                name: "Stubborn".into(),
                bounds: [100, 100, 200, 140],
                ..Default::default()
            }],
        };
        let click = AgentAction::ClickElement { id: 5 };
        detector.observe_transition(&click, "click stubborn", &screen, &screen);
        assert!(!detector.is_dead_action(&click));
        assert!(detector.why_text(&click).is_none());

        let hint = detector
            .observe_transition(&click, "click stubborn", &screen, &screen)
            .expect("second no-progress attempt should produce why_text");
        assert!(detector.is_dead_action(&click));
        assert!(hint.contains("marked dead"));
        assert!(detector.why_text(&click).unwrap().contains("did not respond twice"));

        // Progress clears dead actions
        let mut progressed = screen.clone();
        progressed.foreground_title = "New Dialog".into();
        progressed.changed = true;
        detector.observe_transition(&AgentAction::ClickElement { id: 6 }, "open dialog", &screen, &progressed);
        assert!(!detector.is_dead_action(&click));
    }
}
