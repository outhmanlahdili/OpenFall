use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use openfall_lib::agent::{
    AgentAction, AgentEnvironment, AgentOrchestrator, AgentPhase, AgentStatus, ConfirmDecision,
    ConfirmRequest, ObservedScreen, StepRecord,
};
use openfall_lib::providers::prompts::parse_action_json;
use openfall_lib::providers::{BoxFuture, ModelRequest, VisionProvider};
use openfall_lib::safety::privacy::{
    check_sensitive_window, is_sensitive_window, DEFAULT_BLOCKED_WINDOW_KEYWORDS,
};
use openfall_lib::safety::{is_high_risk_action, DoubleEscDetector, SafetyWatchdog};
use openfall_lib::uia::UiElement;
use tokio::sync::Notify;

struct RawOutputProvider {
    responses: Mutex<VecDeque<String>>,
    seen_hints: Mutex<Vec<Option<String>>>,
}

impl RawOutputProvider {
    fn new(responses: Vec<&str>) -> Self {
        Self {
            responses: Mutex::new(responses.into_iter().map(str::to_string).collect()),
            seen_hints: Mutex::new(Vec::new()),
        }
    }

    fn seen_hints(&self) -> Vec<Option<String>> {
        self.seen_hints.lock().unwrap().clone()
    }
}

impl VisionProvider for RawOutputProvider {
    fn next_action<'a>(
        &'a self,
        req: &'a ModelRequest<'a>,
    ) -> BoxFuture<'a, Result<AgentAction, String>> {
        self.seen_hints
            .lock()
            .unwrap()
            .push(req.stuck_hint.map(str::to_string));
        let raw = self
            .responses
            .lock()
            .unwrap()
            .pop_front()
            .ok_or_else(|| "Mock provider exhausted".to_string());
        Box::pin(async move { parse_action_json(&raw?) })
    }

    fn test_connection<'a>(&'a self) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(async { Ok("ok".to_string()) })
    }
}

struct TestEnv {
    screens: Mutex<VecDeque<(String, bool)>>,
    user_blocked_keywords: Vec<String>,
    watchdog: SafetyWatchdog,
    executed: Mutex<Vec<AgentAction>>,
    ripples: Mutex<Vec<(i32, i32, Option<String>)>>,
    confirm_requests: Mutex<Vec<ConfirmRequest>>,
    confirm_notify: Notify,
    active_events: Mutex<Vec<bool>>,
    on_execute_abort_trigger: Mutex<Option<(u64, u64)>>,
}

impl TestEnv {
    fn new(screens: Vec<(&str, bool)>, watchdog: SafetyWatchdog) -> Self {
        Self {
            screens: Mutex::new(
                screens
                    .into_iter()
                    .map(|(t, c)| (t.to_string(), c))
                    .collect(),
            ),
            user_blocked_keywords: Vec::new(),
            watchdog,
            executed: Mutex::new(Vec::new()),
            ripples: Mutex::new(Vec::new()),
            confirm_requests: Mutex::new(Vec::new()),
            confirm_notify: Notify::new(),
            active_events: Mutex::new(Vec::new()),
            on_execute_abort_trigger: Mutex::new(None),
        }
    }

    fn with_blocked_keywords(mut self, keywords: Vec<&str>) -> Self {
        self.user_blocked_keywords = keywords.into_iter().map(str::to_string).collect();
        self
    }

    fn with_double_esc_on_execute(mut self, first_ms: u64, second_ms: u64) -> Self {
        self.on_execute_abort_trigger = Mutex::new(Some((first_ms, second_ms)));
        self
    }
}

impl AgentEnvironment for TestEnv {
    fn observe(&self) -> Result<ObservedScreen, String> {
        let (title, changed) = self
            .screens
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| ("Untitled - Notepad".to_string(), true));

        if let Some(kw) = check_sensitive_window(&title, &self.user_blocked_keywords) {
            return Err(format!(
                "Paused for privacy: blocked sensitive window matching '{kw}' (\"{title}\")"
            ));
        }

