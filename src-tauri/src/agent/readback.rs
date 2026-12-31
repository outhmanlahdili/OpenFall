use crate::agent::{AgentAction, ObservedScreen, VerificationStatus};
use crate::uia::{
    normalize_newlines, replaced_selection, same_field_holds_draft, UiElement, ValueState,
    MAX_READBACK_CHARS,
};
use std::time::Duration;

pub const FIRST_READ_MS: u64 = 50;
pub const MAX_BACKOFF_MS: u64 = 200;
pub const MAX_READBACK_MS: u64 = 900;

/// Bounded polling schedule for post-action readback verification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadbackPollConfig {
    pub first_read_ms: u64,
    pub max_backoff_ms: u64,
    pub max_total_ms: u64,
}

impl Default for ReadbackPollConfig {
    fn default() -> Self {
        Self {
            first_read_ms: FIRST_READ_MS,
            max_backoff_ms: MAX_BACKOFF_MS,
            max_total_ms: MAX_READBACK_MS,
        }
    }
}

/// Result of a bounded post-action readback poll.
#[derive(Debug, Clone)]
pub struct ReadbackResult {
    pub status: VerificationStatus,
    pub doubled_text: bool,
    pub draft_before: Option<String>,
    pub draft_after: Option<String>,
    pub screen: Option<ObservedScreen>,
    pub attempts: usize,
    pub elapsed_ms: u64,
}

/// Detects accidental double insertion such as `"foo"` -> `"foofoo"` or
/// appending `intended` twice onto `before`.
pub fn is_doubled_text(before: Option<&str>, intended: &str, after: &str) -> bool {
    let want = normalize_newlines(intended);
    let want_trimmed = want.trim();
    if want_trimmed.is_empty() {
        return false;
    }

    let after_norm = normalize_newlines(after);
    let after_trimmed = after_norm.trim();
    let double_want = format!("{want_trimmed}{want_trimmed}");

    if let Some(prev) = before {
        let prev_norm = normalize_newlines(prev);
        let prev_trimmed = prev_norm.trim();
        let before_count = prev_trimmed.matches(want_trimmed).count();
        let after_count = after_trimmed.matches(want_trimmed).count();
        if after_count >= before_count + 2 {
            return true;
        }
        let appended_twice = format!("{prev_norm}{want}{want}");
        if after_norm == appended_twice {
            return true;
        }
        let appended_twice_trimmed = format!("{prev_trimmed}{want_trimmed}{want_trimmed}");
        if !prev_trimmed.is_empty() && after_trimmed == appended_twice_trimmed {
            return true;
        }
        if prev_trimmed.is_empty() && after_trimmed == double_want {
            return true;
        }
    } else if after_trimmed == double_want
        || (after_trimmed.matches(want_trimmed).count() >= 2 && after_trimmed.ends_with(&double_want))
    {
        return true;
    }

    false
}

