use super::{
    has_shell_metachar, is_extended_vk, is_window_eligible_for_maximize, lerp_cursor_path,
    parse_virtual_key, physical_to_absolute_mouse, plan_type_text_events, resolve_app_target,
    send_input_uipi_error, speed_to_motion_params, validate_open_url, MouseButton, TextKeyEvent,
    OPENFALL_EVENT_TAG,
};
use std::env;
use std::fs;
use std::mem::size_of;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::Duration;
use windows::Win32::Foundation::{GetLastError, POINT};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT,
    KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE,
    MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN,
    MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
    MOUSEEVENTF_WHEEL, MOUSEINPUT, MOUSE_EVENT_FLAGS, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetForegroundWindow, GetSystemMetrics, GetWindowLongW, GetWindowTextLengthW,
    GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, ShowWindow,
    GWL_STYLE, SM_CXSCREEN, SM_CYSCREEN, SW_MAXIMIZE, WS_MAXIMIZEBOX,
};

const UNICODE_BATCH_EVENTS: usize = 64;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn send_inputs(inputs: &[INPUT]) -> Result<(), String> {
    if inputs.is_empty() {
        return Ok(());
    }
    let sent = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
    if sent as usize != inputs.len() {
        let last_err = unsafe { GetLastError().0 };
        return Err(send_input_uipi_error(sent, inputs.len(), last_err));
    }
    Ok(())
}

pub(crate) fn is_user_modifier_held() -> bool {
    // Check generic + left/right Ctrl, Alt, Shift, and Win keys.
    const MOD_VKS: [i32; 11] = [
        0x11, 0xA2, 0xA3, // Ctrl, LCtrl, RCtrl
        0x12, 0xA4, 0xA5, // Alt, LAlt, RAlt
        0x10, 0xA0, 0xA1, // Shift, LShift, RShift
        0x5B, 0x5C,       // LWin, RWin
    ];
    MOD_VKS
        .iter()
        .any(|&vk| unsafe { GetAsyncKeyState(vk) } < 0)
}

fn mouse_input(flags: MOUSE_EVENT_FLAGS, mouse_data: u32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: mouse_data,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: OPENFALL_EVENT_TAG,
            },
        },
    }
}

fn key_input(vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: OPENFALL_EVENT_TAG,
            },
        },
    }
}

fn button_flags(button: MouseButton) -> (MOUSE_EVENT_FLAGS, MOUSE_EVENT_FLAGS) {
    match button {
        MouseButton::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        MouseButton::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
        MouseButton::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
    }
}

fn key_flags_for_vk(vk: u16, key_up: bool) -> KEYBD_EVENT_FLAGS {
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if is_extended_vk(vk) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if key_up {
        flags |= KEYEVENTF_KEYUP;
    }
    flags
}

pub(crate) fn get_cursor_pos() -> Result<(i32, i32), String> {
    let mut pt = POINT::default();
    unsafe { GetCursorPos(&mut pt) }.map_err(|e| format!("GetCursorPos failed: {e}"))?;
    Ok((pt.x, pt.y))
}

fn mouse_move_absolute(x: i32, y: i32, screen_w: u32, screen_h: u32) -> INPUT {
    let (dx, dy) = physical_to_absolute_mouse(x, y, screen_w, screen_h);
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: 0,
                dwFlags: MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE,
                time: 0,
                dwExtraInfo: OPENFALL_EVENT_TAG,
            },
        },
    }
}

pub(crate) fn move_mouse_smooth(x: i32, y: i32, speed_percent: u8) -> Result<(), String> {
    let start = get_cursor_pos()?;
    if start == (x, y) {
        return Ok(());
    }
    let (screen_w, screen_h) = unsafe {
        (
            GetSystemMetrics(SM_CXSCREEN).max(0) as u32,
            GetSystemMetrics(SM_CYSCREEN).max(0) as u32,
        )
    };
    let (steps, delay_ms) = speed_to_motion_params(speed_percent);
    let distance = start.0.abs_diff(x).max(start.1.abs_diff(y));
    let steps = steps.min(distance.div_ceil(48).max(1));
    let path = lerp_cursor_path(start, (x, y), steps);
    let step_delay = Duration::from_millis(delay_ms);

    // Use SendInput so Windows marks the motion with LLMHF_INJECTED, allowing
    // WH_MOUSE_LL to distinguish OpenFall moves from human mouse takeover.
    for (index, (px, py)) in path.into_iter().enumerate() {
        if index > 0 {
            thread::sleep(step_delay);
        }
        send_inputs(&[mouse_move_absolute(px, py, screen_w, screen_h)])?;
    }
    Ok(())
}

