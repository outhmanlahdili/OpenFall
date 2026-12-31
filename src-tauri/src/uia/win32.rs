use super::{
    filter_and_dedup_elements, is_compatible_target, normalize_rect, truncate_chars,
    EditableKind, UiElement, ValueState, WindowIdentity, MAX_READBACK_CHARS, PROMPT_VALUE_CHARS,
};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::c_void;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tracing::warn;
use windows::core::{w, Interface, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HWND, POINT, RPC_E_CHANGED_MODE, S_FALSE, S_OK};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    SAFEARRAY,
};
use windows::Win32::System::Ole::{
    SafeArrayAccessData, SafeArrayDestroy, SafeArrayGetLBound, SafeArrayGetUBound,
    SafeArrayUnaccessData,
};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    CUIAutomation, CUIAutomation8, IUIAutomation, IUIAutomation2, IUIAutomationCacheRequest,
    IUIAutomationCondition, IUIAutomationElement, IUIAutomationSelectionPattern,
    IUIAutomationTextPattern, IUIAutomationTreeWalker, IUIAutomationValuePattern,
    TreeScope_Descendants, UIA_AutomationIdPropertyId,
    UIA_BoundingRectanglePropertyId, UIA_ButtonControlTypeId, UIA_CheckBoxControlTypeId,
    UIA_ClassNamePropertyId, UIA_ComboBoxControlTypeId, UIA_ControlTypePropertyId,
    UIA_CustomControlTypeId, UIA_DataItemControlTypeId, UIA_DocumentControlTypeId,
    UIA_EditControlTypeId, UIA_GroupControlTypeId, UIA_HasKeyboardFocusPropertyId,
    UIA_HyperlinkControlTypeId, UIA_InvokePatternId, UIA_IsDialogPropertyId,
    UIA_IsEnabledPropertyId, UIA_IsInvokePatternAvailablePropertyId, UIA_IsOffscreenPropertyId,
    UIA_IsPasswordPropertyId, UIA_IsReadOnlyAttributeId, UIA_ListItemControlTypeId,
    UIA_MenuItemControlTypeId, UIA_NamePropertyId, UIA_NativeWindowHandlePropertyId,
    UIA_PaneControlTypeId, UIA_ProcessIdPropertyId, UIA_RadioButtonControlTypeId,
    UIA_SelectionPatternId, UIA_SliderControlTypeId, UIA_SplitButtonControlTypeId,
    UIA_TabItemControlTypeId,
    UIA_TextControlTypeId, UIA_TextPatternId, UIA_TreeItemControlTypeId, UIA_ValuePatternId,
    UIA_WindowControlTypeId, UIA_WindowIsModalPropertyId, UIA_CONTROLTYPE_ID,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, GetForegroundWindow, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, IsWindowVisible,
};

const MAX_DEPTH: usize = 16;
const MAX_VISITED_NODES: usize = 900;
const MAX_FIND_ALL_SCAN: usize = 900;
const MAX_NAME_CHARS: usize = 120;
const MAX_DIALOG_TEXT_CHARS: usize = 200;
const MAX_PASSWORD_ANCESTORS: usize = 40;
const MAX_DIALOG_ANCESTORS: usize = 16;
const UIA_TIMEOUT_MS: u32 = 2000;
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

/// Persistent thread-local UIA handle. Field order ensures `automation` drops
/// before `_com` calls `CoUninitialize`.
struct TlsAutomation {
    automation: IUIAutomation,
    _com: ComGuard,
}

thread_local! {
    static TLS_UIA: RefCell<Option<TlsAutomation>> = const { RefCell::new(None) };
}

fn create_uia_instance() -> Result<IUIAutomation, String> {
    let created: Result<IUIAutomation, _> =
        unsafe { CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER) };
    let automation = match created {
        Ok(instance) => {
            if let Ok(auto2) = instance.cast::<IUIAutomation2>() {
                let _ = unsafe { auto2.SetConnectionTimeout(UIA_TIMEOUT_MS) };
                let _ = unsafe { auto2.SetTransactionTimeout(UIA_TIMEOUT_MS) };
            }
            instance
        }
        Err(_) => unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }
            .map_err(|e| format!("CoCreateInstance(CUIAutomation) failed: {e}"))?,
    };
    Ok(automation)
}

fn get_thread_automation() -> Result<IUIAutomation, String> {
    TLS_UIA.with(|slot| {
        if let Some(existing) = slot.borrow().as_ref() {
            return Ok(existing.automation.clone());
        }
        let com = ComGuard::init_sta()?;
        let automation = create_uia_instance()?;
        let cloned = automation.clone();
        *slot.borrow_mut() = Some(TlsAutomation {
            automation,
            _com: com,
        });
        Ok(cloned)
    })
}