/// Verifies a `TypeText` draft write by comparing focused before/after UIA elements.
///
/// Always returns `NotApplicable` for password-protected controls so secrets are
/// never inspected or inferred.
pub fn verify_type_draft(
    before_el: &UiElement,
    after_el: &UiElement,
    intended: &str,
    selected_before: Option<&str>,
) -> (VerificationStatus, bool) {
    if before_el.value_state == ValueState::Protected
        || after_el.value_state == ValueState::Protected
    {
        return (VerificationStatus::NotApplicable, false);
    }

    if let (Some(b_id), Some(a_id)) = (&before_el.runtime_id, &after_el.runtime_id) {
        if !b_id.is_empty() && !a_id.is_empty() && b_id != a_id {
            return (VerificationStatus::Unverified, false);
        }
    }

    if let Some(after_val) = after_el.value.as_deref() {
        if is_doubled_text(before_el.value.as_deref(), intended, after_val) {
            return (VerificationStatus::Contradicted, true);
        }
    }

    if same_field_holds_draft(before_el, after_el, intended) {
        return (VerificationStatus::Verified, false);
    }

    if let (Some(before_val), Some(after_val)) = (
        before_el.value.as_deref(),
        after_el.value.as_deref(),
    ) {
        let sel = selected_before.unwrap_or("");
        if replaced_selection(before_val, sel, intended, after_val) {
            return (VerificationStatus::Verified, false);
        }
        // Tolerate a single auto-inserted separator space (e.g. "old" + " " + "Bonjour").
        if sel.is_empty() && !before_val.trim().is_empty() {
            let trimmed_ins = intended.trim();
            let before_norm = normalize_newlines(before_val);
            let after_norm = normalize_newlines(after_val);
            if !trimmed_ins.is_empty()
                && after_norm.starts_with(before_norm.trim_end())
                && after_norm.ends_with(trimmed_ins)
                && after_norm.len() <= before_norm.len().saturating_add(intended.len()).saturating_add(1)
            {
                return (VerificationStatus::Verified, false);
            }
        }
    }

    let trimmed = intended.trim();
    if !trimmed.is_empty() {
        if let (Some(before_val), Some(after_val)) = (
            before_el.value.as_deref(),
            after_el.value.as_deref(),
        ) {
            let complete = after_val.encode_utf16().count() < MAX_READBACK_CHARS;
            if complete && before_val == after_val && !after_val.contains(trimmed) {
                return (VerificationStatus::Contradicted, false);
            }
        }
    }

    (VerificationStatus::Unverified, false)
}

/// Verifies a toggle/checkbox/radio interaction by comparing control values.
pub fn verify_toggle(before_el: &UiElement, after_el: &UiElement) -> VerificationStatus {
    if before_el.value_state == ValueState::Protected
        || after_el.value_state == ValueState::Protected
    {
        return VerificationStatus::NotApplicable;
    }
    match (&before_el.value, &after_el.value) {
        (Some(before_v), Some(after_v)) if before_v != after_v => VerificationStatus::Verified,
        (Some(_), Some(_)) => VerificationStatus::Contradicted,
        _ => VerificationStatus::Unverified,
    }
}

/// Verifies whether a click/focus action moved keyboard focus into a text field.
pub fn verify_focus_change(before: &ObservedScreen, after: &ObservedScreen) -> VerificationStatus {
    if after.gained_text_focus(before) || after.elements.iter().any(|e| e.focused_text_input) {
        VerificationStatus::Verified
    } else if after.changed || before.foreground_title != after.foreground_title {
        VerificationStatus::Unverified
    } else {
        VerificationStatus::Contradicted
    }
}

fn find_focused_editable(screen: &ObservedScreen) -> Option<&UiElement> {
    screen.elements.iter().find(|e| e.focused_text_input)
}

fn is_toggle_role(role: &str) -> bool {
    matches!(
        role.to_ascii_lowercase().as_str(),
        "checkbox" | "radio_button" | "toggle_button" | "switch"
    )
}

/// Deterministic post-action verifier with bounded exponential backoff polling.
#[derive(Debug, Clone, Copy, Default)]
pub struct ReadbackVerifier {
    config: ReadbackPollConfig,
}

impl ReadbackVerifier {
    pub fn new(config: ReadbackPollConfig) -> Self {
        Self { config }
    }

