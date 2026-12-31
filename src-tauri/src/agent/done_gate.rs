use crate::agent::site_search::browser_title_brand;
use crate::agent::{ObservedScreen, VerificationStatus};

/// Verdict returned by [`DoneGate`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DoneVerdict {
    Allow,
    Reject(String),
}

/// Deterministic context inspected before allowing `AgentAction::Done`.
pub struct DoneGateInput<'a> {
    pub goal: &'a str,
    pub summary: &'a str,
    pub last_action_verification: Option<VerificationStatus>,
    pub last_action_doubled: bool,
    pub retyped_duplicate_detected: bool,
    pub screen: &'a ObservedScreen,
    pub already_rechecked: bool,
}

/// Stateful per-task gate ensuring `Done` passes deterministic local checks
/// at zero extra LLM cost before terminating the loop as completed.
#[derive(Debug, Default)]
pub struct DoneGate {
    rechecked: bool,
}

impl DoneGate {
    pub fn new() -> Self {
        Self { rechecked: false }
    }

    pub fn reset(&mut self) {
        self.rechecked = false;
    }

    pub fn check(&mut self, input: &DoneGateInput<'_>) -> DoneVerdict {
        let effective = DoneGateInput {
            goal: input.goal,
            summary: input.summary,
            last_action_verification: input.last_action_verification,
            last_action_doubled: input.last_action_doubled,
            retyped_duplicate_detected: input.retyped_duplicate_detected,
            screen: input.screen,
            already_rechecked: input.already_rechecked || self.rechecked,
        };
        let verdict = evaluate_done(&effective);
        if matches!(verdict, DoneVerdict::Reject(_)) && !effective.already_rechecked {
            self.rechecked = true;
        }
        verdict
    }
}

/// Runs all 5 deterministic completion checks:
/// 1. Premature `Done` immediately after an unverified/contradicted last action.
/// 2. Admits-failure summary phrases (`"couldn't finish"`, `"unable to"`, etc.).
/// 3. `results_only` guard (blocks claiming search results satisfy a single-target goal).
/// 4. `retyped` duplicate-append contradiction check.
/// 5. Browser/URL/title confirmation reusing `site_search::browser_title_brand`.
pub fn evaluate_done(input: &DoneGateInput<'_>) -> DoneVerdict {
    // Allow honest reporting after one deterministic send-back.
    if input.already_rechecked {
        return DoneVerdict::Allow;
    }

    // 4. Retyped / doubled text contradiction check (checked before generic unverified).
    if input.last_action_doubled || input.retyped_duplicate_detected {
        return DoneVerdict::Reject(
            "Done rejected: the last typing action appears to have duplicated or re-typed text in the field. Inspect the current draft before finishing or report honestly with ask_user/fail.".into(),
        );
    }

    // 1. Reject premature Done immediately after an unverified/contradicted action.
    if matches!(
        input.last_action_verification,
        Some(VerificationStatus::Unverified | VerificationStatus::Contradicted)
    ) {
        return DoneVerdict::Reject(
            "Done rejected: the previous action could not be verified (unverified or contradicted). Confirm the visible result before calling done, or report honestly with ask_user/fail.".into(),
        );
    }

    // 2. Admits-failure summary detector.
    if admits_failure(input.summary) {
        return DoneVerdict::Reject(
            "Done rejected: your summary admits the task is incomplete or failed. Complete the remaining step or call ask_user/fail instead of done.".into(),
        );
    }

    // 3. results_only guard for single-target goals.
    if claims_results_only(input.goal, input.summary) {
        return DoneVerdict::Reject(
            "Done rejected: only search results are visible, but the goal asks for a specific target rather than a results page. Open the matching item or report honestly with ask_user/fail.".into(),
        );
    }

    // 5. Browser/URL/title confirmation reusing site_search::browser_title_brand.
    if let Some(reason) = browser_title_mismatch(input.goal, input.summary, &input.screen.foreground_title) {
        return DoneVerdict::Reject(reason);
    }

    DoneVerdict::Allow
}