        Ok(ObservedScreen {
            width: 1920,
            height: 1080,
            jpeg_base64: "ZmFrZS1qcGVn".to_string(),
            changed,
            foreground_title: title,
            elements: vec![
                UiElement {
                    focused_text_input: false,
                    id: 1,
                    role: "button".to_string(),
                    name: "New File".to_string(),
                    value: None,
                    bounds: [10, 10, 120, 50],
                    ..Default::default()
                },
                UiElement {
                    focused_text_input: false,
                    id: 2,
                    role: "button".to_string(),
                    name: "Delete Folder".to_string(),
                    value: None,
                    bounds: [200, 10, 320, 50],
                    ..Default::default()
                },
                UiElement {
                    focused_text_input: false,
                    id: 3,
                    role: "button".to_string(),
                    name: "Remove Cache".to_string(),
                    value: None,
                    bounds: [340, 10, 460, 50],
                    ..Default::default()
                },
            ],
        })
    }

    fn execute(
        &self,
        action: &AgentAction,
        _elements: &[UiElement],
        _speed_percent: u8,
    ) -> Result<Option<(i32, i32)>, String> {
        self.executed.lock().unwrap().push(action.clone());

        if let Some((t1, t2)) = self.on_execute_abort_trigger.lock().unwrap().take() {
            let mut detector = DoubleEscDetector::new(500);
            assert!(!detector.register_esc(t1));
            if detector.register_esc(t2) {
                self.watchdog.trigger_abort("double_esc");
            }
        }

        match action {
            AgentAction::ClickElement { id } => Ok(Some((*id as i32 * 100, 200))),
            AgentAction::ClickXy { x, y } => Ok(Some((*x as i32, *y as i32))),
            _ => Ok(None),
        }
    }

    fn check_risk(&self, action: &AgentAction, target_label: Option<&str>) -> Option<String> {
        is_high_risk_action(action, target_label)
            .then(|| "High-risk action requires user approval.".to_string())
    }

    fn is_aborted(&self) -> bool {
        self.watchdog.is_aborted()
    }

    fn abort_reason(&self) -> Option<String> {
        self.watchdog.abort_reason()
    }

    fn set_active(&self, active: bool) {
        self.active_events.lock().unwrap().push(active);
    }

    fn on_status(&self, _status: &AgentStatus) {}

    fn on_step(&self, _step: &StepRecord) {}

    fn on_confirm_request(&self, req: &ConfirmRequest) {
        self.confirm_requests.lock().unwrap().push(req.clone());
        self.confirm_notify.notify_waiters();
    }

    fn on_ripple(&self, x: i32, y: i32, label: Option<&str>) {
        self.ripples
            .lock()
            .unwrap()
            .push((x, y, label.map(str::to_string)));
    }
}

async fn spawn_confirm_responder(
    orch: Arc<AgentOrchestrator>,
    env: Arc<TestEnv>,
    decisions: Vec<ConfirmDecision>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut idx = 0usize;
        for decision in decisions {
            loop {
                let maybe_req = env.confirm_requests.lock().unwrap().get(idx).cloned();
                if let Some(req) = maybe_req {
                    orch.respond_confirmation(&req.request_id, decision)
                        .expect("confirmation response should succeed");
                    idx += 1;
                    break;
                }
                tokio::select! {
                    _ = env.confirm_notify.notified() => {}
                    _ = tokio::time::sleep(Duration::from_millis(10)) => {}
                }
            }
        }
    })
}

#[tokio::test]
async fn end_to_end_multi_step_task_with_json_recovery() {
    let watchdog = SafetyWatchdog::new(500, 40);
    let orch = AgentOrchestrator::new();
    let provider = Arc::new(RawOutputProvider::new(vec![
        "Sure! Here's the click:\n```json\n{\"type\":\"click_element\",\"id\":1}\n```",
        "Now I will type the text {ignore this brace}. {\"type\":\"type_text\",\"text\":\"Hello OpenFall!\"} Hope that helps.",
        "{\"type\":\"done\",\"summary\":\"Created file and typed greeting.\"}",
    ]));
    let env = Arc::new(TestEnv::new(vec![("Visual Studio Code", true)], watchdog));

    let status = orch
        .run_task(
            "Create a file and write Hello OpenFall!".to_string(),
            provider,
            env.clone(),
            "gemini-flash".to_string(),
            "gemini-2.5-flash".to_string(),
            true,
            75,
            10,
        )
        .await
        .expect("task should complete");

    assert_eq!(status.phase, AgentPhase::Done);
    assert_eq!(status.steps_completed, 2);
    assert_eq!(status.last_action, "Created file and typed greeting.");
    assert_eq!(env.executed.lock().unwrap().len(), 2);
    assert_eq!(env.ripples.lock().unwrap().len(), 1);
    assert_eq!(*env.active_events.lock().unwrap(), vec![true, false]);
    assert_eq!(orch.history().len(), 3);
}

