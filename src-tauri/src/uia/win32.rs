use super::{
    filter_and_dedup_elements, is_compatible_target, normalize_rect, truncate_chars, UiElement,
};
use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tracing::warn;
use windows::core::{w, BSTR, Interface};
use windows::Win32::Foundation::{HWND, RPC_E_CHANGED_MODE, S_FALSE, S_OK};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationCondition, IUIAutomationElement,
    IUIAutomationTreeWalker, IUIAutomationValuePattern, TreeScope_Descendants,
    UIA_BoundingRectanglePropertyId, UIA_ButtonControlTypeId, UIA_CheckBoxControlTypeId,
    UIA_ComboBoxControlTypeId, UIA_ControlTypePropertyId, UIA_CustomControlTypeId,
    UIA_DataItemControlTypeId, UIA_DocumentControlTypeId, UIA_EditControlTypeId,
    UIA_GroupControlTypeId, UIA_HasKeyboardFocusPropertyId, UIA_HyperlinkControlTypeId, UIA_InvokePatternId,
    UIA_IsEnabledPropertyId, UIA_IsInvokePatternAvailablePropertyId, UIA_IsOffscreenPropertyId,
    UIA_IsPasswordPropertyId, UIA_ListItemControlTypeId, UIA_MenuItemControlTypeId,
    UIA_NamePropertyId, UIA_PaneControlTypeId, UIA_RadioButtonControlTypeId,
    UIA_SliderControlTypeId, UIA_SplitButtonControlTypeId, UIA_TabItemControlTypeId,
    UIA_TextControlTypeId, UIA_TreeItemControlTypeId, UIA_ValuePatternId,
    UIA_ValueValuePropertyId, UIA_CONTROLTYPE_ID,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetForegroundWindow, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId,
};

const MAX_DEPTH: usize = 16;
const MAX_VISITED_NODES: usize = 900;
const MAX_FIND_ALL_SCAN: usize = 900;
const MAX_NAME_CHARS: usize = 120;
use super::MAX_OBSERVED_VALUE_CHARS;
const TASKBAR_CACHE_TTL: Duration = Duration::from_secs(10);

struct CachedTaskbar {
    screen_w: u32,
    screen_h: u32,
    captured_at: Instant,
    elements: Vec<UiElement>,
}

static TASKBAR_CACHE: Mutex<Option<CachedTaskbar>> = Mutex::new(None);

pub(super) fn invalidate_taskbar_cache() {
    if let Ok(mut guard) = TASKBAR_CACHE.lock() {
        *guard = None;
    }
}

const INTERACTIVE_TYPES: &[UIA_CONTROLTYPE_ID] = &[
    UIA_ButtonControlTypeId,
    UIA_EditControlTypeId,
    UIA_HyperlinkControlTypeId,
    UIA_MenuItemControlTypeId,
    UIA_TabItemControlTypeId,
    UIA_CheckBoxControlTypeId,
    UIA_RadioButtonControlTypeId,
    UIA_ComboBoxControlTypeId,
    UIA_ListItemControlTypeId,
    UIA_DataItemControlTypeId,
    UIA_TreeItemControlTypeId,
    UIA_SliderControlTypeId,
    UIA_SplitButtonControlTypeId,
];

struct ComGuard {
    should_uninit: bool,
}

impl ComGuard {
    fn init_sta() -> Result<Self, String> {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if hr == S_OK || hr == S_FALSE {
            Ok(Self {
                should_uninit: true,
            })
        } else if hr == RPC_E_CHANGED_MODE {
            // Thread already initialized with another apartment model; proceed without uninit.
            Ok(Self {
                should_uninit: false,
            })
        } else {
            Err(format!("CoInitializeEx failed with HRESULT 0x{:08X}", hr.0 as u32))
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe {
                CoUninitialize();
            }
        }
    }
}

#[allow(non_upper_case_globals)]
fn interactive_role(control_type: UIA_CONTROLTYPE_ID) -> Option<&'static str> {
    match control_type {
        UIA_TextControlTypeId => Some("text_button"),
        UIA_ButtonControlTypeId => Some("button"),
        UIA_EditControlTypeId => Some("edit"),
        UIA_HyperlinkControlTypeId => Some("hyperlink"),
        UIA_MenuItemControlTypeId => Some("menu_item"),
        UIA_TabItemControlTypeId => Some("tab_item"),
        UIA_CheckBoxControlTypeId => Some("checkbox"),
        UIA_RadioButtonControlTypeId => Some("radio_button"),
        UIA_ComboBoxControlTypeId => Some("combo_box"),
        UIA_ListItemControlTypeId | UIA_DataItemControlTypeId => Some("list_item"),
        UIA_TreeItemControlTypeId => Some("tree_item"),
        UIA_SliderControlTypeId => Some("slider"),
        UIA_SplitButtonControlTypeId => Some("split_button"),
        _ => None,
    }
}