pub(crate) fn click(
    x: i32,
    y: i32,
    button: MouseButton,
    double: bool,
    speed_percent: u8,
) -> Result<(), String> {
    move_mouse_smooth(x, y, speed_percent)?;
    click_at_cursor(x, y, button, double)
}

pub(crate) fn click_at_cursor(
    x: i32,
    y: i32,
    button: MouseButton,
    double: bool,
) -> Result<(), String> {
    if get_cursor_pos()? != (x, y) {
        return Err("Cursor moved away from the click target. Click cancelled.".into());
    }
    let (down, up) = button_flags(button);
    let click_count = if double { 2 } else { 1 };

    for i in 0..click_count {
        if i > 0 && get_cursor_pos()? != (x, y) {
            return Err("Cursor moved after the first click. Double-click cancelled.".into());
        }
        send_inputs(&[mouse_input(down, 0), mouse_input(up, 0)])?;
        if i + 1 < click_count {
            thread::sleep(Duration::from_millis(45));
        }
    }
    Ok(())
}

struct MouseButtonGuard {
    active: bool,
    up_flag: MOUSE_EVENT_FLAGS,
}

impl MouseButtonGuard {
    fn release(&mut self) -> Result<(), String> {
        if !self.active {
            return Ok(());
        }
        self.active = false;
        send_inputs(&[mouse_input(self.up_flag, 0)])
    }
}

impl Drop for MouseButtonGuard {
    fn drop(&mut self) {
        if self.active {
            self.active = false;
            let _ = send_inputs(&[mouse_input(self.up_flag, 0)]);
        }
    }
}

struct ModifierGuard<'a> {
    modifiers: &'a [u16],
    active: bool,
}

impl ModifierGuard<'_> {
    fn release(&mut self) -> Result<(), String> {
        if !self.active || self.modifiers.is_empty() {
            self.active = false;
            return Ok(());
        }
        self.active = false;
        release_vk_sequence(self.modifiers)
    }
}

impl Drop for ModifierGuard<'_> {
    fn drop(&mut self) {
        if self.active && !self.modifiers.is_empty() {
            self.active = false;
            let _ = release_vk_sequence(self.modifiers);
        }
    }
}

fn release_vk_sequence(modifiers: &[u16]) -> Result<(), String> {
    let ups: Vec<INPUT> = modifiers
        .iter()
        .rev()
        .map(|&vk| key_input(vk, 0, key_flags_for_vk(vk, true)))
        .collect();
    if send_inputs(&ups).is_ok() {
        return Ok(());
    }
    // If batch release failed, attempt releasing each modifier individually so
    // one rejected key never leaves the others stuck down.
    let mut first_err: Option<String> = None;
    for &vk in modifiers.iter().rev() {
        if let Err(err) = send_inputs(&[key_input(vk, 0, key_flags_for_vk(vk, true))]) {
            if first_err.is_none() {
                first_err = Some(err);
            }
        }
    }
    match first_err {
        Some(err) => Err(err),
        None => Ok(()),
    }
}

pub(crate) fn drag(
    from_x: i32,
    from_y: i32,
    to_x: i32,
    to_y: i32,
    speed_percent: u8,
) -> Result<(), String> {
    move_mouse_smooth(from_x, from_y, speed_percent)?;
    if get_cursor_pos()? != (from_x, from_y) {
        return Err("Cursor moved away from the drag origin. Drag cancelled.".into());
    }
    send_inputs(&[mouse_input(MOUSEEVENTF_LEFTDOWN, 0)])?;
    let mut guard = MouseButtonGuard {
        active: true,
        up_flag: MOUSEEVENTF_LEFTUP,
    };
    thread::sleep(Duration::from_millis(30));

    let move_result = move_mouse_smooth(to_x, to_y, speed_percent);
    thread::sleep(Duration::from_millis(20));
    let up_result = guard.release();

    move_result.and(up_result)
}