#[tokio::test]
async fn malformed_model_json_transitions_to_error() {
    let watchdog = SafetyWatchdog::new(500, 40);
    let orch = AgentOrchestrator::new();
    // Orchestrator allows up to 2 recoverable parse retries before failing fatally.
    let provider = Arc::new(RawOutputProvider::new(vec![
        "I'm confused and forgot to emit JSON completely.",
        "Still not valid JSON on retry 1.",
        "Still not valid JSON on retry 2.",
    ]));
    let env = Arc::new(TestEnv::new(vec![("Notepad", true)], watchdog));

    let err = orch
        .run_task(
            "Do something".to_string(),
            provider,
            env.clone(),
            "gemini-flash".to_string(),
            "gemini-2.5-flash".to_string(),
            true,
            70,
            5,
        )
        .await
        .expect_err("malformed JSON must return an error");

    assert!(err.contains("Failed to parse valid AgentAction JSON"));
    assert_eq!(orch.status().phase, AgentPhase::Error);
    assert_eq!(*env.active_events.lock().unwrap(), vec![true, false]);
}

#[tokio::test]
async fn stuck_loop_detection_injects_hint_for_repeated_actions_and_unchanged_frames() {
    let watchdog = SafetyWatchdog::new(500, 40);
    let orch = AgentOrchestrator::new();
    let provider = Arc::new(RawOutputProvider::new(vec![
        r#"{"type":"click_element","id":1}"#,
        r#"{"type":"click_element","id":1}"#,
        r#"{"type":"click_element","id":1}"#,
        r#"{"type":"click_xy","x":100,"y":100}"#,
        r#"{"type":"click_xy","x":250,"y":250}"#,
        r#"{"type":"press_key","key":"enter"}"#,
        r#"{"type":"done","summary":"Recovered from stuck loop"}"#,
        r#"{"type":"done","summary":"Recovered from stuck loop after recheck"}"#,
    ]));
    let env = Arc::new(TestEnv::new(
        vec![
            ("File Explorer", true),
            ("File Explorer", false),
            ("File Explorer", false),
            ("File Explorer", false),
            ("File Explorer", false),
            ("File Explorer", false),
            ("File Explorer", false),
        ],
        watchdog,
    ));

    let status = orch
        .run_task(
            "Open the document".to_string(),
            provider.clone(),
            env,
            "ollama-local".to_string(),
            "qwen2.5vl:7b".to_string(),
            false,
            80,
            10,
        )
        .await
        .expect("task should recover and complete");

    assert_eq!(status.phase, AgentPhase::Done);
    let hints = provider.seen_hints();
    assert_eq!(hints.len(), 8);
    assert!(hints[0].is_none());
    assert!(hints[1].is_none());
    assert!(hints[2].as_deref().unwrap().contains("Stop guessing"));
    assert!(
        hints[3]
            .as_deref()
            .is_some_and(|h| h.contains("click_element:1") && h.contains("did not change")),
        "expected repeated-action + unchanged-frame hint, got {:?}",
        hints[3]
    );
    assert!(
        hints[6]
            .as_deref()
            .is_some_and(|h| h.contains("did not visibly change")),
        "expected unchanged-frame hint after varied actions, got {:?}",
        hints[6]
    );
    assert!(
        hints[7]
            .as_deref()
            .is_some_and(|h| h.contains("Done rejected")),
        "expected DoneGate recheck hint after unverified action, got {:?}",
        hints[7]
    );
}