fn try_read_value(element: &IUIAutomationElement) -> Option<String> {
    if unsafe { element.CurrentIsPassword() }.map_or(true, |v| v.as_bool()) {
        return None;
    }
    let unknown = unsafe { element.GetCurrentPattern(UIA_ValuePatternId) }.ok()?;
    let pattern: IUIAutomationValuePattern = unknown.cast().ok()?;
    let raw_bstr = unsafe { pattern.CurrentValue() }.ok()?;
    let raw = String::from_utf16_lossy(&raw_bstr);
    Some(truncate_chars(&raw, MAX_OBSERVED_VALUE_CHARS))
}

fn try_read_cached_value(element: &IUIAutomationElement) -> Option<String> {
    let is_pw = unsafe { element.GetCachedPropertyValue(UIA_IsPasswordPropertyId) }.ok()?;
    if bool::try_from(&is_pw).unwrap_or(true) {
        return None;
    }
    let val = unsafe { element.GetCachedPropertyValue(UIA_ValueValuePropertyId) }.ok()?;
    let raw_bstr = BSTR::try_from(&val).ok()?;
    let raw = String::from_utf16_lossy(&raw_bstr);
    Some(truncate_chars(&raw, MAX_OBSERVED_VALUE_CHARS))
}

fn focused_text_input(node: &IUIAutomationElement, cached: bool) -> bool {
    let focused = unsafe {
        if cached { node.CachedHasKeyboardFocus() } else { node.CurrentHasKeyboardFocus() }
    };
    if !focused.is_ok_and(|v| v.as_bool())
        || !unsafe { node.CurrentIsPassword() }.is_ok_and(|v| !v.as_bool())
    {
        return false;
    }
    unsafe {
        node.GetCurrentPattern(UIA_ValuePatternId)
            .and_then(|pattern| pattern.cast::<IUIAutomationValuePattern>())
            .and_then(|pattern| pattern.CurrentIsReadOnly())
            .is_ok_and(|v| !v.as_bool())
    }
}

fn read_control(node: &IUIAutomationElement, id: u32, w: u32, h: u32, cached: bool) -> Option<UiElement> {
    let (role, rect, name) = unsafe {
        if cached {
            // FindAllBuildCache has already filtered out disabled and offscreen nodes.
            (interactive_role(node.CachedControlType().ok()?)?,
             node.CachedBoundingRectangle().ok()?, node.CachedName().ok()?)
        } else {
            let role = interactive_role(node.CurrentControlType().ok()?)?;
            if (role == "text_button" && node.GetCurrentPattern(UIA_InvokePatternId).is_err())
                || node.CurrentIsOffscreen().ok()?.as_bool() || !node.CurrentIsEnabled().ok()?.as_bool()
            {
                return None;
            }
            (role, node.CurrentBoundingRectangle().ok()?, node.CurrentName().ok()?)
        }
    };
    let name = name.to_string();
    if name.trim().is_empty() && !matches!(role, "edit" | "combo_box") {
        return None;
    }
    let bounds = normalize_rect(rect.left, rect.top, rect.right, rect.bottom, w, h)?;
    let value = if matches!(role, "edit" | "combo_box") {
        if cached {
            try_read_cached_value(node)
        } else {
            try_read_value(node)
        }
    } else {
        None
    };
    let focused = matches!(role, "edit" | "combo_box") && focused_text_input(node, cached);
    // Preserve the actual value, including whitespace, for focused-field
    // verification. Non-focused summaries retain the previous trimmed display.
    let value = if focused { value } else {
        value.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
    };
    Some(UiElement {
        focused_text_input: focused,
        id,
        role: role.into(),
        name: truncate_chars(name.trim(), MAX_NAME_CHARS),
        value,
        bounds,
    })
}

/// Retained only on the synchronous dispatch thread. Drop the UIA interfaces
/// before the COM apartment guard (fields drop in declaration order).
pub(crate) struct FocusBinding {
    node: IUIAutomationElement,
    automation: IUIAutomation,
    expected: UiElement,
    _com: ComGuard,
}

