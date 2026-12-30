use super::{current_timestamp_ms, DoubleEscDetector, MouseTakeoverDetector};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, JoinHandle};
use tracing::{error, info};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, PeekMessageW, PostThreadMessageW, SetWindowsHookExW,
    UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT, LLMHF_INJECTED, MSG, MSLLHOOKSTRUCT, PM_NOREMOVE,
    WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

extern "system" {
    fn GetCurrentThreadId() -> u32;
}

struct HookState {
    abort_flag: Arc<AtomicBool>,
    agent_active: Arc<AtomicBool>,
    abort_reason: Arc<Mutex<Option<String>>>,
    esc_detector: DoubleEscDetector,
    esc_is_down: bool,
    mouse_detector: MouseTakeoverDetector,
}

static HOOK_STATE: Mutex<Option<HookState>> = Mutex::new(None);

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

fn trigger_from_hook(state: &HookState, reason: &'static str) {
    if !state.abort_flag.load(Ordering::SeqCst) {
        if let Ok(mut guard) = state.abort_reason.try_lock() {
            *guard = Some(reason.to_string());
        }
        state.abort_flag.store(true, Ordering::SeqCst);
    }
}

unsafe extern "system" fn keyboard_hook_proc(
    ncode: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if ncode >= 0 && lparam.0 != 0 {
        let msg = wparam.0 as u32;
        let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
        if is_down || is_up {
            let info = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
            if info.vkCode == VK_ESCAPE.0 as u32 {
                if let Ok(mut guard) = HOOK_STATE.try_lock() {
                    if let Some(state) = guard.as_mut() {
                        if is_up {
                            state.esc_is_down = false;
                        } else if !state.esc_is_down {
                            // Ignore auto-repeat WM_KEYDOWN while Esc is held down.
                            state.esc_is_down = true;
                            if state.esc_detector.register_esc(current_timestamp_ms()) {
                                trigger_from_hook(state, "double_esc");
                            }
                        }
                    }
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
        // Ignore synthetic mouse events injected by OpenFall's own SendInput calls.
        if (info.flags & LLMHF_INJECTED) == 0 {
            if let Ok(mut guard) = HOOK_STATE.try_lock() {
                if let Some(state) = guard.as_mut() {
                    let current = (info.pt.x, info.pt.y);
                    let active = state.agent_active.load(Ordering::SeqCst);
                    let aborted = state.abort_flag.load(Ordering::SeqCst);
                    if state
                        .mouse_detector
                        .on_physical_event(current, active, aborted)
                    {
                        trigger_from_hook(state, "mouse_takeover");
                    }
                }
            }
        }
    }
    CallNextHookEx(None, ncode, wparam, lparam)
}

pub(crate) fn reset_mouse_anchor() {
    if let Ok(mut guard) = HOOK_STATE.lock() {
        if let Some(state) = guard.as_mut() {
            state.mouse_detector.reset();
        }
    }
}

pub(crate) fn reset_detectors() {
    if let Ok(mut guard) = HOOK_STATE.lock() {
        if let Some(state) = guard.as_mut() {
            state.esc_detector.reset();
            state.esc_is_down = false;
            state.mouse_detector.reset();
        }
    }
}

pub(crate) fn post_quit(thread_id: u32) {
    unsafe {
        let _ = PostThreadMessageW(thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
    }
}

pub(crate) fn start_hooks(
    double_esc_window_ms: u64,
    mouse_takeover_px: i32,
    abort_flag: Arc<AtomicBool>,
    agent_active: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
    abort_reason: Arc<Mutex<Option<String>>>,
    thread_id_slot: Arc<AtomicU32>,
) -> Result<JoinHandle<()>, String> {
    let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(), String>>(1);

    let handle = thread::Builder::new()
        .name("openfall-safety-hooks".into())
        .spawn(move || {
            {
                let mut guard = match HOOK_STATE.lock() {
                    Ok(g) => g,
                    Err(e) => {
                        let _ = ready_tx.send(Err(format!("Safety hook state lock poisoned: {e}")));
                        running.store(false, Ordering::SeqCst);
                        return;
                    }
                };
                *guard = Some(HookState {
                    abort_flag,
                    agent_active,
                    abort_reason,
                    esc_detector: DoubleEscDetector::new(double_esc_window_ms),
                    esc_is_down: false,
                    mouse_detector: MouseTakeoverDetector::new(mouse_takeover_px),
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
                    if let Ok(mut guard) = HOOK_STATE.lock() {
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
                    if let Ok(mut state) = HOOK_STATE.lock() {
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

            while running.load(Ordering::SeqCst) {
                let res = unsafe { GetMessageW(&mut msg, None, 0, 0) };
                if res.0 <= 0 {
                    break;
                }
            }

            drop(guard);
            if let Ok(mut state) = HOOK_STATE.lock() {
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