#[tokio::test]
async fn high_risk_confirm_allow_once_allow_task_and_cancel() {
    // 1. AllowOnce prompts again on the second high-risk action.
    let orch = Arc::new(AgentOrchestrator::new());
    let env = Arc::new(TestEnv::new(vec![("File Explorer", true)], SafetyWatchdog::new(500, 40)));
    let provider = Arc::new(RawOutputProvider::new(vec![
        r#"{"type":"click_element","id":2}"#,
        r#"{"type":"click_element","id":3}"#,
        r#"{"type":"done","summary":"Both approved individually"}"#,
    ]));

    let responder = spawn_confirm_responder(
        orch.clone(),
        env.clone(),
        vec![ConfirmDecision::AllowOnce, ConfirmDecision::AllowOnce],
    )
    .await;

    let status = orch
        .run_task(
            "Clean up".to_string(),
            provider,
            env.clone(),
            "gemini-flash".to_string(),
            "gemini-2.5-flash".to_string(),
            true,
            70,
            10,
        )
        .await
        .expect("AllowOnce flow should succeed");
    responder.await.unwrap();

    assert_eq!(status.phase, AgentPhase::Done);
    assert_eq!(env.confirm_requests.lock().unwrap().len(), 2);
    assert_eq!(env.executed.lock().unwrap().len(), 2);

    // 2. AllowTask suppresses prompts for subsequent high-risk actions in the same task.
    let orch2 = Arc::new(AgentOrchestrator::new());
    let env2 = Arc::new(TestEnv::new(vec![("File Explorer", true)], SafetyWatchdog::new(500, 40)));
    let provider2 = Arc::new(RawOutputProvider::new(vec![
        r#"{"type":"click_element","id":2}"#,
        r#"{"type":"click_element","id":3}"#,
        r#"{"type":"done","summary":"Task-level approval worked"}"#,
    ]));

    let responder2 =
        spawn_confirm_responder(orch2.clone(), env2.clone(), vec![ConfirmDecision::AllowTask])
            .await;

    let status2 = orch2
        .run_task(
            "Clean up all".to_string(),
            provider2,
            env2.clone(),
            "gemini-flash".to_string(),
            "gemini-2.5-flash".to_string(),
            true,
            70,
            10,
        )
        .await
        .expect("AllowTask flow should succeed");
    responder2.await.unwrap();

    assert_eq!(status2.phase, AgentPhase::Done);
    assert_eq!(env2.confirm_requests.lock().unwrap().len(), 1);
    assert_eq!(env2.executed.lock().unwrap().len(), 2);

    // 3. Cancel prevents execution and returns cleanly to Idle.
    let orch3 = Arc::new(AgentOrchestrator::new());
    let env3 = Arc::new(TestEnv::new(vec![("File Explorer", true)], SafetyWatchdog::new(500, 40)));
    let provider3 = Arc::new(RawOutputProvider::new(vec![
        r#"{"type":"click_element","id":2}"#,
        r#"{"type":"done","summary":"Should never run"}"#,
    ]));

    let responder3 =
        spawn_confirm_responder(orch3.clone(), env3.clone(), vec![ConfirmDecision::Cancel]).await;

    let status3 = orch3
        .run_task(
            "Delete folder".to_string(),
            provider3,
            env3.clone(),
            "gemini-flash".to_string(),
            "gemini-2.5-flash".to_string(),
            true,
            70,
            10,
        )
        .await
        .expect("Cancel flow should return Ok");
    responder3.await.unwrap();

    assert_eq!(status3.phase, AgentPhase::Idle);
    assert_eq!(status3.last_action, "Cancelled by user");
    assert!(env3.executed.lock().unwrap().is_empty());
}

#[tokio::test]
async fn double_esc_emergency_abort_stops_mid_task() {
    let watchdog = SafetyWatchdog::new(500, 40);
    let orch = AgentOrchestrator::new();
    let provider = Arc::new(RawOutputProvider::new(vec![
        r#"{"type":"click_element","id":1}"#,
        r#"{"type":"type_text","text":"must never execute"}"#,
    ]));
    // Trigger two Esc presses 280ms apart during the first executed action.
    let env = Arc::new(
        TestEnv::new(vec![("Notepad", true)], watchdog.clone())
            .with_double_esc_on_execute(10_000, 10_280),
    );

    let status = orch
        .run_task(
            "Type after clicking".to_string(),
            provider.clone(),
            env.clone(),
            "gemini-flash".to_string(),
            "gemini-2.5-flash".to_string(),
            false,
            70,
            10,
        )
        .await
        .expect("abort should terminate cleanly");

    assert_eq!(status.phase, AgentPhase::Paused);
    assert_eq!(status.error_message.as_deref(), Some("double_esc"));
    assert!(watchdog.is_aborted());
    assert_eq!(env.executed.lock().unwrap().len(), 1);
    assert_eq!(provider.seen_hints().len(), 1);
    assert_eq!(*env.active_events.lock().unwrap(), vec![true, false]);
}

#[tokio::test]
async fn sensitive_window_privacy_blocklist_halts_before_model_call() {
    assert!(DEFAULT_BLOCKED_WINDOW_KEYWORDS.contains(&"1password"));
    assert!(DEFAULT_BLOCKED_WINDOW_KEYWORDS.contains(&"metamask"));
    assert!(is_sensitive_window("PayPal - Checkout", &[]));

    let watchdog = SafetyWatchdog::new(500, 40);
    let orch = AgentOrchestrator::new();
    let provider = Arc::new(RawOutputProvider::new(vec![
        r#"{"type":"done","summary":"Should never reach model"}"#,
    ]));
    let env = Arc::new(
        TestEnv::new(vec![("My Corp Secrets Dashboard", true)], watchdog)
            .with_blocked_keywords(vec!["Corp Secrets"]),
    );

    let err = orch
        .run_task(
            "Read the window".to_string(),
            provider.clone(),
            env.clone(),
            "gemini-flash".to_string(),
            "gemini-2.5-flash".to_string(),
            true,
            70,
            5,
        )
        .await
        .expect_err("blocked window must abort observation");

    assert!(err.contains("Paused for privacy"));
    assert!(err.contains("Corp Secrets"));
    assert!(provider.seen_hints().is_empty());
    assert_eq!(orch.status().phase, AgentPhase::Error);
    assert_eq!(*env.active_events.lock().unwrap(), vec![true, false]);
}