fn admits_failure(summary: &str) -> bool {
    let lower = summary.to_ascii_lowercase();
    [
        "couldn't finish",
        "could not finish",
        "unable to",
        "failed to",
        "still unsaved",
        "not able to",
        "couldn't complete",
        "could not complete",
        "didn't complete",
        "did not complete",
    ]
    .iter()
    .any(|phrase| lower.contains(phrase))
}

fn claims_results_only(goal: &str, summary: &str) -> bool {
    let goal_lower = goal.to_ascii_lowercase();
    let goal_wants_search = [
        "search",
        "results",
        "find all",
        "list ",
        "look up",
        "google ",
        "bing ",
    ]
    .iter()
    .any(|kw| goal_lower.contains(kw));
    if goal_wants_search {
        return false;
    }

    let summary_lower = summary.to_ascii_lowercase();
    [
        "only search results",
        "search results are visible",
        "search results page",
        "showing search results",
        "list of results",
        "results are shown",
        "results page is open",
    ]
    .iter()
    .any(|phrase| summary_lower.contains(phrase))
}

fn requested_browser_brand(text: &str) -> Option<&'static str> {
    let lower = text.to_ascii_lowercase();
    let wants_open_or_claim = [
        "open ", "launch ", "switch to ", "in ", "opened ", "using ",
    ]
    .iter()
    .any(|p| lower.contains(p));
    if !wants_open_or_claim {
        return None;
    }
    let has_token = |tok: &str| {
        lower
            .split(|c: char| !c.is_alphanumeric())
            .any(|w| w == tok)
    };
    if has_token("chrome") {
        Some("chrome")
    } else if has_token("edge") {
        Some("edge")
    } else if has_token("firefox") {
        Some("firefox")
    } else if has_token("brave") {
        Some("brave")
    } else if has_token("opera") {
        Some("opera")
    } else if has_token("chromium") {
        Some("chromium")
    } else if has_token("vivaldi") {
        Some("vivaldi")
    } else {
        None
    }
}