pub(crate) fn scroll(delta_y: i32) -> Result<(), String> {
    if delta_y == 0 {
        return Ok(());
    }
    send_inputs(&[mouse_input(MOUSEEVENTF_WHEEL, delta_y as u32)])
}

/// Sends all key events for a single grapheme cluster atomically (falling back
/// to event-boundary batches only if an unusually long combining sequence exceeds
/// `UNICODE_BATCH_EVENTS`).
pub(crate) fn send_text_cluster(cluster: &str) -> Result<(), String> {
    if cluster.is_empty() {
        return Ok(());
    }
    let mut batch = Vec::with_capacity(UNICODE_BATCH_EVENTS);
    for event in plan_type_text_events(cluster) {
        let needed = event.input_event_count();
        if !batch.is_empty() && batch.len() + needed > UNICODE_BATCH_EVENTS {
            send_inputs(&batch)?;
            batch.clear();
        }
        match event {
            TextKeyEvent::Vk(vk) => {
                batch.push(key_input(vk, 0, key_flags_for_vk(vk, false)));
                batch.push(key_input(vk, 0, key_flags_for_vk(vk, true)));
            }
            TextKeyEvent::UnicodeUnits(units, len) => {
                for &unit in &units[..len] {
                    batch.push(key_input(0, unit, KEYEVENTF_UNICODE));
                    batch.push(key_input(0, unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
                }
            }
        }
    }
    if !batch.is_empty() {
        send_inputs(&batch)?;
    }
    Ok(())
}

pub(crate) fn type_text(text: &str) -> Result<(), String> {
    send_text_cluster(text)
}

pub(crate) fn press_key(key_name: &str) -> Result<(), String> {
    let vk = parse_virtual_key(key_name)
        .ok_or_else(|| format!("Unsupported virtual key: '{key_name}'"))?;
    send_inputs(&[
        key_input(vk, 0, key_flags_for_vk(vk, false)),
        key_input(vk, 0, key_flags_for_vk(vk, true)),
    ])
}

pub(crate) fn hotkey(keys: &[String]) -> Result<(), String> {
    if keys.is_empty() {
        return Err("Hotkey requires at least one key".into());
    }
    // Keep Win+Up idempotent: raw Win+Up on an already-maximized Windows 11
    // window snaps it into the top half and triggers Snap Assist.
    if super::is_win_up_maximize_hotkey(keys) {
        let _ = maximize_foreground_if_resizable();
        return Ok(());
    }
    let mut vks = Vec::with_capacity(keys.len());
    for key in keys {
        let vk = parse_virtual_key(key)
            .ok_or_else(|| format!("Unsupported virtual key in hotkey: '{key}'"))?;
        vks.push(vk);
    }

    let (last, raw_modifiers) = vks
        .split_last()
        .ok_or_else(|| "Hotkey requires at least one key".to_string())?;

    let mut modifiers = Vec::with_capacity(raw_modifiers.len());
    for &vk in raw_modifiers {
        if !modifiers.contains(&vk) {
            modifiers.push(vk);
        }
    }

    let mut mod_guard = ModifierGuard {
        modifiers: &modifiers,
        active: false,
    };

    if !modifiers.is_empty() {
        mod_guard.active = true;
        let downs: Vec<INPUT> = modifiers
            .iter()
            .map(|&vk| key_input(vk, 0, key_flags_for_vk(vk, false)))
            .collect();
        if let Err(down_err) = send_inputs(&downs) {
            let _ = mod_guard.release();
            return Err(down_err);
        }
        thread::sleep(Duration::from_millis(12));
    }

    let tap_res = send_inputs(&[
        key_input(*last, 0, key_flags_for_vk(*last, false)),
        key_input(*last, 0, key_flags_for_vk(*last, true)),
    ]);

    if !modifiers.is_empty() {
        thread::sleep(Duration::from_millis(12));
        let up_res = mod_guard.release();
        return tap_res.and(up_res);
    }

    tap_res
}

fn parse_version_dir(name: &str) -> Option<Vec<u32>> {
    let rest = name.strip_prefix("app-")?;
    let parts = rest
        .split('.')
        .map(|p| p.parse::<u32>().ok())
        .collect::<Option<Vec<u32>>>()?;
    (!parts.is_empty()).then_some(parts)
}

fn find_latest_discord_exe(local_app_data: &Path) -> Option<PathBuf> {
    let discord_root = local_app_data.join("Discord");
    let entries = fs::read_dir(&discord_root).ok()?;
    let mut best: Option<(Vec<u32>, PathBuf)> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(name) = entry.file_name().into_string().ok() else {
            continue;
        };
        let Some(ver) = parse_version_dir(&name) else {
            continue;
        };
        let exe = path.join("Discord.exe");
        if exe.is_file() && best.as_ref().is_none_or(|(b, _)| ver > *b) {
            best = Some((ver, exe));
        }
    }
    best.map(|(_, exe)| exe)
}

pub(crate) fn find_installed_app_exe(app_key: &str) -> Option<PathBuf> {
    let pf = env::var_os("ProgramFiles").map(PathBuf::from);
    let pf86 = env::var_os("ProgramFiles(x86)").map(PathBuf::from);
    let local = env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let roaming = env::var_os("APPDATA").map(PathBuf::from);

    let key = app_key.trim().to_ascii_lowercase();
    let mut candidates: Vec<PathBuf> = Vec::new();
    match key.as_str() {
        "chrome" | "google chrome" | "chrome.exe" => {
            for base in [pf.as_deref(), pf86.as_deref(), local.as_deref()].into_iter().flatten() {
                candidates.push(base.join(r"Google\Chrome\Application\chrome.exe"));
            }
        }
        "edge" | "microsoft edge" | "msedge.exe" => {
            for base in [pf86.as_deref(), pf.as_deref()].into_iter().flatten() {
                candidates.push(base.join(r"Microsoft\Edge\Application\msedge.exe"));
            }
        }
        "firefox" | "firefox.exe" => {
            for base in [pf.as_deref(), pf86.as_deref()].into_iter().flatten() {
                candidates.push(base.join(r"Mozilla Firefox\firefox.exe"));
            }
        }
        "vscode" | "vs code" | "visual studio code" | "code" | "code.exe" => {
            if let Some(base) = local.as_deref() {
                candidates.push(base.join(r"Programs\Microsoft VS Code\Code.exe"));
                candidates.push(base.join(r"Microsoft\WindowsApps\code.exe"));
            }
            for base in [pf.as_deref(), pf86.as_deref()].into_iter().flatten() {
                candidates.push(base.join(r"Microsoft VS Code\Code.exe"));
            }
        }
        "discord" | "discord:" => {
            if let Some(base) = local.as_deref() {
                if let Some(exe) = find_latest_discord_exe(base) {
                    return Some(exe);
                }
            }
        }
        "spotify" | "spotify:" => {
            if let Some(base) = roaming.as_deref() {
                candidates.push(base.join(r"Spotify\Spotify.exe"));
            }
            if let Some(base) = local.as_deref() {
                candidates.push(base.join(r"Microsoft\WindowsApps\Spotify.exe"));
            }
        }
        "word" | "microsoft word" | "winword.exe" => {
            for base in [pf.as_deref(), pf86.as_deref()].into_iter().flatten() {
                candidates.push(base.join(r"Microsoft Office\root\Office16\WINWORD.EXE"));
            }
        }
        "excel" | "microsoft excel" | "excel.exe" => {
            for base in [pf.as_deref(), pf86.as_deref()].into_iter().flatten() {
                candidates.push(base.join(r"Microsoft Office\root\Office16\EXCEL.EXE"));
            }
        }
        "terminal" | "windows terminal" | "wt" | "wt.exe" => {
            if let Some(base) = local.as_deref() {
                candidates.push(base.join(r"Microsoft\WindowsApps\wt.exe"));
            }
        }
        _ => {}
    }

    candidates.into_iter().find(|p| p.is_file())
}

fn resolve_profile_launch_args(program: &str, args: Vec<String>) -> (Vec<String>, bool) {
    let Some(query) = args
        .first()
        .and_then(|a| a.strip_prefix(super::OPENFALL_PROFILE_QUERY_PREFIX))
    else {
        return (args, false);
    };
    let rel_state_path = match program {
        "chrome.exe" => r"Google\Chrome\User Data\Local State",
        "msedge.exe" => r"Microsoft\Edge\User Data\Local State",
        _ => return (Vec::new(), true),
    };
    let resolved_dir = env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|base| base.join(rel_state_path))
        .and_then(|path| fs::read_to_string(path).ok())
        .and_then(|json| super::resolve_chromium_profile_dir(&json, query));
    let args = resolved_dir.into_iter().map(|dir| format!("--profile-directory={dir}")).collect();
    (args, true)
}