/// An unrecognized rich editor can lack ValuePattern. Preserve draft-only
/// fallback for unknown editors, but never type through a positive refusal.
pub(crate) fn fallback_focus_is_unsafe() -> bool {
    let Ok(_com) = ComGuard::init_sta() else { return false };
    let Ok(auto): Result<IUIAutomation, _> =
        (unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) })
    else { return false };
    let Ok(node) = (unsafe { auto.GetFocusedElement() }) else { return false };
    let password = unsafe { node.CurrentIsPassword() }.ok().map(|v| v.as_bool());
    let enabled = unsafe { node.CurrentIsEnabled() }.ok().map(|v| v.as_bool());
    let role = unsafe { node.CurrentControlType() }.ok().and_then(interactive_role);
    let readonly = unsafe {
        node.GetCurrentPattern(UIA_ValuePatternId)
            .and_then(|p| p.cast::<IUIAutomationValuePattern>())
            .and_then(|p| p.CurrentIsReadOnly())
    }.ok().map(|v| v.as_bool());
    super::reject_unsafe_fallback(password, enabled, role, readonly)
}

impl FocusBinding {
    pub(crate) fn bind(expected: &UiElement, w: u32, h: u32) -> Option<Self> {
        let com = ComGuard::init_sta().ok()?;
        let automation: IUIAutomation = unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }.ok()?;
        let node = unsafe { automation.GetFocusedElement() }.ok()?;
        let current = read_control(&node, expected.id, w, h, false)?;
        let (x, y) = expected.center();
        if !current.focused_text_input || !is_compatible_target(expected, &current, x, y) {
            return None;
        }
        Some(Self { node, automation, expected: current, _com: com })
    }

    pub(crate) fn holds_draft(&self, text: &str, w: u32, h: u32) -> bool {
        let Ok(node) = (unsafe { self.automation.GetFocusedElement() }) else { return false };
        if !unsafe { self.automation.CompareElements(&self.node, &node) }.is_ok_and(|v| v.as_bool()) {
            return false;
        }
        read_control(&node, self.expected.id, w, h, false)
            .is_some_and(|now| super::same_field_holds_draft(&self.expected, &now, text))
    }
}

fn build_interactive_condition(
    automation: &IUIAutomation,
) -> Result<IUIAutomationCondition, String> {
    let mut iter = INTERACTIVE_TYPES.iter().copied();
    let first = iter
        .next()
        .ok_or_else(|| "INTERACTIVE_TYPES must not be empty".to_string())?;
    let mut or_cond = unsafe {
        automation.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(first.0))
    }
    .map_err(|e| format!("CreatePropertyCondition failed: {e}"))?;
    for ct in iter {
        let next = unsafe {
            automation.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(ct.0))
        }
        .map_err(|e| format!("CreatePropertyCondition failed: {e}"))?;
        or_cond = unsafe { automation.CreateOrCondition(&or_cond, &next) }
            .map_err(|e| format!("CreateOrCondition failed: {e}"))?;
    }
    // Static labels are not click targets. Only include Text exposing Invoke.
    let text_button = unsafe {
        let text = automation.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_TextControlTypeId.0));
        let invoke = automation.CreatePropertyCondition(UIA_IsInvokePatternAvailablePropertyId, &VARIANT::from(true));
        text.and_then(|t| invoke.and_then(|i| automation.CreateAndCondition(&t, &i)))
            .and_then(|c| automation.CreateOrCondition(&or_cond, &c))
    };
    let or_cond = text_button.unwrap_or(or_cond);
    let enabled_cond = unsafe {
        automation.CreatePropertyCondition(UIA_IsEnabledPropertyId, &VARIANT::from(true))
    }
    .map_err(|e| format!("CreatePropertyCondition(enabled) failed: {e}"))?;
    let on_screen_cond = unsafe {
        automation.CreatePropertyCondition(UIA_IsOffscreenPropertyId, &VARIANT::from(false))
    }
    .map_err(|e| format!("CreatePropertyCondition(onscreen) failed: {e}"))?;
    let state_cond = unsafe { automation.CreateAndCondition(&enabled_cond, &on_screen_cond) }
        .map_err(|e| format!("CreateAndCondition(state) failed: {e}"))?;
    unsafe { automation.CreateAndCondition(&or_cond, &state_cond) }
        .map_err(|e| format!("CreateAndCondition(interactive) failed: {e}"))
}

