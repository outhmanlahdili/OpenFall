use super::{current_timestamp_ms, exceeds_distance, handle_hook_thread_exit};
use crate::input::OPENFALL_EVENT_TAG;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use tracing::{error, info};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, PeekMessageW, PostThreadMessageW, SetWindowsHookExW,
    UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT, PM_NOREMOVE, WH_KEYBOARD_LL,
    WH_MOUSE_LL, WM_KEYDOWN, WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

extern "system" {
    fn GetCurrentThreadId() -> u32;
}

// Hot-path hook state stored exclusively in lock-free atomics so emergency Esc
// presses and physical mouse takeovers are never dropped under lock contention.
static USER_INPUT_COUNT: AtomicU64 = AtomicU64::new(0);
static ACTIVE_LOST: AtomicBool = AtomicBool::new(false);
static ABORT_REQUESTED: AtomicBool = AtomicBool::new(false);
static AGENT_ACTIVE: AtomicBool = AtomicBool::new(false);
static ESC_IS_DOWN: AtomicBool = AtomicBool::new(false);
// Stores `timestamp_ms + 1`, with `0` meaning "no previous Esc press".
static LAST_ESC_MS_PLUS_1: AtomicU64 = AtomicU64::new(0);
static DOUBLE_ESC_WINDOW_MS: AtomicU64 = AtomicU64::new(500);
static MOUSE_TAKEOVER_PX: AtomicI32 = AtomicI32::new(40);
static MOUSE_ANCHOR_SET: AtomicBool = AtomicBool::new(false);
static MOUSE_ANCHOR_POS: AtomicU64 = AtomicU64::new(0);

static ABORT_NOTIFY: OnceLock<Arc<tokio::sync::Notify>> = OnceLock::new();

struct HookTargets {
    abort_flag: Arc<AtomicBool>,
    agent_active: Arc<AtomicBool>,
    abort_reason: Arc<Mutex<Option<String>>>,
}

static HOOK_TARGETS: OnceLock<Mutex<Option<HookTargets>>> = OnceLock::new();

fn targets_slot() -> &'static Mutex<Option<HookTargets>> {
    HOOK_TARGETS.get_or_init(|| Mutex::new(None))
}

/// Monotonic counter of non-OpenFall keyboard and mouse events observed by the hooks.
pub fn user_input_count() -> u64 {
    USER_INPUT_COUNT.load(Ordering::Relaxed)
}

/// Returns `true` if the safety hook thread exited unexpectedly while armed.
pub fn hook_active_lost() -> bool {
    ACTIVE_LOST.load(Ordering::SeqCst)
}

/// Returns the process-wide wakeup handle signalled immediately on emergency abort.
pub fn abort_notify() -> Arc<tokio::sync::Notify> {
    Arc::clone(ABORT_NOTIFY.get_or_init(|| Arc::new(tokio::sync::Notify::new())))
}

pub(crate) fn signal_abort() {
    ABORT_REQUESTED.store(true, Ordering::SeqCst);
    abort_notify().notify_waiters();
}

struct HookGuard {
    kb_hook: Option<HHOOK>,
    mouse_hook: Option<HHOOK>,
}

impl Drop for HookGuard {
    fn drop(&mut self) {
        unsafe {
            if let Some(h) = self.kb_hook.take() {
                let _ = UnhookWindowsHookEx(h);
            }
            if let Some(h) = self.mouse_hook.take() {
                let _ = UnhookWindowsHookEx(h);
            }
        }
    }
}

struct DoneSignal(Option<mpsc::SyncSender<()>>);

impl Drop for DoneSignal {
    fn drop(&mut self) {
        if let Some(tx) = self.0.take() {
            let _ = tx.try_send(());
        }
    }
}

fn pack_point(x: i32, y: i32) -> u64 {
    ((x as u32 as u64) << 32) | (y as u32 as u64)
}

fn unpack_point(packed: u64) -> (i32, i32) {
    ((packed >> 32) as u32 as i32, (packed & 0xFFFF_FFFF) as u32 as i32)
}

fn trigger_from_hook(reason: &'static str) {
    if ABORT_REQUESTED
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }
    if let Ok(guard) = targets_slot().try_lock() {
        if let Some(targets) = guard.as_ref() {
            if let Ok(mut reason_guard) = targets.abort_reason.try_lock() {
                if reason_guard.is_none() {
                    *reason_guard = Some(reason.to_string());
                }
            }
            targets.abort_flag.store(true, Ordering::SeqCst);
        }
    }
    abort_notify().notify_waiters();
}