    /// Evaluates a single before/after snapshot pair without additional polling.
    pub fn evaluate_once(
        action: &AgentAction,
        before: &ObservedScreen,
        after: &ObservedScreen,
    ) -> (VerificationStatus, bool, Option<String>, Option<String>) {
        match action {
            AgentAction::TypeText { text, press_enter } => {
                let Some(b_el) = find_focused_editable(before) else {
                    return (VerificationStatus::NotApplicable, false, None, None);
                };
                if b_el.value_state == ValueState::Protected {
                    return (VerificationStatus::NotApplicable, false, None, None);
                }
                let Some(a_el) = find_focused_editable(after) else {
                    // Submitting (`press_enter: true`) often clears/moves focus legitimately.
                    let status = if *press_enter {
                        VerificationStatus::NotApplicable
                    } else {
                        VerificationStatus::Unverified
                    };
                    return (status, false, b_el.value.clone(), None);
                };
                if a_el.value_state == ValueState::Protected {
                    return (VerificationStatus::NotApplicable, false, None, None);
                }
                if *press_enter {
                    // After Enter in a chat/search box, clearing the composer or changing title is valid progress.
                    if let Some(after_v) = a_el.value.as_deref() {
                        if is_doubled_text(b_el.value.as_deref(), text, after_v) {
                            return (
                                VerificationStatus::Contradicted,
                                true,
                                b_el.value.clone(),
                                a_el.value.clone(),
                            );
                        }
                    }
                    let cleared = a_el
                        .value
                        .as_deref()
                        .is_some_and(|v| v.trim().is_empty());
                    let navigated = before.foreground_title != after.foreground_title;
                    let status = if cleared || navigated || after.changed {
                        VerificationStatus::Verified
                    } else {
                        VerificationStatus::Unverified
                    };
                    return (status, false, b_el.value.clone(), a_el.value.clone());
                }
                let (status, doubled) = verify_type_draft(b_el, a_el, text, None);
                (status, doubled, b_el.value.clone(), a_el.value.clone())
            }
            AgentAction::ClickElement { id } => {
                let b_el = before.elements.iter().find(|e| e.id == *id);
                if let Some(b_el) = b_el {
                    if is_toggle_role(&b_el.role) {
                        let a_el = after.elements.iter().find(|e| {
                            if let (Some(bi), Some(ai)) = (&b_el.runtime_id, &e.runtime_id) {
                                if !bi.is_empty() && !ai.is_empty() {
                                    return bi == ai;
                                }
                            }
                            e.role == b_el.role && e.name == b_el.name
                        });
                        if let Some(a_el) = a_el {
                            let status = verify_toggle(b_el, a_el);
                            return (status, false, b_el.value.clone(), a_el.value.clone());
                        }
                    }
                }
                if after.gained_text_focus(before)
                    || after.changed
                    || before.foreground_title != after.foreground_title
                {
                    (VerificationStatus::Verified, false, None, None)
                } else {
                    (VerificationStatus::Unverified, false, None, None)
                }
            }
            AgentAction::Wait { .. }
            | AgentAction::Done { .. }
            | AgentAction::Fail { .. }
            | AgentAction::AskUser { .. } => {
                (VerificationStatus::NotApplicable, false, None, None)
            }
            _ => {
                if after.changed
                    || before.foreground_title != after.foreground_title
                    || after.gained_text_focus(before)
                {
                    (VerificationStatus::Verified, false, None, None)
                } else {
                    (VerificationStatus::Unverified, false, None, None)
                }
            }
        }
    }