// Walk past decorative children and container wrappers (WinUI 3 cards,
// browsers, Explorer rows, scrollable panes) and verify compatibility via the
// pure `is_compatible_target` matcher.
#[allow(non_upper_case_globals)]
pub(super) fn matches_control_at(
    expected: &UiElement,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
) -> bool {
    let Ok(_com) = ComGuard::init_sta() else { return false };
    let Ok(automation): Result<IUIAutomation, _> =
        (unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) })
    else { return false };
    let (norm_x, norm_y) = crate::capture::physical_to_normalized(x, y, w, h);
    let matches_el = |candidate: &IUIAutomationElement, cached: bool| -> Option<bool> {
        read_control(candidate, expected.id, w, h, cached)
            .map(|current| is_compatible_target(expected, &current, norm_x, norm_y))
    };
    let is_container = |ct: UIA_CONTROLTYPE_ID| {
        matches!(
            ct,
            UIA_GroupControlTypeId
                | UIA_CustomControlTypeId
                | UIA_PaneControlTypeId
                | UIA_ListItemControlTypeId
                | UIA_DataItemControlTypeId
                | UIA_DocumentControlTypeId
        )
    };
    let point = windows::Win32::Foundation::POINT { x, y };
    let Ok(mut node) = (unsafe { automation.ElementFromPoint(point) }) else { return false };
    let Ok(walker) = (unsafe { automation.ControlViewWalker() }) else { return false };
    let mut interactive_checked = 0u8;
    let mut container_checked = false;

    for _ in 0..=MAX_DEPTH {
        let Ok(ct) = (unsafe { node.CurrentControlType() }) else { return false };
        if interactive_role(ct).is_some()
            && (ct != UIA_TextControlTypeId || unsafe { node.GetCurrentPattern(UIA_InvokePatternId) }.is_ok())
        {
            match matches_el(&node, false) {
                Some(true) => return true,
                Some(false) => {
                    interactive_checked += 1;
                    if interactive_checked >= 2 {
                        return false;
                    }
                }
                // Ignore unnamed decorative wrappers so parent rows/controls can still match.
                None => {}
            }
        }
        if !container_checked && !expected.name.trim().is_empty() && is_container(ct) {
            if let Ok(rect) = unsafe { node.CurrentBoundingRectangle() } {
                let row_h = rect.bottom.saturating_sub(rect.top);
                if row_h > 0 && row_h <= (h / 3) as i32 {
                    container_checked = true;
                    if let Ok(cond) = build_interactive_condition(&automation) {
                        let cached = unsafe {
                            automation.CreateCacheRequest().and_then(|cache| {
                                for property in [
                                    UIA_ControlTypePropertyId,
                                    UIA_HasKeyboardFocusPropertyId,
                                    UIA_NamePropertyId,
                                    UIA_BoundingRectanglePropertyId,
                                    UIA_IsPasswordPropertyId,
                                    UIA_ValueValuePropertyId,
                                ] {
                                    cache.AddProperty(property)?;
                                }
                                node.FindAllBuildCache(TreeScope_Descendants, &cond, &cache)
                            })
                        };
                        if let Ok(children) = cached {
                            let count = unsafe { children.Length() }.unwrap_or(0);
                            if (0..count.min(24)).any(|i| {
                                unsafe { children.GetElement(i) }
                                    .is_ok_and(|el| matches_el(&el, true) == Some(true))
                            }) {
                                return true;
                            }
                        }
                    }
                }
            }
        }
        let Ok(parent) = (unsafe { walker.GetParentElement(&node) }) else { break };
        node = parent;
    }
    false
}