fn record_esc_press(now_ms: u64) -> bool {
    let window_ms = DOUBLE_ESC_WINDOW_MS.load(Ordering::Relaxed);
    let stored_now = now_ms.saturating_add(1);
    let prev = LAST_ESC_MS_PLUS_1.swap(stored_now, Ordering::AcqRel);
    if prev != 0 {
        let prev_ms = prev - 1;
        if now_ms >= prev_ms && now_ms - prev_ms <= window_ms {
            LAST_ESC_MS_PLUS_1.store(0, Ordering::Release);
            return true;
        }
    }
    false
}

unsafe extern "system" fn keyboard_hook_proc(
    ncode: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if ncode >= 0 && lparam.0 != 0 {
        let info = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        // Skip only OpenFall's own tagged synthetic events; foreign injected
        // and physical human key presses both count as user input.
        if info.dwExtraInfo != OPENFALL_EVENT_TAG {
            let msg = wparam.0 as u32;
            let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
            let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
            if is_down {
                USER_INPUT_COUNT.fetch_add(1, Ordering::Relaxed);
            }
            if (is_down || is_up) && info.vkCode == VK_ESCAPE.0 as u32 {
                if is_up {
                    ESC_IS_DOWN.store(false, Ordering::Release);
                } else if !ESC_IS_DOWN.swap(true, Ordering::AcqRel)
                    && record_esc_press(current_timestamp_ms())
                {
                    trigger_from_hook("double_esc");
                }
            }
        }
    }
    CallNextHookEx(None, ncode, wparam, lparam)
}

unsafe extern "system" fn mouse_hook_proc(
    ncode: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if ncode >= 0 && lparam.0 != 0 {
        let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
        // Skip only OpenFall's own tagged synthetic events; third-party injected
        // and physical mouse movement both trigger takeover protection.
        if info.dwExtraInfo != OPENFALL_EVENT_TAG {
            USER_INPUT_COUNT.fetch_add(1, Ordering::Relaxed);
            let active = AGENT_ACTIVE.load(Ordering::Acquire);
            let aborted = ABORT_REQUESTED.load(Ordering::Acquire);
            if !active || aborted {
                MOUSE_ANCHOR_SET.store(false, Ordering::Release);
            } else {
                let current = (info.pt.x, info.pt.y);
                let packed = pack_point(current.0, current.1);
                if !MOUSE_ANCHOR_SET.load(Ordering::Acquire) {
                    MOUSE_ANCHOR_POS.store(packed, Ordering::Release);
                    MOUSE_ANCHOR_SET.store(true, Ordering::Release);
                } else {
                    let anchor = unpack_point(MOUSE_ANCHOR_POS.load(Ordering::Acquire));
                    let threshold = MOUSE_TAKEOVER_PX.load(Ordering::Relaxed);
                    if exceeds_distance(anchor, current, threshold) {
                        MOUSE_ANCHOR_SET.store(false, Ordering::Release);
                        trigger_from_hook("mouse_takeover");
                    }
                }
            }
        }
    }
    CallNextHookEx(None, ncode, wparam, lparam)
}

pub(crate) fn set_agent_active(active: bool) {
    AGENT_ACTIVE.store(active, Ordering::Release);
    MOUSE_ANCHOR_SET.store(false, Ordering::Release);
    if let Ok(guard) = targets_slot().try_lock() {
        if let Some(targets) = guard.as_ref() {
            targets.agent_active.store(active, Ordering::SeqCst);
        }
    }
}

pub(crate) fn reset_detectors() {
    LAST_ESC_MS_PLUS_1.store(0, Ordering::Release);
    ESC_IS_DOWN.store(false, Ordering::Release);
    MOUSE_ANCHOR_SET.store(false, Ordering::Release);
    ABORT_REQUESTED.store(false, Ordering::SeqCst);
    ACTIVE_LOST.store(false, Ordering::SeqCst);
}