    /// Bounded readback poll starting from an already-observed `initial_after` screen.
    ///
    /// Uses `FIRST_READ_MS = 50`, exponential backoff capped at `MAX_BACKOFF_MS = 200`,
    /// and a hard ceiling of `MAX_READBACK_MS = 900`. Never re-executes the action.
    pub fn poll_with<S, P>(
        &self,
        action: &AgentAction,
        before: &ObservedScreen,
        initial_after: ObservedScreen,
        mut should_abort: impl FnMut() -> bool,
        mut sample: S,
        mut sleep_fn: P,
    ) -> ReadbackResult
    where
        S: FnMut() -> Option<ObservedScreen>,
        P: FnMut(Duration),
    {
        let (mut status, mut doubled, draft_before, mut draft_after) =
            Self::evaluate_once(action, before, &initial_after);
        let mut current = initial_after;
        let mut attempts = 1usize;
        let mut elapsed_ms = 0u64;

        // Only draft typing without Enter needs bounded retry polling for stale UIA trees.
        let should_poll = matches!(action, AgentAction::TypeText { press_enter: false, .. })
            && matches!(status, VerificationStatus::Unverified | VerificationStatus::Contradicted)
            && !doubled;

        if !should_poll {
            return ReadbackResult {
                status,
                doubled_text: doubled,
                draft_before,
                draft_after,
                screen: Some(current),
                attempts,
                elapsed_ms,
            };
        }

        let mut delay_ms = self.config.first_read_ms.max(1);
        let max_backoff = self.config.max_backoff_ms.max(delay_ms);
        let max_total = self.config.max_total_ms;

        while elapsed_ms < max_total {
            if should_abort() {
                break;
            }
            let remaining = max_total.saturating_sub(elapsed_ms);
            let wait_ms = delay_ms.min(remaining);
            if wait_ms == 0 {
                break;
            }
            sleep_fn(Duration::from_millis(wait_ms));
            elapsed_ms = elapsed_ms.saturating_add(wait_ms);
            if should_abort() {
                break;
            }
            let Some(next) = sample() else {
                break;
            };
            attempts += 1;
            let (next_status, next_doubled, _, next_draft_after) =
                Self::evaluate_once(action, before, &next);
            status = next_status;
            doubled = next_doubled;
            draft_after = next_draft_after;
            current = next;

            if doubled
                || matches!(
                    status,
                    VerificationStatus::Verified | VerificationStatus::NotApplicable
                )
            {
                break;
            }
            delay_ms = delay_ms.saturating_mul(2).min(max_backoff);
        }

        ReadbackResult {
            status,
            doubled_text: doubled,
            draft_before,
            draft_after,
            screen: Some(current),
            attempts,
            elapsed_ms,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::uia::EditableKind;

    fn make_edit_screen(title: &str, value: Option<&str>, state: ValueState) -> ObservedScreen {
        ObservedScreen {
            width: 1920,
            height: 1080,
            jpeg_base64: String::new(),
            changed: false,
            foreground_title: title.into(),
            elements: vec![UiElement {
                focused_text_input: true,
                id: 1,
                role: "edit".into(),
                name: "Draft".into(),
                value: value.map(str::to_string),
                bounds: [100, 200, 600, 260],
                runtime_id: Some(vec![42, 7]),
                value_state: state,
                editable_kind: EditableKind::TextPattern,
                ..Default::default()
            }],
        }
    }

    #[test]
    fn verified_draft_returns_immediately_without_polling() {
        let before = make_edit_screen("Notepad", Some(""), ValueState::KnownEmpty);
        let after = make_edit_screen("Notepad", Some("Hello OpenFall"), ValueState::Known);
        let action = AgentAction::TypeText {
            text: "Hello OpenFall".into(),
            press_enter: false,
        };
        let mut sleeps = Vec::new();
        let res = ReadbackVerifier::default().poll_with(
            &action,
            &before,
            after,
            || false,
            || panic!("should not poll when already verified"),
            |d| sleeps.push(d.as_millis() as u64),
        );
        assert_eq!(res.status, VerificationStatus::Verified);
        assert!(!res.doubled_text);
        assert_eq!(res.attempts, 1);
        assert!(sleeps.is_empty());
    }

    #[test]
    fn ignored_draft_is_contradicted_after_bounded_backoff() {
        let before = make_edit_screen("Notepad", Some("old"), ValueState::Known);
        let stale = make_edit_screen("Notepad", Some("old"), ValueState::Known);
        let action = AgentAction::TypeText {
            text: "new text".into(),
            press_enter: false,
        };
        let mut sleeps = Vec::new();
        let res = ReadbackVerifier::default().poll_with(
            &action,
            &before,
            stale.clone(),
            || false,
            || Some(stale.clone()),
            |d| sleeps.push(d.as_millis() as u64),
        );
        assert_eq!(res.status, VerificationStatus::Contradicted);
        assert!(!res.doubled_text);
        assert_eq!(res.elapsed_ms, MAX_READBACK_MS);
        assert_eq!(sleeps, vec![50, 100, 200, 200, 200, 150]);
    }

    #[test]
    fn delayed_stale_then_updated_draft_verifies_without_resend() {
        let before = make_edit_screen("Notepad", Some("old"), ValueState::Known);
        let stale = make_edit_screen("Notepad", Some("old"), ValueState::Known);
        let updated = make_edit_screen("Notepad", Some("old Bonjour"), ValueState::Known);
        let action = AgentAction::TypeText {
            text: "Bonjour".into(),
            press_enter: false,
        };
        let mut seq = std::collections::VecDeque::from(vec![stale.clone(), updated]);
        let mut sleeps = Vec::new();
        let res = ReadbackVerifier::default().poll_with(
            &action,
            &before,
            stale,
            || false,
            || seq.pop_front(),
            |d| sleeps.push(d.as_millis() as u64),
        );
        assert_eq!(res.status, VerificationStatus::Verified);
        assert!(!res.doubled_text);
        assert_eq!(res.attempts, 3);
        assert_eq!(sleeps, vec![50, 100]);
    }

    #[test]
    fn doubled_text_is_detected_as_contradicted_immediately() {
        assert!(is_doubled_text(Some(""), "foo", "foofoo"));
        assert!(is_doubled_text(Some("hi "), "foo", "hi foofoo"));
        assert!(!is_doubled_text(Some("foo"), "foo", "foofoo")); // single append to existing "foo"

        let before = make_edit_screen("Chat", Some(""), ValueState::KnownEmpty);
        let after = make_edit_screen("Chat", Some("foofoo"), ValueState::Known);
        let action = AgentAction::TypeText {
            text: "foo".into(),
            press_enter: false,
        };
        let res = ReadbackVerifier::default().poll_with(
            &action,
            &before,
            after,
            || false,
            || panic!("must stop immediately on doubled text"),
            |_| {},
        );
        assert_eq!(res.status, VerificationStatus::Contradicted);
        assert!(res.doubled_text);
    }

    #[test]
    fn protected_password_field_is_skipped_without_reading() {
        let before = make_edit_screen("Login", None, ValueState::Protected);
        let after = make_edit_screen("Login", None, ValueState::Protected);
        let action = AgentAction::TypeText {
            text: "secret".into(),
            press_enter: false,
        };
        let res = ReadbackVerifier::default().poll_with(
            &action,
            &before,
            after,
            || false,
            || panic!("must never poll protected fields"),
            |_| {},
        );
        assert_eq!(res.status, VerificationStatus::NotApplicable);
        assert!(!res.doubled_text);
        assert!(res.draft_before.is_none());
        assert!(res.draft_after.is_none());
    }

    #[test]
    fn toggle_state_diff_verifies_or_contradicts() {
        let mut before_el = UiElement {
            id: 1,
            role: "checkbox".into(),
            name: "Bluetooth".into(),
            value: Some("Off".into()),
            runtime_id: Some(vec![9, 9]),
            value_state: ValueState::Known,
            ..Default::default()
        };
        let mut after_el = before_el.clone();
        assert_eq!(verify_toggle(&before_el, &after_el), VerificationStatus::Contradicted);
        after_el.value = Some("On".into());
        assert_eq!(verify_toggle(&before_el, &after_el), VerificationStatus::Verified);
        before_el.value_state = ValueState::Protected;
        assert_eq!(verify_toggle(&before_el, &after_el), VerificationStatus::NotApplicable);
    }

    #[test]
    fn focus_change_verification_distinguishes_focus_gain_from_no_effect() {
        let before = ObservedScreen {
            width: 1920,
            height: 1080,
            jpeg_base64: String::new(),
            changed: false,
            foreground_title: "Chat".into(),
            elements: vec![UiElement {
                id: 1,
                role: "edit".into(),
                name: "Message".into(),
                bounds: [100, 800, 700, 880],
                ..Default::default()
            }],
        };
        let mut focused = before.clone();
        focused.elements[0].focused_text_input = true;
        assert_eq!(verify_focus_change(&before, &focused), VerificationStatus::Verified);
        assert_eq!(verify_focus_change(&before, &before), VerificationStatus::Contradicted);
    }
}