#[allow(clippy::too_many_arguments)]
fn collect_elements_from_hwnd(
    automation: &IUIAutomation,
    walker: &mut Option<IUIAutomationTreeWalker>,
    hwnd: HWND,
    screen_w: u32,
    screen_h: u32,
    budget: usize,
    max_nodes: usize,
    elements: &mut Vec<UiElement>,
    next_id: &mut u32,
) {
    if hwnd.is_invalid() || budget == 0 {
        return;
    }

    let root = match unsafe { automation.ElementFromHandle(hwnd) } {
        Ok(el) => el,
        Err(err) => {
            warn!("UIA ElementFromHandle failed, skipping window: {err}");
            return;
        }
    };

    let start_len = elements.len();

    // Prefer native server-side FindAll so deep WinUI 3 / Windows Settings panes
    // are captured quickly without BFS depth cutoff.
    if let Ok(cond) = build_interactive_condition(automation) {
        // Batch properties (including input password/value) across process boundaries
        // to avoid extra per-input COM RPCs inside scroll panes and web documents.
        let cached = unsafe {
            automation.CreateCacheRequest().and_then(|cache| {
                for property in [
                    UIA_ControlTypePropertyId,
                    UIA_HasKeyboardFocusPropertyId,
                    UIA_NamePropertyId,
                    UIA_BoundingRectanglePropertyId,
                    UIA_IsPasswordPropertyId,
                    UIA_ValueValuePropertyId,
                ] {
                    cache.AddProperty(property)?;
                }
                root.FindAllBuildCache(TreeScope_Descendants, &cond, &cache)
            })
        };
        if let Ok(array) = cached {
            if let Ok(len) = unsafe { array.Length() } {
                let scan_limit = len.max(0).min(MAX_FIND_ALL_SCAN as i32);
                for idx in 0..scan_limit {
                    if budget <= 100 && elements.len() - start_len >= budget {
                        break;
                    }
                    if let Ok(el) = unsafe { array.GetElement(idx) } {
                        if let Some(element) = read_control(&el, *next_id, screen_w, screen_h, true) {
                            elements.push(element);
                            *next_id += 1;
                        }
                    }
                }
                if elements.len() > start_len {
                    return;
                }
            }
        }
    }

    // Fallback BFS walk when FindAll is unsupported or returns empty.
    if walker.is_none() {
        *walker = unsafe { automation.ControlViewWalker() }.ok();
    }
    let Some(walker) = walker.as_ref() else {
        return;
    };
    let mut queue: VecDeque<(IUIAutomationElement, usize)> = VecDeque::new();
    queue.push_back((root, 0));
    let mut visited = 0usize;

    while let Some((node, depth)) = queue.pop_front() {
        if visited >= max_nodes || elements.len() - start_len >= budget {
            break;
        }
        visited += 1;

        if let Some(element) = read_control(&node, *next_id, screen_w, screen_h, false) {
            elements.push(element);
            *next_id += 1;
            if elements.len() - start_len >= budget {
                break;
            }
        }

        if depth < MAX_DEPTH {
            if let Ok(mut child) = unsafe { walker.GetFirstChildElement(&node) } {
                loop {
                    let next = unsafe { walker.GetNextSiblingElement(&child) }.ok();
                    queue.push_back((child, depth + 1));
                    if queue.len() + visited >= max_nodes {
                        break;
                    }
                    match next {
                        Some(sibling) => child = sibling,
                        None => break,
                    }
                }
            }
        }
    }
}

// Windows may open a link without granting foreground activation. Inspect only
// the visible document of matching browser windows. Never return page contents.
pub(crate) fn browser_search_loaded(
    site: &str, query: &str, expected: &reqwest::Url, blocked: &[String],
) -> bool {
    use windows::core::PCWSTR;
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, IsWindowVisible};
    let Ok(_com) = ComGuard::init_sta() else { return false };
    let mut automation: Option<IUIAutomation> = None;
    for class in [w!("Chrome_WidgetWin_1"), w!("MozillaWindowClass")] {
        let mut previous = None;
        for _ in 0..64 {
            let Ok(hwnd) = (unsafe { FindWindowExW(None, previous, class, PCWSTR::null()) }) else { break };
            if hwnd.is_invalid() {
                break;
            }
            previous = Some(hwnd);
            if !unsafe { IsWindowVisible(hwnd) }.as_bool() {
                continue;
            }
            let mut buf = [0; 512];
            let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
            if len <= 0 {
                continue;
            }
            let title = String::from_utf16_lossy(&buf[..len as usize]).to_ascii_lowercase();
            if !title.split(|c: char| !c.is_alphanumeric()).any(|word| word == site)
                || !title.contains(query)
                || crate::safety::check_sensitive_window(&title, blocked).is_some()
            {
                continue;
            }
            let auto = match &automation {
                Some(existing) => existing,
                None => {
                    let Ok(created): Result<IUIAutomation, _> =
                        (unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) })
                    else {
                        return false;
                    };
                    automation.insert(created)
                }
            };
            let Ok(doc) = (unsafe {
                auto.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_DocumentControlTypeId.0))
                    .and_then(|condition| auto.ElementFromHandle(hwnd)?.FindFirst(TreeScope_Descendants, &condition))
            }) else { continue };
            if !unsafe { doc.CurrentIsOffscreen() }.is_ok_and(|v| !v.as_bool()) {
                continue;
            }
            if try_read_value(&doc).is_some_and(|v| super::matches_search_url(expected, &v)) {
                return true;
            }
        }
    }
    false
}