struct TrackingProvider {
    responses: Mutex<VecDeque<AgentAction>>,
    end_task_calls: Mutex<Vec<bool>>,
    calls: Mutex<u32>,
    delay_ms: u64,
}

impl TrackingProvider {
    fn new(responses: Vec<AgentAction>, delay_ms: u64) -> Self {
        Self {
            responses: Mutex::new(VecDeque::from(responses)),
            end_task_calls: Mutex::new(Vec::new()),
            calls: Mutex::new(0),
            delay_ms,
        }
    }
}

impl VisionProvider for TrackingProvider {
    fn next_action<'a>(
        &'a self,
        _req: &'a ModelRequest<'a>,
    ) -> BoxFuture<'a, Result<AgentAction, String>> {
        *self.calls.lock().unwrap() += 1;
        let next = self.responses.lock().unwrap().pop_front();
        let delay = self.delay_ms;
        Box::pin(async move {
            if delay > 0 {
                tokio::time::sleep(Duration::from_millis(delay)).await;
            }
            next.ok_or_else(|| "TrackingProvider exhausted".to_string())
        })
    }

    fn test_connection<'a>(&'a self) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(async { Ok("ok".to_string()) })
    }

    fn end_task<'a>(&'a self, aborted: bool) -> BoxFuture<'a, ()> {
        self.end_task_calls.lock().unwrap().push(aborted);
        Box::pin(async {})
    }
}

struct RichTestEnv {
    frames: Mutex<VecDeque<ObservedScreen>>,
    executed: Mutex<Vec<AgentAction>>,
    watchdog: SafetyWatchdog,
}

impl RichTestEnv {
    fn new(frames: Vec<ObservedScreen>, watchdog: SafetyWatchdog) -> Self {
        Self {
            frames: Mutex::new(VecDeque::from(frames)),
            executed: Mutex::new(Vec::new()),
            watchdog,
        }
    }
}

impl AgentEnvironment for RichTestEnv {
    fn observe(&self) -> Result<ObservedScreen, String> {
        let mut guard = self.frames.lock().unwrap();
        if guard.len() > 1 {
            Ok(guard.pop_front().unwrap())
        } else {
            Ok(guard.front().cloned().expect("at least one frame"))
        }
    }

    fn execute(
        &self,
        action: &AgentAction,
        _elements: &[UiElement],
        _speed_percent: u8,
    ) -> Result<Option<(i32, i32)>, String> {
        self.executed.lock().unwrap().push(action.clone());
        Ok(None)
    }

    fn check_risk(&self, action: &AgentAction, target_label: Option<&str>) -> Option<String> {
        is_high_risk_action(action, target_label).then(|| "risk".into())
    }

    fn is_aborted(&self) -> bool {
        self.watchdog.is_aborted()
    }

    fn abort_reason(&self) -> Option<String> {
        self.watchdog.abort_reason()
    }

    fn set_active(&self, active: bool) {
        self.watchdog.set_agent_active(active);
    }

    fn on_status(&self, _status: &AgentStatus) {}
    fn on_step(&self, _step: &StepRecord) {}
    fn on_confirm_request(&self, _req: &ConfirmRequest) {}
    fn on_ripple(&self, _x: i32, _y: i32, _label: Option<&str>) {}
}

fn screen(title: &str, elements: Vec<UiElement>) -> ObservedScreen {
    ObservedScreen {
        width: 2560,
        height: 1600,
        jpeg_base64: "ZmFrZS1qcGVn".into(),
        changed: true,
        foreground_title: title.into(),
        elements,
    }
}

