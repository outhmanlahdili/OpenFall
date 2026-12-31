//! Offline mock-provider agent loop benchmark (ZERO live desktop input, ZERO network).
//!
//! Measures orchestrator overhead, ChangeGate frame diffing, ReadbackVerifier polling,
//! prompt construction, and reports exact baseline vs Next-Gen prompt character/token sizes.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use openfall_lib::agent::{
    AgentAction, AgentEnvironment, AgentOrchestrator, AgentStatus, ConfirmRequest, ObservedScreen,
    ReadbackVerifier, StepRecord, VerificationStatus,
};
use openfall_lib::capture::gate::ChangeGate;
use openfall_lib::providers::prompts::{
    build_live_system_prompt, build_rest_system_prompt, build_user_prompt, CORE_SYSTEM_PROMPT,
};
use openfall_lib::providers::{BoxFuture, ModelRequest, VisionProvider};
use openfall_lib::uia::{EditableKind, UiElement, ValueState};

const BASELINE_REST_SYSTEM_CHARS: usize = 5_216;
const BASELINE_LIVE_SYSTEM_CHARS: usize = 3_805;

struct MockProvider {
    actions: Mutex<VecDeque<AgentAction>>,
}

impl VisionProvider for MockProvider {
    fn next_action<'a>(
        &'a self,
        _req: &'a ModelRequest<'a>,
    ) -> BoxFuture<'a, Result<AgentAction, String>> {
        let action = self
            .actions
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| AgentAction::Done {
                summary: "done".into(),
            });
        Box::pin(async move { Ok(action) })
    }

    fn test_connection<'a>(&'a self) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(async { Ok("ok".into()) })
    }
}

struct MockEnv {
    screen: ObservedScreen,
}

impl AgentEnvironment for MockEnv {
    fn observe(&self) -> Result<ObservedScreen, String> {
        Ok(self.screen.clone())
    }

    fn execute(
        &self,
        _action: &AgentAction,
        _elements: &[UiElement],
        _speed_percent: u8,
    ) -> Result<Option<(i32, i32)>, String> {
        Ok(Some((500, 500)))
    }

    fn check_risk(&self, _action: &AgentAction, _target_label: Option<&str>) -> Option<String> {
        None
    }

    fn is_aborted(&self) -> bool {
        false
    }

    fn abort_reason(&self) -> Option<String> {
        None
    }

    fn set_active(&self, _active: bool) {}
    fn on_status(&self, _status: &AgentStatus) {}
    fn on_step(&self, _step: &StepRecord) {}
    fn on_confirm_request(&self, _req: &ConfirmRequest) {}
    fn on_ripple(&self, _x: i32, _y: i32, _label: Option<&str>) {}
}

fn approx_tokens(chars: usize) -> usize {
    chars.div_ceil(4)
}