fn browser_title_mismatch(goal: &str, summary: &str, foreground_title: &str) -> Option<String> {
    let expected = requested_browser_brand(goal).or_else(|| requested_browser_brand(summary))?;
    let actual = browser_title_brand(foreground_title);
    if actual == Some(expected) {
        None
    } else {
        Some(format!(
            "Done rejected: expected active '{expected}' browser window, but foreground title is '{}'. Verify the browser tab is focused before calling done.",
            foreground_title.trim()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen_with_title(title: &str) -> ObservedScreen {
        ObservedScreen {
            width: 1920,
            height: 1080,
            jpeg_base64: String::new(),
            changed: true,
            foreground_title: title.into(),
            elements: vec![],
        }
    }

    #[test]
    fn rejects_premature_done_after_unverified_or_contradicted_once_then_allows() {
        let screen = screen_with_title("Untitled - Notepad");
        let mut gate = DoneGate::new();
        let input = DoneGateInput {
            goal: "Type hello in Notepad",
            summary: "Typed hello.",
            last_action_verification: Some(VerificationStatus::Unverified),
            last_action_doubled: false,
            retyped_duplicate_detected: false,
            screen: &screen,
            already_rechecked: false,
        };
        assert!(matches!(gate.check(&input), DoneVerdict::Reject(_)));
        assert_eq!(gate.check(&input), DoneVerdict::Allow);

        let contradicted = DoneGateInput {
            last_action_verification: Some(VerificationStatus::Contradicted),
            ..input
        };
        assert!(matches!(evaluate_done(&contradicted), DoneVerdict::Reject(_)));
    }

    #[test]
    fn rejects_summaries_that_admit_failure() {
        let screen = screen_with_title("Document - Editor");
        for summary in [
            "I couldn't finish saving the file.",
            "Unable to click the submit button.",
            "Failed to open Bluetooth settings.",
            "Changes are still unsaved in Notepad.",
            "Not able to locate the option.",
        ] {
            let verdict = evaluate_done(&DoneGateInput {
                goal: "Save the document",
                summary,
                last_action_verification: Some(VerificationStatus::Verified),
                last_action_doubled: false,
                retyped_duplicate_detected: false,
                screen: &screen,
                already_rechecked: false,
            });
            assert!(matches!(verdict, DoneVerdict::Reject(_)), "should reject: {summary}");
        }
    }

    #[test]
    fn results_only_guard_blocks_single_target_goals_but_allows_search_goals() {
        let screen = screen_with_title("Search - Google Chrome");
        let blocked = evaluate_done(&DoneGateInput {
            goal: "Open the Rust book page",
            summary: "Only search results are visible right now.",
            last_action_verification: Some(VerificationStatus::Verified),
            last_action_doubled: false,
            retyped_duplicate_detected: false,
            screen: &screen,
            already_rechecked: false,
        });
        assert!(matches!(blocked, DoneVerdict::Reject(_)));

        let allowed = evaluate_done(&DoneGateInput {
            goal: "Search Google for Rust book",
            summary: "Search results are visible.",
            last_action_verification: Some(VerificationStatus::Verified),
            last_action_doubled: false,
            retyped_duplicate_detected: false,
            screen: &screen,
            already_rechecked: false,
        });
        assert_eq!(allowed, DoneVerdict::Allow);
    }

    #[test]
    fn rejects_retyped_duplicate_append_contradiction() {
        let screen = screen_with_title("Chat");
        let doubled = evaluate_done(&DoneGateInput {
            goal: "Draft hello",
            summary: "Draft ready.",
            last_action_verification: Some(VerificationStatus::Verified),
            last_action_doubled: true,
            retyped_duplicate_detected: false,
            screen: &screen,
            already_rechecked: false,
        });
        assert!(matches!(doubled, DoneVerdict::Reject(_)));

        let dup = evaluate_done(&DoneGateInput {
            goal: "Draft hello",
            summary: "Draft ready.",
            last_action_verification: Some(VerificationStatus::Verified),
            last_action_doubled: false,
            retyped_duplicate_detected: true,
            screen: &screen,
            already_rechecked: false,
        });
        assert!(matches!(dup, DoneVerdict::Reject(_)));
    }

    #[test]
    fn verifies_browser_title_brand_when_goal_or_summary_names_browser() {
        let wrong_app = screen_with_title("Chrome - Notepad");
        let rejected = evaluate_done(&DoneGateInput {
            goal: "Open Chrome",
            summary: "Chrome is open.",
            last_action_verification: Some(VerificationStatus::Verified),
            last_action_doubled: false,
            retyped_duplicate_detected: false,
            screen: &wrong_app,
            already_rechecked: false,
        });
        assert!(matches!(rejected, DoneVerdict::Reject(_)));

        let right_app = screen_with_title("New Tab - Google Chrome");
        let allowed = evaluate_done(&DoneGateInput {
            goal: "Open Chrome",
            summary: "Chrome is open.",
            last_action_verification: Some(VerificationStatus::Verified),
            last_action_doubled: false,
            retyped_duplicate_detected: false,
            screen: &right_app,
            already_rechecked: false,
        });
        assert_eq!(allowed, DoneVerdict::Allow);
    }

    #[test]
    fn clean_completion_passes_all_checks() {
        let screen = screen_with_title("Untitled - Notepad");
        let verdict = evaluate_done(&DoneGateInput {
            goal: "Open Notepad and type hello",
            summary: "Typed hello into Notepad.",
            last_action_verification: Some(VerificationStatus::Verified),
            last_action_doubled: false,
            retyped_duplicate_detected: false,
            screen: &screen,
            already_rechecked: false,
        });
        assert_eq!(verdict, DoneVerdict::Allow);
    }
}