pub(crate) fn open_app(name: &str) -> Result<(), String> {
    let (program, raw_args) = resolve_app_target(name)?;

    if program.starts_with("ms-settings:") {
        return open_url(&program);
    }

    let (args, is_profile_launch) = resolve_profile_launch_args(&program, raw_args);

    if is_profile_launch && args.is_empty() {
        return Err("Browser profile missing or ambiguous. Specify its unique name or directory.".into());
    }

    // 1. Prefer an explicit installed binary path spawned with no shell.
    if let Some(exe_path) = find_installed_app_exe(&program) {
        return Command::new(exe_path)
            .args(&args)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Failed to open app '{name}': {e}"));
    }

    // 2. Try direct spawn for non-URI targets available on PATH / System32.
    if !program.contains(':')
        && Command::new(&program).args(&args).spawn().is_ok()
    {
        return Ok(());
    }

    // Never pass profile flags through cmd.exe.
    if is_profile_launch {
        return Err(format!("Could not locate browser executable for '{name}'"));
    }

    // 3. Fallback to `cmd.exe /C start "" <target>` so Windows resolves App Paths
    //    registry entries and URI schemes (never `explorer.exe chrome.exe`).
    if has_shell_metachar(&program) || args.iter().any(|a| has_shell_metachar(a)) {
        return Err(format!("Unsafe characters in app target: '{program}'"));
    }
    Command::new("cmd.exe")
        .creation_flags(CREATE_NO_WINDOW)
        .args(["/C", "start", "", &program])
        .args(&args)
        .spawn()
        .map_err(|e| format!("Failed to open app '{name}': {e}"))?;
    Ok(())
}