pub(crate) fn capture_foreground_elements(
    screen_w: u32,
    screen_h: u32,
    max_elements: usize,
    goal: &str,
) -> Result<Vec<UiElement>, String> {
    if max_elements == 0 {
        return Ok(Vec::new());
    }

    let _com = match ComGuard::init_sta() {
        Ok(guard) => guard,
        Err(err) => {
            warn!("UIA COM initialization failed, falling back to vision-only: {err}");
            return Ok(Vec::new());
        }
    };

    let automation: IUIAutomation =
        match unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) } {
            Ok(instance) => instance,
            Err(err) => {
                warn!("UIA CoCreateInstance failed, falling back to vision-only: {err}");
                return Ok(Vec::new());
            }
        };

    let mut walker: Option<IUIAutomationTreeWalker> = None;

    let fg_hwnd = unsafe { GetForegroundWindow() };
    let taskbar_hwnd = unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.unwrap_or_default();

    // Gather with a generous raw budget so noise filtering still yields up to `max_elements`.
    let has_taskbar = !taskbar_hwnd.is_invalid() && taskbar_hwnd != fg_hwnd;
    let fg_raw_budget = max_elements.saturating_mul(5).min(MAX_FIND_ALL_SCAN);
    let mut fg_elements = Vec::with_capacity(max_elements.min(75));
    let mut next_id = 1u32;

    if !fg_hwnd.is_invalid() {
        let mut fg_pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(fg_hwnd, Some(&mut fg_pid));
        }
        let title = unsafe {
            let len = GetWindowTextLengthW(fg_hwnd);
            if len > 0 {
                let mut buf = vec![0u16; (len as usize).saturating_add(1)];
                let copied = GetWindowTextW(fg_hwnd, &mut buf);
                if copied > 0 {
                    String::from_utf16_lossy(&buf[..copied as usize])
                } else {
                    String::new()
                }
            } else {
                String::new()
            }
        };
        // Never walk OpenFall's own process or WebView2 windows.
        let is_self = fg_pid == std::process::id()
            || matches!(
                title.trim(),
                "OpenFall" | "OpenFall Overlay" | "OpenFall Settings"
            );
        if !is_self {
            collect_elements_from_hwnd(
                &automation,
                &mut walker,
                fg_hwnd,
                screen_w,
                screen_h,
                fg_raw_budget,
                MAX_VISITED_NODES,
                &mut fg_elements,
                &mut next_id,
            );
        }
    }

    // Cache Windows Taskbar controls briefly (10s TTL) to avoid repeating
    // cross-process UIA walks on every step.
    let taskbar_clean = if has_taskbar {
        let cached = TASKBAR_CACHE.lock().ok().and_then(|guard| {
            guard.as_ref().filter(|c| {
                c.screen_w == screen_w
                    && c.screen_h == screen_h
                    && c.captured_at.elapsed() < TASKBAR_CACHE_TTL
            }).map(|c| c.elements.clone())
        });
        if let Some(items) = cached {
            items
        } else {
            let mut taskbar_elements = Vec::new();
            collect_elements_from_hwnd(
                &automation,
                &mut walker,
                taskbar_hwnd,
                screen_w,
                screen_h,
                60,
                200,
                &mut taskbar_elements,
                &mut next_id,
            );
            taskbar_elements.retain(|el| !el.name.starts_with("OpenFall"));
            // Keyboard focus is transient and must never be replayed from the taskbar cache.
            for el in &mut taskbar_elements {
                el.focused_text_input = false;
            }
            let cleaned = filter_and_dedup_elements(taskbar_elements, 12.min(max_elements / 4));
            if let Ok(mut guard) = TASKBAR_CACHE.lock() {
                *guard = Some(CachedTaskbar {
                    screen_w,
                    screen_h,
                    captured_at: Instant::now(),
                    elements: cleaned.clone(),
                });
            }
            cleaned
        }
    } else {
        if taskbar_hwnd == fg_hwnd {
            invalidate_taskbar_cache();
        }
        Vec::new()
    };

    fg_elements.sort_by_cached_key(|el| (!el.focused_text_input, super::priority(el, goal)));
    let fg_cap = max_elements.saturating_sub(taskbar_clean.len());
    let mut elements = filter_and_dedup_elements(fg_elements, fg_cap);
    elements.extend(taskbar_clean);

    Ok(filter_and_dedup_elements(elements, max_elements))
}