struct SafeArrayGuard(*mut SAFEARRAY);

impl Drop for SafeArrayGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            let _ = unsafe { SafeArrayDestroy(self.0) };
        }
    }
}

fn read_runtime_id(node: &IUIAutomationElement) -> Option<Vec<i32>> {
    let psa = unsafe { node.GetRuntimeId() }.ok()?;
    if psa.is_null() {
        return None;
    }
    let _guard = SafeArrayGuard(psa);
    let lbound = unsafe { SafeArrayGetLBound(psa, 1) }.ok()?;
    let ubound = unsafe { SafeArrayGetUBound(psa, 1) }.ok()?;
    let len = ubound.checked_sub(lbound)?.checked_add(1)?;
    if len <= 0 || len > 64 {
        return None;
    }
    let mut data_ptr: *mut c_void = std::ptr::null_mut();
    unsafe { SafeArrayAccessData(psa, &mut data_ptr) }.ok()?;
    let values = if data_ptr.is_null() {
        None
    } else {
        let slice = unsafe { std::slice::from_raw_parts(data_ptr as *const i32, len as usize) };
        Some(slice.to_vec())
    };
    let _ = unsafe { SafeArrayUnaccessData(psa) };
    values
}

fn process_start_time(pid: u32) -> u64 {
    if pid == 0 {
        return 0;
    }
    let Ok(handle) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else {
        return 0;
    };
    let mut creation = FILETIME::default();
    let mut exit = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    let ok = unsafe {
        GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user)
    }
    .is_ok();
    let _ = unsafe { CloseHandle(handle) };
    if ok {
        ((creation.dwHighDateTime as u64) << 32) | (creation.dwLowDateTime as u64)
    } else {
        0
    }
}