#[tokio::main]
async fn main() {
    let profile = if cfg!(debug_assertions) {
        "DEBUG"
    } else {
        "RELEASE"
    };
    println!("=== OpenFall Agent Loop Simulator Benchmark ({profile}) ===");
    println!("Mode: Simulator (offline mock env/provider, zero desktop input, zero network)");

    // 1. Prompt size comparison (Measured exact char counts; token counts estimated at ~4 chars/token)
    let rest_general = build_rest_system_prompt("Open Notepad and type hello", "Desktop");
    let rest_settings = build_rest_system_prompt("Check Bluetooth in Settings", "Settings");
    let rest_paint = build_rest_system_prompt("Draw a house in Paint", "Paint");
    let rest_chrome = build_rest_system_prompt("Open docs in Chrome profile Work", "Google Chrome");
    let live_prompt = build_live_system_prompt();

    println!("\n--- Prompt Size Comparison (Measured chars / est. tokens @ 4 chars/tok) ---");
    println!(
        "CORE_SYSTEM_PROMPT:          {} chars (~{} tok)",
        CORE_SYSTEM_PROMPT.len(),
        approx_tokens(CORE_SYSTEM_PROMPT.len())
    );
    println!(
        "REST general (vs {BASELINE_REST_SYSTEM_CHARS}):     {} chars (~{} tok) [{:+.1}%]",
        rest_general.len(),
        approx_tokens(rest_general.len()),
        ((rest_general.len() as f64 / BASELINE_REST_SYSTEM_CHARS as f64) - 1.0) * 100.0
    );
    println!(
        "REST settings addendum:      {} chars (~{} tok) [{:+.1}%]",
        rest_settings.len(),
        approx_tokens(rest_settings.len()),
        ((rest_settings.len() as f64 / BASELINE_REST_SYSTEM_CHARS as f64) - 1.0) * 100.0
    );
    println!(
        "REST paint addendum:         {} chars (~{} tok) [{:+.1}%]",
        rest_paint.len(),
        approx_tokens(rest_paint.len()),
        ((rest_paint.len() as f64 / BASELINE_REST_SYSTEM_CHARS as f64) - 1.0) * 100.0
    );
    println!(
        "REST browser profile:        {} chars (~{} tok) [{:+.1}%]",
        rest_chrome.len(),
        approx_tokens(rest_chrome.len()),
        ((rest_chrome.len() as f64 / BASELINE_REST_SYSTEM_CHARS as f64) - 1.0) * 100.0
    );
    println!(
        "LIVE system (vs {BASELINE_LIVE_SYSTEM_CHARS}):      {} chars (~{} tok) [{:+.1}%]",
        live_prompt.len(),
        approx_tokens(live_prompt.len()),
        ((live_prompt.len() as f64 / BASELINE_LIVE_SYSTEM_CHARS as f64) - 1.0) * 100.0
    );

    // 2. User prompt build throughput (64 UI elements)
    let elements: Vec<UiElement> = (1..=64)
        .map(|id| UiElement {
            focused_text_input: id == 1,
            id,
            role: if id == 1 { "document".into() } else { "button".into() },
            name: format!("Control {id}"),
            value: if id == 1 { Some(String::new()) } else { None },
            bounds: [10, (id * 12).min(900), 200, (id * 12 + 10).min(920)],
            runtime_id: Some(vec![100, id as i32]),
            value_state: if id == 1 {
                ValueState::KnownEmpty
            } else {
                ValueState::Unavailable
            },
            editable_kind: if id == 1 {
                EditableKind::TextPattern
            } else {
                EditableKind::None
            },
            ..Default::default()
        })
        .collect();
    let req = ModelRequest {
        goal: "Fill control 1",
        screenshot_base64: "",
        screen_width: 1920,
        screen_height: 1080,
        foreground_title: "Simulator Window",
        elements: &elements,
        history: &[],
        stuck_hint: None,
    };
    let t0 = Instant::now();
    let mut prompt_len = 0usize;
    for _ in 0..500 {
        prompt_len = build_user_prompt(&req).len();
    }
    let prompt_us = t0.elapsed().as_secs_f64() * 1_000_000.0 / 500.0;

    // 3. ChangeGate 1280x720 identical fast-path + changed-frame latency
    let w = 1280u32;
    let h = 720u32;
    let frame_a = vec![42u8; (w * h * 3) as usize];
    let mut frame_b = frame_a.clone();
    for px in frame_b[..(w as usize * 80 * 3)].iter_mut() {
        *px = 200;
    }
    let mut gate = ChangeGate::new(1.5);
    let _ = gate.check(w, h, &frame_a);
    let t_same = Instant::now();
    for _ in 0..20 {
        let v = gate.check(w, h, &frame_a);
        assert!(!v.changed);
    }
    let gate_same_ms = t_same.elapsed().as_secs_f64() * 1000.0 / 20.0;
    let t_diff = Instant::now();
    for i in 0..10 {
        let f = if i % 2 == 0 { &frame_b } else { &frame_a };
        let v = gate.check(w, h, f);
        assert!(v.changed);
    }
    let gate_diff_ms = t_diff.elapsed().as_secs_f64() * 1000.0 / 10.0;

    // 4. ReadbackVerifier evaluate_once latency
    let before = ObservedScreen {
        width: 1920,
        height: 1080,
        jpeg_base64: String::new(),
        changed: false,
        foreground_title: "Simulator".into(),
        elements: vec![elements[0].clone()],
    };
    let mut after = before.clone();
    after.elements[0].value = Some("Hello benchmark".into());
    after.elements[0].value_state = ValueState::Known;
    let action = AgentAction::TypeText {
        text: "Hello benchmark".into(),
        press_enter: false,
    };
    let t_rb = Instant::now();
    for _ in 0..1000 {
        let (status, _, _, _) = ReadbackVerifier::evaluate_once(&action, &before, &after);
        assert_eq!(status, VerificationStatus::Verified);
    }
    let readback_us = t_rb.elapsed().as_secs_f64() * 1_000_000.0 / 1000.0;

    // 5. Full orchestrator 5-step simulated run (20 iterations)
    let t_loop = Instant::now();
    let iterations = 20u32;
    let steps_per_run = 5u32;
    for _ in 0..iterations {
        let actions = vec![
            AgentAction::ClickElement { id: 1 },
            AgentAction::ClickElement { id: 2 },
            AgentAction::ClickElement { id: 3 },
            AgentAction::ClickElement { id: 4 },
            AgentAction::Done {
                summary: "Simulated run complete.".into(),
            },
        ];
        let provider = Arc::new(MockProvider {
            actions: Mutex::new(actions.into()),
        });
        let env = Arc::new(MockEnv {
            screen: after.clone(),
        });
        let status = AgentOrchestrator::new()
            .run_task(
                "Simulated 5-step benchmark".into(),
                provider,
                env,
                "mock".into(),
                "mock".into(),
                false,
                100,
                10,
            )
            .await
            .expect("simulated run succeeds");
        assert_eq!(status.steps_completed, steps_per_run - 1);
    }
    let total_loop_ms = t_loop.elapsed().as_secs_f64() * 1000.0;

    println!("\n--- Measured Simulator Timings ---");
    println!("build_user_prompt(64 elems): {prompt_us:.2} us/call ({prompt_len} chars)");
    println!("ChangeGate identical 720p:   {gate_same_ms:.2} ms/frame");
    println!("ChangeGate changed 720p:     {gate_diff_ms:.2} ms/frame");
    println!("ReadbackVerifier eval_once:  {readback_us:.2} us/call");
    println!(
        "Orchestrator 5-step x{iterations}:    {total_loop_ms:.2} ms total ({:.2} ms/run, {:.2} ms/step)",
        total_loop_ms / iterations as f64,
        total_loop_ms / (iterations * steps_per_run) as f64
    );
}