pub(crate) fn post_quit(thread_id: u32) {
    unsafe {
        let _ = PostThreadMessageW(thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn start_hooks(
    double_esc_window_ms: u64,
    mouse_takeover_px: i32,
    abort_flag: Arc<AtomicBool>,
    agent_active: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
    abort_reason: Arc<Mutex<Option<String>>>,
    thread_id_slot: Arc<AtomicU32>,
    done_tx: mpsc::SyncSender<()>,
) -> Result<JoinHandle<()>, String> {
    let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(), String>>(1);

    let handle = thread::Builder::new()
        .name("openfall-safety-hooks".into())
        .spawn(move || {
            let _done_signal = DoneSignal(Some(done_tx));

            DOUBLE_ESC_WINDOW_MS.store(double_esc_window_ms, Ordering::Relaxed);
            MOUSE_TAKEOVER_PX.store(mouse_takeover_px, Ordering::Relaxed);
            reset_detectors();
            AGENT_ACTIVE.store(agent_active.load(Ordering::SeqCst), Ordering::Release);

            {
                let mut guard = match targets_slot().lock() {
                    Ok(g) => g,
                    Err(e) => {
                        let _ = ready_tx.send(Err(format!("Safety hook state lock poisoned: {e}")));
                        running.store(false, Ordering::SeqCst);
                        return;
                    }
                };
                *guard = Some(HookTargets {
                    abort_flag: Arc::clone(&abort_flag),
                    agent_active: Arc::clone(&agent_active),
                    abort_reason: Arc::clone(&abort_reason),
                });
            }

            let tid = unsafe { GetCurrentThreadId() };
            thread_id_slot.store(tid, Ordering::SeqCst);

            let kb_hook = match unsafe {
                SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook_proc), None, 0)
            } {
                Ok(h) => h,
                Err(e) => {
                    error!("Failed to install WH_KEYBOARD_LL hook: {e}");
                    if let Ok(mut guard) = targets_slot().lock() {
                        *guard = None;
                    }
                    thread_id_slot.store(0, Ordering::SeqCst);
                    running.store(false, Ordering::SeqCst);
                    let _ = ready_tx.send(Err(format!("SetWindowsHookExW(WH_KEYBOARD_LL) failed: {e}")));
                    return;
                }
            };

            let mut guard = HookGuard {
                kb_hook: Some(kb_hook),
                mouse_hook: None,
            };

            let mouse_hook = match unsafe {
                SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook_proc), None, 0)
            } {
                Ok(h) => h,
                Err(e) => {
                    error!("Failed to install WH_MOUSE_LL hook: {e}");
                    drop(guard);
                    if let Ok(mut state) = targets_slot().lock() {
                        *state = None;
                    }
                    thread_id_slot.store(0, Ordering::SeqCst);
                    running.store(false, Ordering::SeqCst);
                    let _ = ready_tx.send(Err(format!("SetWindowsHookExW(WH_MOUSE_LL) failed: {e}")));
                    return;
                }
            };
            guard.mouse_hook = Some(mouse_hook);

            let mut msg = MSG::default();
            // Ensure this thread's Win32 message queue exists before signaling ready,
            // so an immediate `stop()` calling PostThreadMessageW(WM_QUIT) is never lost.
            unsafe {
                let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
            }

            info!("Safety watchdog hooks installed (thread {tid})");
            let _ = ready_tx.send(Ok(()));

            let mut unexpected_exit = false;
            while running.load(Ordering::SeqCst) {
                let res = unsafe { GetMessageW(&mut msg, None, 0, 0) };
                if res.0 == 0 {
                    if running.load(Ordering::SeqCst) {
                        error!("Safety watchdog hook thread received unexpected WM_QUIT while armed");
                        unexpected_exit = true;
                    }
                    break;
                }
                if res.0 == -1 {
                    error!("GetMessageW returned -1 in safety watchdog hook thread");
                    unexpected_exit = true;
                    break;
                }
            }

            if unexpected_exit || running.load(Ordering::SeqCst) {
                handle_hook_thread_exit(
                    true,
                    &ACTIVE_LOST,
                    &ABORT_REQUESTED,
                    &abort_flag,
                    &abort_reason,
                    &abort_notify(),
                );
            }

            drop(guard);
            if let Ok(mut state) = targets_slot().lock() {
                *state = None;
            }
            thread_id_slot.store(0, Ordering::SeqCst);
            running.store(false, Ordering::SeqCst);
            info!("Safety watchdog hooks uninstalled");
        })
        .map_err(|e| format!("Failed to spawn safety hook thread: {e}"))?;

    match ready_rx.recv() {
        Ok(Ok(())) => Ok(handle),
        Ok(Err(err)) => {
            let _ = handle.join();
            Err(err)
        }
        Err(_) => {
            let _ = handle.join();
            Err("Safety hook thread exited unexpectedly during initialization".into())
        }
    }
}