#[tokio::test]
async fn workflow_open_advanced_display_and_bluetooth_read_only() {
    // 1. Open Advanced display and locate refresh rate -> finishes with 0 model calls once visible
    let display_screen = screen(
        "Settings",
        vec![
            UiElement { focused_text_input: false, id: 1, role: "heading".into(), name: "Advanced display".into(), value: None, bounds: [220, 40, 560, 90], ..Default::default() },
            UiElement { focused_text_input: false, id: 2, role: "combo_box".into(), name: "Choose a refresh rate".into(), value: Some("120 Hz".into()), bounds: [220, 260, 560, 310], ..Default::default() },
        ],
    );
    let orch = AgentOrchestrator::new();
    let provider = Arc::new(TrackingProvider::new(vec![], 0));
    let env = Arc::new(RichTestEnv::new(vec![display_screen.clone()], SafetyWatchdog::new(500, 40)));
    let st = orch.run_task(
        "Open Advanced display and locate refresh rate".into(),
        provider.clone(),
        env.clone(),
        "gemini-live".into(),
        "gemini-live-1".into(),
        false,
        80,
        10,
    ).await.unwrap();
    assert_eq!(st.phase, AgentPhase::Done);
    assert_eq!(st.steps_completed, 0);
    assert_eq!(*provider.calls.lock().unwrap(), 0);
    assert_eq!(*provider.end_task_calls.lock().unwrap(), vec![false]);

    // 2. Open Bluetooth settings without changing anything
    let bt_screen = screen(
        "Settings",
        vec![
            UiElement { focused_text_input: false, id: 1, role: "heading".into(), name: "Bluetooth & devices".into(), value: None, bounds: [220, 40, 560, 90], ..Default::default() },
            UiElement { focused_text_input: false, id: 2, role: "checkbox".into(), name: "Bluetooth".into(), value: Some("On".into()), bounds: [220, 140, 560, 200], ..Default::default() },
        ],
    );
    let provider2 = Arc::new(TrackingProvider::new(
        vec![AgentAction::OpenUrl { url: "ms-settings:bluetooth".into() }],
        0,
    ));
    let env2 = Arc::new(RichTestEnv::new(vec![screen("Desktop", vec![]), bt_screen], SafetyWatchdog::new(500, 40)));
    let st2 = orch.run_task(
        "Open Bluetooth settings without changing anything".into(),
        provider2.clone(),
        env2.clone(),
        "gemini-live".into(),
        "gemini-live-1".into(),
        false,
        80,
        10,
    ).await.unwrap();
    assert_eq!(st2.phase, AgentPhase::Done);
    assert_eq!(st2.steps_completed, 1);
    assert_eq!(env2.executed.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn workflow_notepad_types_sentence_exactly_once_and_explorer_navigates() {
    // 3. Notepad: second identical TypeText is blocked and recovered into Done
    let notepad = screen(
        "Untitled - Notepad",
        vec![UiElement { focused_text_input: false, id: 1, role: "edit".into(), name: "Text editor".into(), value: Some("".into()), bounds: [50, 100, 900, 900], ..Default::default() }],
    );
    let notepad_typed = screen(
        "Untitled - Notepad",
        vec![UiElement { focused_text_input: false, id: 1, role: "edit".into(), name: "Text editor".into(), value: Some("Hello OpenFall".into()), bounds: [50, 100, 900, 900], ..Default::default() }],
    );
    let orch = AgentOrchestrator::new();
    let provider = Arc::new(TrackingProvider::new(
        vec![
            AgentAction::TypeText { text: "Hello OpenFall".into(), press_enter: false },
            AgentAction::TypeText { text: "Hello OpenFall".into(), press_enter: false },
            AgentAction::Done { summary: "Typed once.".into() },
            AgentAction::Done { summary: "Verified typed once after recheck.".into() },
        ],
        0,
    ));
    let env = Arc::new(RichTestEnv::new(vec![notepad, notepad_typed], SafetyWatchdog::new(500, 40)));
    let st = orch.run_task(
        "Open Notepad and type Hello OpenFall".into(),
        provider,
        env.clone(),
        "gemini-live".into(),
        "gemini-live-1".into(),
        false,
        80,
        10,
    ).await.unwrap();
    assert_eq!(st.phase, AgentPhase::Done);
    assert_eq!(env.executed.lock().unwrap().len(), 1);

    // 4. File Explorer navigation to Downloads
    let explorer_home = screen(
        "Home - File Explorer",
        vec![UiElement { focused_text_input: false, id: 1, role: "tree_item".into(), name: "Downloads".into(), value: None, bounds: [20, 180, 180, 220], ..Default::default() }],
    );
    let explorer_downloads = screen(
        "Downloads - File Explorer",
        vec![UiElement { focused_text_input: false, id: 1, role: "list_item".into(), name: "notes.txt".into(), value: None, bounds: [220, 180, 600, 220], ..Default::default() }],
    );
    let provider2 = Arc::new(TrackingProvider::new(
        vec![AgentAction::ClickElement { id: 1 }],
        0,
    ));
    let env2 = Arc::new(RichTestEnv::new(vec![explorer_home, explorer_downloads], SafetyWatchdog::new(500, 40)));
    let st2 = orch.run_task(
        "Open Downloads in File Explorer".into(),
        provider2,
        env2.clone(),
        "gemini-live".into(),
        "gemini-live-1".into(),
        false,
        80,
        10,
    ).await.unwrap();
    assert_eq!(st2.phase, AgentPhase::Done);
    assert_eq!(st2.steps_completed, 1);
}

#[tokio::test]
async fn workflow_cancel_during_inference_calls_end_task_aborted_and_executes_nothing() {
    let watchdog = SafetyWatchdog::new(500, 40);
    let orch = Arc::new(AgentOrchestrator::new());
    let provider = Arc::new(TrackingProvider::new(
        vec![AgentAction::ClickElement { id: 1 }],
        400,
    ));
    let env = Arc::new(RichTestEnv::new(
        vec![screen("Desktop", vec![UiElement { focused_text_input: false, id: 1, role: "button".into(), name: "Run".into(), value: None, bounds: [100, 100, 200, 140], ..Default::default() }])],
        watchdog,
    ));

    let orch_stopper = orch.clone();
    let stopper = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(60)).await;
        orch_stopper.stop();
    });

    let st = orch.run_task(
        "Click Run".into(),
        provider.clone(),
        env.clone(),
        "gemini-live".into(),
        "gemini-live-1".into(),
        false,
        80,
        5,
    ).await.unwrap();
    stopper.await.unwrap();

    assert_eq!(st.phase, AgentPhase::Paused);
    assert!(env.executed.lock().unwrap().is_empty());
    assert_eq!(*provider.end_task_calls.lock().unwrap(), vec![true]);

    // Subsequent task starts cleanly with no stale action contamination
    let provider_next = Arc::new(TrackingProvider::new(
        vec![AgentAction::Done { summary: "Clean".into() }],
        0,
    ));
    let st_next = orch.run_task(
        "Open Settings".into(),
        provider_next.clone(),
        Arc::new(RichTestEnv::new(vec![screen("Settings", vec![])], SafetyWatchdog::new(500, 40))),
        "gemini-live".into(),
        "gemini-live-1".into(),
        false,
        80,
        5,
    ).await.unwrap();
    assert_eq!(st_next.phase, AgentPhase::Done);
    assert_eq!(st_next.steps_completed, 0);
    assert_eq!(*provider_next.end_task_calls.lock().unwrap(), vec![false]);
}