pub(crate) fn open_url(url: &str) -> Result<(), String> {
    use windows::core::{w, HSTRING, PCWSTR};
    use windows::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

    // Dispatch the URI to its registered handler. Launching explorer.exe with
    // a URL can open a folder in third-party file managers instead.
    let target = HSTRING::from(validate_open_url(url)?);
    let result = unsafe {
        ShellExecuteW(None, w!("open"), &target, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL)
    };
    if result.0 as isize <= 32 {
        return Err(format!(
            "Windows could not open the link (code {}). Check the default app for this protocol.",
            result.0 as isize
        ));
    }
    Ok(())
}

pub(crate) fn maximize_foreground_if_resizable() -> bool {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_invalid() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let mut is_own_title = false;
        let len = GetWindowTextLengthW(hwnd);
        if len > 0 {
            let mut buf = vec![0u16; (len as usize).saturating_add(1)];
            let copied = GetWindowTextW(hwnd, &mut buf);
            if copied > 0 {
                let title = String::from_utf16_lossy(&buf[..copied as usize]);
                is_own_title = matches!(
                    title.trim(),
                    "OpenFall" | "OpenFall Overlay" | "OpenFall Settings"
                );
            }
        }
        let is_visible = IsWindowVisible(hwnd).as_bool();
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        if !is_window_eligible_for_maximize(
            pid,
            std::process::id(),
            is_own_title,
            is_visible,
            (style & WS_MAXIMIZEBOX.0) != 0,
            IsZoomed(hwnd).as_bool(),
            IsIconic(hwnd).as_bool(),
        ) {
            return false;
        }
        // Because we already verified `is_visible == true`, a false return from
        // `ShowWindow` indicates failure (e.g. UIPI blocking an elevated window).
        ShowWindow(hwnd, SW_MAXIMIZE).as_bool()
    }
}
