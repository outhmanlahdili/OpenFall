use super::gate::ChangeVerdict;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

const SPINNER_WINDOW_MS: u64 = 1000;
const SPINNER_MIN_REPEATS: usize = 3;
const CHURN_MARGIN_PX: u32 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettleConfig {
    pub quiet_ms: u64,
    pub max_ms: u64,
    pub poll_ms: u64,
}

impl Default for SettleConfig {
    fn default() -> Self {
        Self {
            quiet_ms: 300,
            max_ms: 1000,
            poll_ms: 50,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettleOutcome {
    Settled { elapsed_ms: u64, samples: usize },
    TimedOut { elapsed_ms: u64, samples: usize },
    Aborted { elapsed_ms: u64, samples: usize },
}

fn rect_area(r: (u32, u32, u32, u32)) -> u64 {
    u64::from(r.2) * u64::from(r.3)
}

fn rect_contains_with_margin(outer: (u32, u32, u32, u32), inner: (u32, u32, u32, u32), margin: u32) -> bool {
    let ox0 = outer.0.saturating_sub(margin);
    let oy0 = outer.1.saturating_sub(margin);
    let ox1 = outer.0.saturating_add(outer.2).saturating_add(margin);
    let oy1 = outer.1.saturating_add(outer.3).saturating_add(margin);
    let ix1 = inner.0.saturating_add(inner.2);
    let iy1 = inner.1.saturating_add(inner.3);
    inner.0 >= ox0 && inner.1 >= oy0 && ix1 <= ox1 && iy1 <= oy1
}

fn rect_overlaps(a: (u32, u32, u32, u32), b: (u32, u32, u32, u32), margin: u32) -> bool {
    let ax0 = a.0.saturating_sub(margin);
    let ay0 = a.1.saturating_sub(margin);
    let ax1 = a.0.saturating_add(a.2).saturating_add(margin);
    let ay1 = a.1.saturating_add(a.3).saturating_add(margin);
    let bx1 = b.0.saturating_add(b.2);
    let by1 = b.1.saturating_add(b.3);
    ax0 < bx1 && ax1 > b.0 && ay0 < by1 && ay1 > b.1
}

/// Returns `true` when a changed region looks like an animated spinner:
/// non-empty, `<= 1%` of total frame area, and aspect ratio in `0.5..=2.0`.
pub fn is_spinner_rect(rect: (u32, u32, u32, u32), frame_w: u32, frame_h: u32) -> bool {
    let (_, _, w, h) = rect;
    let area = rect_area(rect);
    let frame_area = u64::from(frame_w) * u64::from(frame_h);
    if area == 0 || frame_area == 0 || w == 0 || h == 0 {
        return false;
    }
    if area.saturating_mul(100) > frame_area {
        return false;
    }
    let w64 = u64::from(w);
    let h64 = u64::from(h);
    w64.saturating_mul(2) >= h64 && w64 <= h64.saturating_mul(2)
}

#[derive(Debug, Default, Clone)]
pub struct ChurnTracker {
    churn_areas: Vec<(u32, u32, u32, u32)>,
    spinner_events: Vec<((u32, u32, u32, u32), u64)>,
}

impl ChurnTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_churn_areas(areas: Vec<(u32, u32, u32, u32)>) -> Self {
        Self {
            churn_areas: areas,
            spinner_events: Vec::new(),
        }
    }

    pub fn churn_areas(&self) -> &[(u32, u32, u32, u32)] {
        &self.churn_areas
    }

    /// Registers a region that was already moving before the action was dispatched
    /// (e.g. video player, live clock, news ticker) so settling ignores it.
    pub fn record_pre_action(&mut self, rect: (u32, u32, u32, u32)) {
        if rect_area(rect) == 0 {
            return;
        }
        if !self.churn_areas.iter().any(|&a| rect_contains_with_margin(a, rect, CHURN_MARGIN_PX)) {
            self.churn_areas.push(rect);
        }
    }

    pub fn is_churn(&self, rect: (u32, u32, u32, u32)) -> bool {
        self.churn_areas
            .iter()
            .any(|&area| rect_contains_with_margin(area, rect, CHURN_MARGIN_PX))
    }

    /// Records a candidate change rect and returns `true` when it qualifies as a
    /// repeating spinner (`<= 1%` area, aspect `0.5..=2.0`, `>= 3` hits within `1 s`).
    pub fn record_and_is_spinner(
        &mut self,
        rect: (u32, u32, u32, u32),
        frame_w: u32,
        frame_h: u32,
        now_ms: u64,
    ) -> bool {
        let cutoff = now_ms.saturating_sub(SPINNER_WINDOW_MS);
        self.spinner_events.retain(|&(_, ts)| ts >= cutoff);

        if !is_spinner_rect(rect, frame_w, frame_h) {
            return false;
        }
        self.spinner_events.push((rect, now_ms));
        let hits = self
            .spinner_events
            .iter()
            .filter(|&&(prev, _)| rect_overlaps(prev, rect, CHURN_MARGIN_PX))
            .count();
        hits >= SPINNER_MIN_REPEATS
    }

    pub fn clear_spinner_history(&mut self) {
        self.spinner_events.clear();
    }
}

/// Returns `true` when `verdict` should be treated as quiet (unchanged, pre-action churn, or spinner).
pub fn should_ignore_change(
    verdict: &ChangeVerdict,
    frame_w: u32,
    frame_h: u32,
    now_ms: u64,
    tracker: &mut ChurnTracker,
) -> bool {
    if !verdict.changed {
        return true;
    }
    if let Some(rect) = verdict.changed_rect {
        if tracker.is_churn(rect) {
            return true;
        }
        if tracker.record_and_is_spinner(rect, frame_w, frame_h, now_ms) {
            return true;
        }
    }
    false
}

/// Deterministic state machine behind [`wait_until_settled`] so timing, churn, and
/// spinner logic can be unit-tested with virtual timestamps and zero real sleeps.
#[derive(Debug, Clone)]
pub struct SettleState {
    config: SettleConfig,
    last_change_ms: u64,
    samples: usize,
}

impl SettleState {
    pub fn new(config: SettleConfig, start_ms: u64) -> Self {
        Self {
            config,
            last_change_ms: start_ms,
            samples: 0,
        }
    }

    pub fn step(
        &mut self,
        verdict: &ChangeVerdict,
        frame_w: u32,
        frame_h: u32,
        elapsed_ms: u64,
        tracker: &mut ChurnTracker,
    ) -> Option<SettleOutcome> {
        self.samples += 1;
        if !should_ignore_change(verdict, frame_w, frame_h, elapsed_ms, tracker) {
            self.last_change_ms = elapsed_ms;
        }
        if elapsed_ms.saturating_sub(self.last_change_ms) >= self.config.quiet_ms {
            return Some(SettleOutcome::Settled {
                elapsed_ms,
                samples: self.samples,
            });
        }
        if elapsed_ms >= self.config.max_ms {
            return Some(SettleOutcome::TimedOut {
                elapsed_ms,
                samples: self.samples,
            });
        }
        None
    }
}

/// Adaptive `ActOrWait` settle loop using an `AtomicBool` abort flag.
pub fn wait_until_settled(
    config: SettleConfig,
    frame_w: u32,
    frame_h: u32,
    tracker: &mut ChurnTracker,
    abort: &AtomicBool,
    sample: impl FnMut() -> ChangeVerdict,
) -> SettleOutcome {
    wait_until_settled_with(
        config,
        frame_w,
        frame_h,
        tracker,
        || abort.load(Ordering::Relaxed),
        sample,
    )
}

/// Adaptive `ActOrWait` settle loop abortable via closure.
pub fn wait_until_settled_with(
    config: SettleConfig,
    frame_w: u32,
    frame_h: u32,
    tracker: &mut ChurnTracker,
    should_abort: impl Fn() -> bool,
    mut sample: impl FnMut() -> ChangeVerdict,
) -> SettleOutcome {
    let started = Instant::now();
    let mut state = SettleState::new(config, 0);
    let poll = Duration::from_millis(config.poll_ms.max(1));

    loop {
        if should_abort() {
            return SettleOutcome::Aborted {
                elapsed_ms: started.elapsed().as_millis() as u64,
                samples: state.samples,
            };
        }
        let verdict = sample();
        let elapsed_ms = started.elapsed().as_millis() as u64;
        if let Some(outcome) = state.step(&verdict, frame_w, frame_h, elapsed_ms, tracker) {
            return outcome;
        }
        let remaining = config.max_ms.saturating_sub(elapsed_ms);
        if remaining == 0 {
            return SettleOutcome::TimedOut {
                elapsed_ms,
                samples: state.samples,
            };
        }
        thread::sleep(poll.min(Duration::from_millis(remaining)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quiet_verdict() -> ChangeVerdict {
        ChangeVerdict {
            changed: false,
            score: 0.0,
            changed_rect: None,
        }
    }

    fn rect_verdict(rect: (u32, u32, u32, u32)) -> ChangeVerdict {
        ChangeVerdict {
            changed: true,
            score: 10.0,
            changed_rect: Some(rect),
        }
    }

    #[test]
    fn default_config_matches_spec() {
        let cfg = SettleConfig::default();
        assert_eq!(cfg.quiet_ms, 300);
        assert_eq!(cfg.max_ms, 1000);
        assert_eq!(cfg.poll_ms, 50);
    }

    #[test]
    fn churn_suppression_ignores_pre_action_moving_region() {
        let mut tracker = ChurnTracker::new();
        tracker.record_pre_action((10, 10, 120, 80));

        let mut state = SettleState::new(SettleConfig::default(), 0);
        // Continuous animation inside pre-action churn area stays quiet and settles at 300ms.
        for t in (50..=250).step_by(50) {
            assert_eq!(state.step(&rect_verdict((15, 15, 100, 60)), 1024, 576, t, &mut tracker), None);
        }
        assert_eq!(
            state.step(&rect_verdict((12, 12, 110, 70)), 1024, 576, 300, &mut tracker),
            Some(SettleOutcome::Settled { elapsed_ms: 300, samples: 6 })
        );

        // A change outside the churn area resets the quiet timer.
        let mut state2 = SettleState::new(SettleConfig::default(), 0);
        assert_eq!(state2.step(&rect_verdict((400, 200, 80, 40)), 1024, 576, 200, &mut tracker), None);
        assert_eq!(state2.step(&quiet_verdict(), 1024, 576, 450, &mut tracker), None);
        assert_eq!(
            state2.step(&quiet_verdict(), 1024, 576, 500, &mut tracker),
            Some(SettleOutcome::Settled { elapsed_ms: 500, samples: 3 })
        );
    }

    #[test]
    fn spinner_detection_checks_area_aspect_and_repeat_count() {
        // 1024x576 = 589_824 px; 1% = 5_898 px.
        assert!(is_spinner_rect((100, 100, 24, 24), 1024, 576)); // 576 px, aspect 1.0
        assert!(is_spinner_rect((100, 100, 20, 40), 1024, 576)); // 800 px, aspect 0.5
        assert!(is_spinner_rect((100, 100, 40, 20), 1024, 576)); // 800 px, aspect 2.0
        assert!(!is_spinner_rect((100, 100, 100, 100), 1024, 576)); // 10_000 px > 1%
        assert!(!is_spinner_rect((100, 100, 60, 10), 1024, 576)); // aspect 6.0 > 2.0

        let mut tracker = ChurnTracker::new();
        let spinner = (500, 300, 20, 20);
        // First 2 hits count as real changes; 3rd within 1s triggers spinner suppression.
        assert!(!tracker.record_and_is_spinner(spinner, 1024, 576, 100));
        assert!(!tracker.record_and_is_spinner(spinner, 1024, 576, 300));
        assert!(tracker.record_and_is_spinner(spinner, 1024, 576, 500));

        // After 1s window expires, old events are pruned.
        assert!(!tracker.record_and_is_spinner(spinner, 1024, 576, 1600));
    }

    #[test]
    fn settle_state_times_out_on_persistent_large_changes() {
        let mut tracker = ChurnTracker::new();
        let mut state = SettleState::new(SettleConfig::default(), 0);
        for t in (100..=900).step_by(100) {
            assert_eq!(
                state.step(&rect_verdict((0, 0, 500, 300)), 1024, 576, t, &mut tracker),
                None
            );
        }
        assert_eq!(
            state.step(&rect_verdict((0, 0, 500, 300)), 1024, 576, 1000, &mut tracker),
            Some(SettleOutcome::TimedOut { elapsed_ms: 1000, samples: 10 })
        );
    }

    #[test]
    fn wait_until_settled_aborts_immediately_without_sleeping() {
        let abort = AtomicBool::new(true);
        let mut tracker = ChurnTracker::new();
        let mut calls = 0usize;
        let outcome = wait_until_settled(
            SettleConfig::default(),
            1024,
            576,
            &mut tracker,
            &abort,
            || {
                calls += 1;
                quiet_verdict()
            },
        );
        assert!(matches!(outcome, SettleOutcome::Aborted { samples: 0, .. }));
        assert_eq!(calls, 0);
    }
}