#[test]
fn workflow_dpi_scaling_and_pill_repositioning_matrix() {
    for (pill, screen) in [((480u32, 60u32), (1920u32, 1080u32)), ((720, 90), (2560, 1600)), ((960, 120), (3840, 2160))] {
        let moved = openfall_lib::compute_non_overlapping_pill_pos(
            (400, 200, 520, 260),
            (400, 200),
            pill,
            screen,
        );
        assert!(moved.is_some());
        let (x, y) = moved.unwrap();
        assert!(x >= 0 && y >= 0);
        assert!(x + pill.0 as i32 <= screen.0 as i32);
        assert!(y + pill.1 as i32 <= screen.1 as i32);
    }
}

struct ScriptedExecEnv {
    frames: Mutex<VecDeque<ObservedScreen>>,
    fail_once: Mutex<Option<String>>,
    executed: Mutex<Vec<AgentAction>>,
    watchdog: SafetyWatchdog,
}

impl AgentEnvironment for ScriptedExecEnv {
    fn observe(&self) -> Result<ObservedScreen, String> {
        let mut guard = self.frames.lock().unwrap();
        if guard.len() > 1 {
            Ok(guard.pop_front().unwrap())
        } else {
            Ok(guard.front().cloned().expect("at least one frame"))
        }
    }

    fn execute(
        &self,
        action: &AgentAction,
        _elements: &[UiElement],
        _speed_percent: u8,
    ) -> Result<Option<(i32, i32)>, String> {
        if let Some(err) = self.fail_once.lock().unwrap().take() {
            return Err(err);
        }
        self.executed.lock().unwrap().push(action.clone());
        Ok(None)
    }

    fn check_risk(&self, action: &AgentAction, target_label: Option<&str>) -> Option<String> {
        is_high_risk_action(action, target_label).then(|| "risk".into())
    }

    fn is_aborted(&self) -> bool {
        self.watchdog.is_aborted()
    }

    fn abort_reason(&self) -> Option<String> {
        self.watchdog.abort_reason()
    }

    fn set_active(&self, active: bool) {
        self.watchdog.set_agent_active(active);
    }

    fn on_status(&self, _status: &AgentStatus) {}
    fn on_step(&self, _step: &StepRecord) {}
    fn on_confirm_request(&self, _req: &ConfirmRequest) {}
    fn on_ripple(&self, _x: i32, _y: i32, _label: Option<&str>) {}
}