pub(super) fn current_window_identity() -> WindowIdentity {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_invalid() {
        return WindowIdentity::default();
    }
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    WindowIdentity {
        hwnd: hwnd.0 as isize,
        pid,
        start_time: process_start_time(pid),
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

#[allow(non_upper_case_globals)]
fn extended_role(control_type: UIA_CONTROLTYPE_ID) -> Option<&'static str> {
    interactive_role(control_type).or(match control_type {
        UIA_DocumentControlTypeId => Some("document"),
        UIA_GroupControlTypeId => Some("group"),
        UIA_CustomControlTypeId => Some("custom"),
        UIA_PaneControlTypeId => Some("pane"),
        UIA_WindowControlTypeId => Some("window"),
        _ => None,
    })
}

fn is_non_editable_role(role: &str) -> bool {
    matches!(
        role,
        "button"
            | "text_button"
            | "hyperlink"
            | "tab_item"
            | "menu_item"
            | "tree_item"
            | "list_item"
            | "checkbox"
            | "radio_button"
            | "slider"
            | "split_button"
    )
}

fn is_candidate_rich_editor_role(role: &str) -> bool {
    matches!(role, "document" | "group" | "custom" | "pane")
}

/// Fail-closed check across `node` and up to 40 raw-view same-process ancestors.
/// Returns `true` if any node reports `IsPassword == true` or errors on query.
fn is_password_or_under(automation: &IUIAutomation, node: &IUIAutomationElement) -> bool {
    match unsafe { node.CurrentIsPassword() } {
        Ok(v) if v.as_bool() => return true,
        Err(_) => return true,
        Ok(_) => {}
    }
    let node_pid = unsafe { node.CurrentProcessId() }.ok();
    let Ok(walker) = (unsafe { automation.RawViewWalker() }) else {
        return true;
    };
    let mut current = node.clone();
    for _ in 0..MAX_PASSWORD_ANCESTORS {
        let Ok(parent) = (unsafe { walker.GetParentElement(&current) }) else {
            break;
        };
        if let Some(pid) = node_pid {
            match unsafe { parent.CurrentProcessId() } {
                Ok(ppid) if ppid != pid => break,
                Err(_) => break,
                Ok(_) => {}
            }
        }
        match unsafe { parent.CurrentIsPassword() } {
            Ok(v) if v.as_bool() => return true,
            Err(_) => return true,
            Ok(_) => {}
        }
        current = parent;
    }
    false
}

/// Reads `TextPattern` document text and optional single selection range.
/// Returns `(doc_text, selection_text, is_read_only)`.
fn try_read_text_pattern(
    element: &IUIAutomationElement,
    max_chars: usize,
) -> Option<(String, Option<String>, bool)> {
    let unknown = unsafe { element.GetCurrentPattern(UIA_TextPatternId) }.ok()?;
    let pattern: IUIAutomationTextPattern = unknown.cast().ok()?;
    let range = unsafe { pattern.DocumentRange() }.ok()?;
    let is_read_only = unsafe { range.GetAttributeValue(UIA_IsReadOnlyAttributeId) }
        .ok()
        .and_then(|v| bool::try_from(&v).ok())
        .unwrap_or(false);
    let cap = max_chars.min(i32::MAX as usize) as i32;
    let raw_bstr = unsafe { range.GetText(cap) }.ok()?;
    let doc_text = String::from_utf16_lossy(&raw_bstr);

    let selection = unsafe { pattern.GetSelection() }.ok().and_then(|arr| {
        if unsafe { arr.Length() }.ok()? != 1 {
            return None;
        }
        let sel_range = unsafe { arr.GetElement(0) }.ok()?;
        let sel_bstr = unsafe { sel_range.GetText(cap) }.ok()?;
        Some(String::from_utf16_lossy(&sel_bstr))
    });

    Some((doc_text, selection, is_read_only))
}

fn try_read_value_pattern(element: &IUIAutomationElement) -> Option<(String, bool)> {
    let unknown = unsafe { element.GetCurrentPattern(UIA_ValuePatternId) }.ok()?;
    let pattern: IUIAutomationValuePattern = unknown.cast().ok()?;
    let is_read_only = unsafe { pattern.CurrentIsReadOnly() }
        .ok()
        .map(|v| v.as_bool())
        .unwrap_or(false);
    let raw_bstr = unsafe { pattern.CurrentValue() }.ok()?;
    Some((String::from_utf16_lossy(&raw_bstr), is_read_only))
}

fn try_read_selection_name(element: &IUIAutomationElement) -> Option<String> {
    let unknown = unsafe { element.GetCurrentPattern(UIA_SelectionPatternId) }.ok()?;
    let pattern: IUIAutomationSelectionPattern = unknown.cast().ok()?;
    let arr = unsafe { pattern.GetCurrentSelection() }.ok()?;
    let count = unsafe { arr.Length() }.ok()?;
    if count <= 0 {
        return None;
    }
    let first = unsafe { arr.GetElement(0) }.ok()?;
    let name = unsafe { first.CurrentName() }.ok()?.to_string();
    let trimmed = name.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

/// Reads an editable element's text with `TextPattern` preferred and `ValuePattern`
/// fallback, enforcing fail-closed ancestor password checks.
fn read_editable_text(
    automation: &IUIAutomation,
    element: &IUIAutomationElement,
    max_chars: usize,
    cached_password: Option<bool>,
) -> (Option<String>, Option<String>, ValueState, EditableKind) {
    if cached_password == Some(true) || is_password_or_under(automation, element) {
        return (None, None, ValueState::Protected, EditableKind::None);
    }

    if let Some((text, selection, is_read_only)) = try_read_text_pattern(element, max_chars) {
        if !is_read_only {
            let state = if text.is_empty() {
                ValueState::KnownEmpty
            } else {
                ValueState::Known
            };
            return (Some(text), selection, state, EditableKind::TextPattern);
        }
    }

    if let Some((text, is_read_only)) = try_read_value_pattern(element) {
        if !is_read_only {
            let state = if text.is_empty() {
                ValueState::KnownEmpty
            } else {
                ValueState::Known
            };
            return (Some(text), None, state, EditableKind::ValuePattern);
        }
    }

    (None, None, ValueState::Unavailable, EditableKind::None)
}

fn build_cache_request(automation: &IUIAutomation) -> Result<IUIAutomationCacheRequest, String> {
    let cache = unsafe { automation.CreateCacheRequest() }
        .map_err(|e| format!("CreateCacheRequest failed: {e}"))?;
    // SECURITY: UIA_ValueValuePropertyId is intentionally NEVER cached so password
    // field contents cannot cross process boundaries inside batched cache payloads.
    for property in [
        UIA_ControlTypePropertyId,
        UIA_HasKeyboardFocusPropertyId,
        UIA_NamePropertyId,
        UIA_BoundingRectanglePropertyId,
        UIA_IsPasswordPropertyId,
        UIA_ProcessIdPropertyId,
        UIA_IsEnabledPropertyId,
        UIA_IsOffscreenPropertyId,
    ] {
        let _ = unsafe { cache.AddProperty(property) };
    }
    // Optional metadata properties (ignored gracefully if unsupported on older builds).
    for property in [
        UIA_AutomationIdPropertyId,
        UIA_ClassNamePropertyId,
        UIA_IsDialogPropertyId,
        UIA_WindowIsModalPropertyId,
        UIA_NativeWindowHandlePropertyId,
    ] {
        let _ = unsafe { cache.AddProperty(property) };
    }
    Ok(cache)
}

fn cached_bool(node: &IUIAutomationElement, prop: windows::Win32::UI::Accessibility::UIA_PROPERTY_ID) -> Option<bool> {
    let val = unsafe { node.GetCachedPropertyValue(prop) }.ok()?;
    bool::try_from(&val).ok()
}

fn current_bool(node: &IUIAutomationElement, prop: windows::Win32::UI::Accessibility::UIA_PROPERTY_ID) -> Option<bool> {
    let val = unsafe { node.GetCurrentPropertyValue(prop) }.ok()?;
    bool::try_from(&val).ok()
}

fn is_dialog_or_modal(node: &IUIAutomationElement) -> bool {
    if current_bool(node, UIA_IsDialogPropertyId) == Some(true)
        || current_bool(node, UIA_WindowIsModalPropertyId) == Some(true)
    {
        return true;
    }
    if let Ok(class) = unsafe { node.CurrentClassName() } {
        if class == "#32770" {
            return true;
        }
    }
    false
}

fn extract_dialog_text(automation: &IUIAutomation, dialog: &IUIAutomationElement) -> Option<String> {
    if is_password_or_under(automation, dialog) {
        return None;
    }
    let mut parts: Vec<String> = Vec::new();
    if let Ok(name) = unsafe { dialog.CurrentName() } {
        let trimmed = name.to_string();
        let trimmed = trimmed.trim();
        if !trimmed.is_empty() {
            parts.push(trimmed.to_owned());
        }
    }
    if let Ok(cond) = unsafe {
        automation.CreatePropertyCondition(
            UIA_ControlTypePropertyId,
            &VARIANT::from(UIA_TextControlTypeId.0),
        )
    } {
        if let Ok(arr) = unsafe { dialog.FindAll(TreeScope_Descendants, &cond) } {
            let count = unsafe { arr.Length() }.unwrap_or(0).min(8);
            for i in 0..count {
                if let Ok(child) = unsafe { arr.GetElement(i) } {
                    if is_password_or_under(automation, &child) {
                        continue;
                    }
                    if let Ok(name) = unsafe { child.CurrentName() } {
                        let s = name.to_string();
                        let s = s.trim();
                        if !s.is_empty() && !parts.iter().any(|p| p == s) {
                            parts.push(s.to_owned());
                        }
                    }
                }
            }
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(truncate_chars(&parts.join(" | "), MAX_DIALOG_TEXT_CHARS))
    }
}

fn find_enclosing_dialog_text(
    automation: &IUIAutomation,
    node: &IUIAutomationElement,
) -> Option<String> {
    let node_pid = unsafe { node.CurrentProcessId() }.ok();
    let walker = unsafe { automation.ControlViewWalker() }.ok()?;
    let mut current = node.clone();
    for _ in 0..MAX_DIALOG_ANCESTORS {
        if is_dialog_or_modal(&current) {
            if let Some(text) = extract_dialog_text(automation, &current) {
                return Some(text);
            }
        }
        let Ok(parent) = (unsafe { walker.GetParentElement(&current) }) else {
            break;
        };
        if let Some(pid) = node_pid {
            if let Ok(ppid) = unsafe { parent.CurrentProcessId() } {
                if ppid != pid {
                    break;
                }
            }
        }
        current = parent;
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn read_control(
    automation: &IUIAutomation,
    node: &IUIAutomationElement,
    id: u32,
    w: u32,
    h: u32,
    cached: bool,
    full_readback: bool,
    allow_extended_focused: bool,
    dialog_text: Option<&str>,
) -> Option<UiElement> {
    let (role, rect, name, has_focus, cached_pw, automation_id) = unsafe {
        if cached {
            // FindAllBuildCache has already filtered out disabled and offscreen nodes.
            let role = interactive_role(node.CachedControlType().ok()?)?;
            let has_focus = node.CachedHasKeyboardFocus().ok().is_some_and(|v| v.as_bool());
            let cached_pw = cached_bool(node, UIA_IsPasswordPropertyId);
            let auto_id = node
                .CachedAutomationId()
                .ok()
                .map(|b| b.to_string())
                .filter(|s| !s.is_empty());
            (
                role,
                node.CachedBoundingRectangle().ok()?,
                node.CachedName().ok()?,
                has_focus,
                cached_pw,
                auto_id,
            )
        } else {
            let ct = node.CurrentControlType().ok()?;
            let has_focus = node.CurrentHasKeyboardFocus().ok().is_some_and(|v| v.as_bool());
            let role = match interactive_role(ct) {
                Some(r) => r,
                None if allow_extended_focused && has_focus => {
                    let ext = extended_role(ct)?;
                    if !is_candidate_rich_editor_role(ext) {
                        return None;
                    }
                    ext
                }
                None => return None,
            };
            if (role == "text_button" && node.GetCurrentPattern(UIA_InvokePatternId).is_err())
                || node.CurrentIsOffscreen().ok()?.as_bool()
                || !node.CurrentIsEnabled().ok()?.as_bool()
            {
                return None;
            }
            let auto_id = node
                .CurrentAutomationId()
                .ok()
                .map(|b| b.to_string())
                .filter(|s| !s.is_empty());
            (
                role,
                node.CurrentBoundingRectangle().ok()?,
                node.CurrentName().ok()?,
                has_focus,
                node.CurrentIsPassword().ok().map(|v| v.as_bool()),
                auto_id,
            )
        }
    };

    let name_str = name.to_string();
    let is_standard_input = matches!(role, "edit" | "combo_box");
    let is_doc_candidate = role == "document";
    let is_rich_candidate = (is_candidate_rich_editor_role(role) && has_focus) || is_doc_candidate;

    if name_str.trim().is_empty() && !is_standard_input && !is_rich_candidate {
        return None;
    }
    let bounds = normalize_rect(rect.left, rect.top, rect.right, rect.bottom, w, h)?;

    let (value, value_state, editable_kind, focused_text_input) = if is_standard_input || is_rich_candidate {
        let (raw_val, _sel, mut state, mut kind) =
            read_editable_text(automation, node, MAX_READBACK_CHARS, cached_pw);
        // Never pollute the element list with unfocused read-only web documents.
        if is_doc_candidate
            && !has_focus
            && !matches!(kind, EditableKind::ValuePattern | EditableKind::TextPattern)
        {
            return None;
        }
        if state != ValueState::Protected
            && kind == EditableKind::None
            && has_focus
            && is_rich_candidate
            && !is_non_editable_role(role)
        {
            kind = EditableKind::UnknownEditable;
            state = ValueState::Unavailable;
        }
        let focused = has_focus
            && state != ValueState::Protected
            && matches!(kind, EditableKind::ValuePattern | EditableKind::TextPattern);
        let raw_val = if raw_val.as_deref().is_none_or(|s| s.trim().is_empty())
            && role == "combo_box"
            && state != ValueState::Protected
        {
            if let Some(sel_name) = try_read_selection_name(node) {
                state = ValueState::Known;
                Some(sel_name)
            } else {
                raw_val
            }
        } else {
            raw_val
        };
        let value = if focused && full_readback {
            raw_val
        } else if focused {
            raw_val.map(|s| truncate_chars(&s, PROMPT_VALUE_CHARS))
        } else {
            raw_val
                .map(|s| truncate_chars(s.trim(), PROMPT_VALUE_CHARS))
                .filter(|s| !s.is_empty())
        };
        (value, state, kind, focused)
    } else {
        let state = if cached_pw == Some(true) {
            ValueState::Protected
        } else {
            ValueState::Unavailable
        };
        (None, state, EditableKind::None, false)
    };

    let runtime_id = read_runtime_id(node);

    Some(UiElement {
        focused_text_input,
        id,
        role: role.into(),
        name: truncate_chars(name_str.trim(), MAX_NAME_CHARS),
        value,
        bounds,
        runtime_id,
        is_taskbar: false,
        automation_id,
        dialog_text: dialog_text.map(str::to_owned),
        value_state,
        editable_kind,
    })
}

/// Retained only on the synchronous dispatch thread. Drop the UIA interfaces
/// before the COM apartment guard (fields drop in declaration order).
pub(crate) struct FocusBinding {
    node: IUIAutomationElement,
    automation: IUIAutomation,
    expected: UiElement,
    window_identity: WindowIdentity,
    runtime_id: Option<Vec<i32>>,
    before_text: Option<String>,
    before_selection: Option<String>,
    _com: ComGuard,
}

/// An unrecognized rich editor can lack ValuePattern. Preserve draft-only
/// fallback for unknown editors, but fail closed on COM/UIA/password errors.
pub(crate) fn fallback_focus_is_unsafe() -> bool {
    let Ok(auto) = get_thread_automation() else {
        return true;
    };
    let Ok(node) = (unsafe { auto.GetFocusedElement() }) else {
        return true;
    };
    if is_password_or_under(&auto, &node) {
        return true;
    }
    let enabled = unsafe { node.CurrentIsEnabled() }.ok().map(|v| v.as_bool());
    let role = unsafe { node.CurrentControlType() }.ok().and_then(interactive_role);
    let value_readonly = unsafe {
        node.GetCurrentPattern(UIA_ValuePatternId)
            .and_then(|p| p.cast::<IUIAutomationValuePattern>())
            .and_then(|p| p.CurrentIsReadOnly())
    }
    .ok()
    .map(|v| v.as_bool());
    let text_readonly = unsafe {
        node.GetCurrentPattern(UIA_TextPatternId)
            .and_then(|p| p.cast::<IUIAutomationTextPattern>())
            .and_then(|p| p.DocumentRange())
            .and_then(|r| r.GetAttributeValue(UIA_IsReadOnlyAttributeId))
    }
    .ok()
    .and_then(|v| bool::try_from(&v).ok());
    let readonly = match (value_readonly, text_readonly) {
        (Some(true), _) | (_, Some(true)) => Some(true),
        (Some(false), _) | (_, Some(false)) => Some(false),
        _ => None,
    };
    super::reject_unsafe_fallback(Some(false), enabled, role, readonly)
}

impl FocusBinding {
    pub(crate) fn bind(expected: &UiElement, w: u32, h: u32) -> Option<Self> {
        let com = ComGuard::init_sta().ok()?;
        let automation = get_thread_automation().ok()?;
        let node = unsafe { automation.GetFocusedElement() }.ok()?;
        let current = read_control(&automation, &node, expected.id, w, h, false, true, true, None)?;
        let (x, y) = expected.center();
        if !current.focused_text_input || !is_compatible_target(expected, &current, x, y) {
            return None;
        }
        let runtime_id = current.runtime_id.clone();
        let (before_text, before_selection, _, _) =
            read_editable_text(&automation, &node, MAX_READBACK_CHARS, Some(false));
        let window_identity = current_window_identity();
        Some(Self {
            node,
            automation,
            expected: current,
            window_identity,
            runtime_id,
            before_text,
            before_selection,
            _com: com,
        })
    }

    #[allow(dead_code)]
    pub(crate) fn runtime_id(&self) -> Option<&[i32]> {
        self.runtime_id.as_deref()
    }

    pub(crate) fn holds_draft(&self, text: &str, w: u32, h: u32) -> bool {
        let Ok(node) = (unsafe { self.automation.GetFocusedElement() }) else {
            return false;
        };
        if !unsafe { self.automation.CompareElements(&self.node, &node) }.is_ok_and(|v| v.as_bool()) {
            return false;
        }
        let Some(now) = read_control(&self.automation, &node, self.expected.id, w, h, false, true, true, None) else {
            return false;
        };
        if super::same_field_holds_draft(&self.expected, &now, text) {
            return true;
        }
        if let (Some(before), Some(after)) = (&self.before_text, &now.value) {
            let selected = self.before_selection.as_deref().unwrap_or("");
            if !selected.is_empty() && super::replaced_selection(before, selected, text, after) {
                return true;
            }
        }
        false
    }

    /// Bounded foreground-only `SetFocus()` recovery when a wrapper click left
    /// keyboard focus off the bound non-password editable node.
    #[allow(dead_code)]
    pub(crate) fn try_set_focus_fallback(&self) -> Result<bool, String> {
        if self.window_identity.hwnd == 0 {
            return Err("No bound window identity for SetFocus fallback".into());
        }
        if current_window_identity() != self.window_identity {
            return Err("Foreground window changed before SetFocus fallback".into());
        }
        if is_password_or_under(&self.automation, &self.node) {
            return Err("Refusing SetFocus fallback on password-protected field".into());
        }
        if self.expected.editable_kind == EditableKind::None {
            return Err("Refusing SetFocus fallback on non-editable target".into());
        }
        unsafe { self.node.SetFocus() }
            .map_err(|e| format!("SetFocus fallback failed: {e}"))?;
        let focused = unsafe { self.automation.GetFocusedElement() }
            .map_err(|e| format!("GetFocusedElement after SetFocus failed: {e}"))?;
        let same = unsafe { self.automation.CompareElements(&self.node, &focused) }
            .is_ok_and(|v| v.as_bool());
        if same {
            return Ok(true);
        }
        if let (Some(expected_id), Some(actual_id)) = (&self.runtime_id, read_runtime_id(&focused)) {
            if !expected_id.is_empty() && expected_id == &actual_id {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// Returns `(role, name, dialog_text)` at physical coordinates `(x, y)` for `ClickXy` risk gating.
pub(super) fn hit_test_risk_context(
    x: i32,
    y: i32,
) -> (Option<String>, Option<String>, Option<String>) {
    let Ok(automation) = get_thread_automation() else {
        return (None, None, None);
    };
    let Ok(hit) = (unsafe { automation.ElementFromPoint(POINT { x, y }) }) else {
        return (None, None, None);
    };
    let dialog_text = find_enclosing_dialog_text(&automation, &hit);

    let mut role_out: Option<String> = None;
    let mut name_out: Option<String> = None;
    let walker = unsafe { automation.ControlViewWalker() }.ok();
    let mut current = hit;
    for _ in 0..8 {
        if is_password_or_under(&automation, &current) {
            return (Some("password".into()), None, dialog_text);
        }
        let role = unsafe { current.CurrentControlType() }
            .ok()
            .and_then(extended_role);
        let name = unsafe { current.CurrentName() }
            .ok()
            .map(|b| b.to_string())
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        if role_out.is_none() {
            role_out = role.map(str::to_owned);
        }
        if name_out.is_none() && name.is_some() {
            name_out = name;
        }
        if role.is_some_and(|r| !is_candidate_rich_editor_role(r) && r != "window")
            && name_out.is_some()
        {
            role_out = role.map(str::to_owned);
            break;
        }
        let Some(ref w) = walker else { break };
        let Ok(parent) = (unsafe { w.GetParentElement(&current) }) else {
            break;
        };
        current = parent;
    }

    (role_out, name_out.map(|s| truncate_chars(&s, MAX_NAME_CHARS)), dialog_text)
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
    // Include writable Document editors (e.g. Windows 11 Notepad RichEditD2DPT)
    // even when temporarily unfocused; read_control drops non-writable ones.
    let doc_cond = unsafe {
        automation.CreatePropertyCondition(
            UIA_ControlTypePropertyId,
            &VARIANT::from(UIA_DocumentControlTypeId.0),
        )
        .and_then(|c| automation.CreateOrCondition(&or_cond, &c))
    };
    let or_cond = doc_cond.unwrap_or(or_cond);
    // Static labels are not click targets. Only include Text exposing Invoke.
    let text_button = unsafe {
        let text = automation.CreatePropertyCondition(
            UIA_ControlTypePropertyId,
            &VARIANT::from(UIA_TextControlTypeId.0),
        );
        let invoke = automation.CreatePropertyCondition(
            UIA_IsInvokePatternAvailablePropertyId,
            &VARIANT::from(true),
        );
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
    let Ok(automation) = get_thread_automation() else {
        return false;
    };
    let (norm_x, norm_y) = crate::capture::physical_to_normalized(x, y, w, h);
    let matches_el = |candidate: &IUIAutomationElement, cached: bool| -> Option<bool> {
        read_control(&automation, candidate, expected.id, w, h, cached, true, true, None)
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
    let point = POINT { x, y };
    let Ok(mut node) = (unsafe { automation.ElementFromPoint(point) }) else {
        return false;
    };
    let Ok(walker) = (unsafe { automation.ControlViewWalker() }) else {
        return false;
    };
    let mut interactive_checked = 0u8;
    let mut container_checked = false;

    for _ in 0..=MAX_DEPTH {
        let Ok(ct) = (unsafe { node.CurrentControlType() }) else {
            return false;
        };
        if interactive_role(ct).is_some()
            && (ct != UIA_TextControlTypeId
                || unsafe { node.GetCurrentPattern(UIA_InvokePatternId) }.is_ok())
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
                    if let (Ok(cond), Ok(cache)) =
                        (build_interactive_condition(&automation), build_cache_request(&automation))
                    {
                        if let Ok(children) =
                            unsafe { node.FindAllBuildCache(TreeScope_Descendants, &cond, &cache) }
                        {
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
        let Ok(parent) = (unsafe { walker.GetParentElement(&node) }) else {
            break;
        };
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
) -> Option<String> {
    if hwnd.is_invalid() || budget == 0 {
        return None;
    }

    let root = match unsafe { automation.ElementFromHandle(hwnd) } {
        Ok(el) => el,
        Err(err) => {
            warn!("UIA ElementFromHandle failed, skipping window: {err}");
            return None;
        }
    };

    let dialog_text = if is_dialog_or_modal(&root) {
        extract_dialog_text(automation, &root)
    } else {
        None
    };

    let start_len = elements.len();

    // Prefer native server-side FindAll so deep WinUI 3 / Windows Settings panes
    // are captured quickly without BFS depth cutoff.
    if let (Ok(cond), Ok(cache)) =
        (build_interactive_condition(automation), build_cache_request(automation))
    {
        if let Ok(array) = unsafe { root.FindAllBuildCache(TreeScope_Descendants, &cond, &cache) } {
            if let Ok(len) = unsafe { array.Length() } {
                let scan_limit = len.max(0).min(MAX_FIND_ALL_SCAN as i32);
                for idx in 0..scan_limit {
                    if budget <= 100 && elements.len() - start_len >= budget {
                        break;
                    }
                    if let Ok(el) = unsafe { array.GetElement(idx) } {
                        if let Some(element) = read_control(
                            automation,
                            &el,
                            *next_id,
                            screen_w,
                            screen_h,
                            true,
                            false,
                            false,
                            dialog_text.as_deref(),
                        ) {
                            elements.push(element);
                            *next_id += 1;
                        }
                    }
                }
                if elements.len() > start_len {
                    return dialog_text;
                }
            }
        }
    }

    // Fallback BFS walk when FindAll is unsupported or returns empty.
    if walker.is_none() {
        *walker = unsafe { automation.ControlViewWalker() }.ok();
    }
    let Some(walker) = walker.as_ref() else {
        return dialog_text;
    };
    let mut queue: VecDeque<(IUIAutomationElement, usize)> = VecDeque::new();
    queue.push_back((root, 0));
    let mut visited = 0usize;

    while let Some((node, depth)) = queue.pop_front() {
        if visited >= max_nodes || elements.len() - start_len >= budget {
            break;
        }
        visited += 1;

        if let Some(element) = read_control(
            automation,
            &node,
            *next_id,
            screen_w,
            screen_h,
            false,
            false,
            false,
            dialog_text.as_deref(),
        ) {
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

    dialog_text
}

// Windows may open a link without granting foreground activation. Inspect only
// the visible document of matching browser windows. Never return page contents.
pub(crate) fn browser_search_loaded(
    site: &str,
    query: &str,
    expected: &reqwest::Url,
    blocked: &[String],
) -> bool {
    let mut automation: Option<IUIAutomation> = None;
    for class in [w!("Chrome_WidgetWin_1"), w!("MozillaWindowClass")] {
        let mut previous = None;
        for _ in 0..64 {
            let Ok(hwnd) = (unsafe { FindWindowExW(None, previous, class, PCWSTR::null()) }) else {
                break;
            };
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
                    let Ok(created) = get_thread_automation() else {
                        return false;
                    };
                    automation.insert(created)
                }
            };
            let Ok(doc) = (unsafe {
                auto.CreatePropertyCondition(
                    UIA_ControlTypePropertyId,
                    &VARIANT::from(UIA_DocumentControlTypeId.0),
                )
                .and_then(|condition| {
                    auto.ElementFromHandle(hwnd)?
                        .FindFirst(TreeScope_Descendants, &condition)
                })
            }) else {
                continue;
            };
            if !unsafe { doc.CurrentIsOffscreen() }.is_ok_and(|v| !v.as_bool()) {
                continue;
            }
            if is_password_or_under(auto, &doc) {
                continue;
            }
            if let Some((v, _)) = try_read_value_pattern(&doc) {
                if super::matches_search_url(expected, &v) {
                    return true;
                }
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

    let automation = match get_thread_automation() {
        Ok(instance) => instance,
        Err(err) => {
            warn!("UIA initialization failed, falling back to vision-only: {err}");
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
            let fg_dialog_text = collect_elements_from_hwnd(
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

            // Always inspect GetFocusedElement() directly so deep/rich editors
            // (Document, Group, Custom, Pane) beyond MAX_DEPTH / MAX_VISITED_NODES
            // are captured and promoted ahead of capping.
            if let Ok(focused_node) = unsafe { automation.GetFocusedElement() } {
                let focused_pid = unsafe { focused_node.CurrentProcessId() }
                    .ok()
                    .map(|p| p as u32);
                if focused_pid == Some(fg_pid) && focused_pid != Some(std::process::id()) {
                    let dialog_ctx = fg_dialog_text
                        .or_else(|| find_enclosing_dialog_text(&automation, &focused_node));
                    if let Some(focused_el) = read_control(
                        &automation,
                        &focused_node,
                        next_id,
                        screen_w,
                        screen_h,
                        false,
                        false,
                        true,
                        dialog_ctx.as_deref(),
                    ) {
                        next_id += 1;
                        if let Some(existing) = fg_elements.iter_mut().find(|el| {
                            if let (Some(a), Some(b)) = (&el.runtime_id, &focused_el.runtime_id) {
                                !a.is_empty() && a == b
                            } else {
                                false
                            }
                        }) {
                            *existing = focused_el;
                        } else {
                            fg_elements.push(focused_el);
                        }
                    }
                }
            }
        }
    }

    // Cache Windows Taskbar controls briefly (10s TTL) to avoid repeating
    // cross-process UIA walks on every step.
    let taskbar_clean = if has_taskbar {
        let cached = TASKBAR_CACHE.lock().ok().and_then(|guard| {
            guard
                .as_ref()
                .filter(|c| {
                    c.screen_w == screen_w
                        && c.screen_h == screen_h
                        && c.captured_at.elapsed() < TASKBAR_CACHE_TTL
                })
                .map(|c| c.elements.clone())
        });
        if let Some(items) = cached {
            items
        } else {
            let mut taskbar_elements = Vec::new();
            let _ = collect_elements_from_hwnd(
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
                el.is_taskbar = true;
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