#[tokio::test]
async fn workflow_chrome_profile_gemini_recovers_error_and_labels_clicks() {
    let orch = AgentOrchestrator::new();
    let provider = Arc::new(TrackingProvider::new(
        vec![
            AgentAction::OpenApp { name: "bad & app".into() },
            AgentAction::OpenApp { name: r#"chrome --profile-directory="Outhman Lahdili""#.into() },
            AgentAction::ClickElement { id: 1 },
            AgentAction::Hotkey { keys: vec!["ctrl".into(), "l".into()] },
            AgentAction::TypeText { text: "https://gemini.google.com".into(), press_enter: true },
            AgentAction::TypeText { text: "Which year are we in now?".into(), press_enter: true },
            AgentAction::Done { summary: "Gemini replied: 2026.".into() },
        ],
        0,
    ));
    let env = Arc::new(ScriptedExecEnv {
        frames: Mutex::new(VecDeque::from(vec![
            screen("Desktop", vec![]),
            screen("Desktop", vec![]), // retry observation after failed open_app("bad & app")
            screen(
                "Who's using Chrome?",
                vec![UiElement {
                    focused_text_input: false,
                    id: 1,
                    role: "button".into(),
                    name: "Outhman Lahdili".into(),
                    value: None,
                    bounds: [300, 300, 500, 480],
                    ..Default::default()
                }],
            ),
            screen("New Tab - Google Chrome", vec![]),
            screen("New Tab - Google Chrome", vec![]),
            screen("Google Gemini - Google Chrome", vec![]),
        ])),
        fail_once: Mutex::new(Some("Unsafe or unsupported app name: 'bad & app'".into())),
        executed: Mutex::new(Vec::new()),
        watchdog: SafetyWatchdog::new(500, 40),
    });

    let st = orch
        .run_task(
            "open chrome with outhman lahdili profile and ask gemini which year we're in now".into(),
            provider,
            env.clone(),
            "gemini-live".into(),
            "gemini-live-1".into(),
            false,
            80,
            15,
        )
        .await
        .expect("recoverable validation error should not abort the task");

    assert_eq!(st.phase, AgentPhase::Done);
    assert_eq!(st.last_action, "Gemini replied: 2026.");
    assert_eq!(env.executed.lock().unwrap().len(), 5);
    assert!(
        orch.history()
            .iter()
            .any(|s| s.detail.contains(r#"Click UI element #1 ("Outhman Lahdili")"#)),
        "expected labeled click in history, got: {:?}",
        orch.history()
    );
}

#[tokio::test]
async fn workflow_recovers_unsupported_virtual_key_and_avoids_premature_browser_done() {
    let orch = AgentOrchestrator::new();
    let provider = Arc::new(TrackingProvider::new(
        vec![
            AgentAction::PressKey { key: "page_down".into() },
            AgentAction::PressKey { key: "pagedown".into() },
            AgentAction::Done { summary: "Opened Notepad.".into() },
        ],
        0,
    ));
    let env = Arc::new(ScriptedExecEnv {
        frames: Mutex::new(VecDeque::from(vec![
            // Browser tab mentioning Notepad must NOT short-circuit "open notepad".
            screen("How to fix Notepad - Google Chrome", vec![]),
            screen("How to fix Notepad - Google Chrome", vec![]),
            screen("Untitled - Notepad", vec![]),
        ])),
        fail_once: Mutex::new(Some("Unsupported virtual key: 'page_down'".into())),
        executed: Mutex::new(Vec::new()),
        watchdog: SafetyWatchdog::new(500, 40),
    });

    let st = orch
        .run_task(
            "open notepad".into(),
            provider.clone(),
            env.clone(),
            "gemini-live".into(),
            "gemini-live-1".into(),
            false,
            80,
            10,
        )
        .await
        .expect("unsupported virtual key error should be recoverable");

    assert_eq!(st.phase, AgentPhase::Done);
    assert_eq!(env.executed.lock().unwrap().len(), 1);
    assert_eq!(*provider.calls.lock().unwrap(), 2);
}

#[tokio::test]
async fn workflow_confirm_cancel_notifies_provider_aborted() {
    let orch = Arc::new(AgentOrchestrator::new());
    let provider = Arc::new(TrackingProvider::new(
        vec![AgentAction::ClickElement { id: 2 }],
        0,
    ));
    let env = Arc::new(TestEnv::new(
        vec![("File Explorer", true)],
        SafetyWatchdog::new(500, 40),
    ));
    let responder =
        spawn_confirm_responder(orch.clone(), env.clone(), vec![ConfirmDecision::Cancel]).await;

    let st = orch
        .run_task(
            "Delete folder".into(),
            provider.clone(),
            env.clone(),
            "gemini-live".into(),
            "gemini-live-1".into(),
            true,
            70,
            5,
        )
        .await
        .expect("cancel should finish cleanly");
    responder.await.unwrap();

    assert_eq!(st.phase, AgentPhase::Idle);
    assert_eq!(st.last_action, "Cancelled by user");
    assert_eq!(*provider.end_task_calls.lock().unwrap(), vec![true]);
    assert!(env.executed.lock().unwrap().is_empty());
}
