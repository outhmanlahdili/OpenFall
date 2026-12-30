use serde::{Deserialize, Serialize};

pub(crate) const MAX_OBSERVED_VALUE_CHARS: usize = 200;

#[cfg(windows)]
mod win32;

#[cfg(windows)]
pub(crate) use win32::{browser_search_loaded, fallback_focus_is_unsafe, FocusBinding};

pub(crate) fn matches_search_url(expected: &reqwest::Url, value: &str) -> bool {
    let Ok(actual) = reqwest::Url::parse(value) else { return false };
    fn host(url: &reqwest::Url) -> &str {
        let name = url.host_str().unwrap_or_default();
        name.strip_prefix("www.").unwrap_or(name)
    }
    actual.scheme() == "https" && actual.port().is_none()
        && actual.username().is_empty() && actual.password().is_none()
        && host(&actual) == host(expected)
        && actual.path().trim_end_matches('/') == expected.path().trim_end_matches('/')
        && expected.query_pairs().all(|pair| actual.query_pairs().any(|p| p == pair))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiElement {
    /// UIA confirmed keyboard focus and a writable, non-password value.
    #[serde(default)]
    pub focused_text_input: bool,
    pub id: u32,
    pub role: String,
    pub name: String,
    pub value: Option<String>,
    /// Bounding box in normalized [0..1000] coordinates: [left, top, right, bottom].
    pub bounds: [u32; 4],
}

impl UiElement {
    pub(crate) fn matches_point(&self, x: i32, y: i32, w: u32, h: u32) -> bool {
        #[cfg(windows)]
        {
            win32::matches_control_at(self, x, y, w, h)
        }
        #[cfg(not(windows))]
        {
            let _ = (x, y, w, h);
            false
        }
    }

    // UIA rectangles describe pixel edges, with exclusive right/bottom.
    // Preserve half-units until the final pixel conversion on high-DPI displays.
    pub(crate) fn physical_center(&self, width: u32, height: u32) -> (i32, i32) {
        let [l, t, r, b] = self.bounds;
        let axis = |a: u32, b: u32, size: u32| {
            (((u64::from(a.min(1000)) + u64::from(b.min(1000))) * u64::from(size)) / 2000)
                .min(u64::from(size.saturating_sub(1))) as i32
        };
        (axis(l, r, width), axis(t, b, height))
    }

    pub fn center(&self) -> (u32, u32) {
        let [l, t, r, b] = self.bounds;
        ((l + r) / 2, (t + b) / 2)
    }
}

pub(crate) fn invalidate_taskbar_cache() {
    #[cfg(windows)]
    win32::invalidate_taskbar_cache();
}

/// Captures interactive UI Automation elements from the foreground window.
///
/// Bounding rectangles are normalized into `[0..1000]` relative to `(screen_w, screen_h)`.
/// Gracefully returns `Ok(vec![])` if COM/UIA is unavailable or fails so callers can
/// fall back to pure vision seamlessly.
pub fn capture_foreground_elements(
    screen_w: u32,
    screen_h: u32,
    max_elements: usize,
) -> Result<Vec<UiElement>, String> {
    capture_for_goal(screen_w, screen_h, max_elements, "")
}

pub(crate) fn capture_for_goal(
    screen_w: u32, screen_h: u32, max_elements: usize, goal: &str,
) -> Result<Vec<UiElement>, String> {
    if screen_w == 0 || screen_h == 0 || max_elements == 0 {
        return Ok(Vec::new());
    }
    #[cfg(windows)]
    {
        win32::capture_foreground_elements(screen_w, screen_h, max_elements, goal)
    }
    #[cfg(not(windows))]
    {
        Ok(Vec::new())
    }
}

pub(crate) fn is_settings_goal(goal: &str) -> bool {
    let lower = goal.to_ascii_lowercase();
    lower.contains("settings") || lower.contains("ms-settings:")
}

/// Pure target-compatibility check used when re-verifying a UIA element right
/// before clicking. Handles WinUI wrappers, Explorer rows, browsers, and minor
/// hover/scroll layout drift without accepting unrelated controls.
pub fn is_compatible_target(
    expected: &UiElement,
    current: &UiElement,
    norm_x: u32,
    norm_y: u32,
) -> bool {
    let exp_name = expected.name.trim();
    let cur_name = current.name.trim();
    if !exp_name.eq_ignore_ascii_case(cur_name) || (matches!(expected.role.as_str(), "edit" | "combo_box") && expected.value != current.value) {
        return false;
    }

    let is_clickable_wrapper = |role: &str| {
        matches!(
            role,
            "button"
                | "text_button"
                | "hyperlink"
                | "list_item"
                | "tree_item"
                | "tab_item"
                | "menu_item"
                | "split_button"
                | "radio_button"
                | "checkbox"
        )
    };
    let role_ok = expected.role == current.role
        || (!exp_name.is_empty()
            && is_clickable_wrapper(&expected.role)
            && is_clickable_wrapper(&current.role));
    if !role_ok {
        return false;
    }

    let edge_ok = current
        .bounds
        .iter()
        .zip(expected.bounds)
        .all(|(a, b)| a.abs_diff(b) <= 8);
    if edge_ok {
        return true;
    }

    let [l, t, r, b] = current.bounds;
    let point_in_padded = norm_x >= l.saturating_sub(6)
        && norm_x <= r.saturating_add(6)
        && norm_y >= t.saturating_sub(6)
        && norm_y <= b.saturating_add(6);
    let (ex, ey) = expected.center();
    let (cx, cy) = current.center();
    point_in_padded && ex.abs_diff(cx) <= 24 && ey.abs_diff(cy) <= 24
}

/// Positive hazards only. A pane/document with no editable role can still be
/// an opaque editor, so it may receive a draft but cannot authorize Enter.
#[cfg(any(windows, test))]
fn reject_unsafe_fallback(password: Option<bool>, enabled: Option<bool>, role: Option<&str>, readonly: Option<bool>) -> bool {
    password == Some(true) || enabled == Some(false) || readonly == Some(true)
        || matches!(role, Some("button" | "checkbox" | "radio_button" | "slider" | "tab_item" | "split_button" | "menu_item" | "hyperlink"))
}

/// A combined type-and-submit action may not send pre-existing or partial
/// text. Exact, untruncated readback only; inaccessible views remain unknown.
#[cfg(any(windows, test))]
fn same_field_holds_draft(before: &UiElement, now: &UiElement, text: &str) -> bool {
    let intended = text;
    let (Some(old), Some(value)) = (&before.value, &now.value) else { return false };
    before.focused_text_input && now.focused_text_input && before.role == now.role
        && before.name == now.name
        && !intended.trim().is_empty()
        && intended.chars().count() < MAX_OBSERVED_VALUE_CHARS
        && old != value && value == intended
}

#[cfg(test)]
mod draft_dispatch_tests {
    use super::*;
    #[test]
    fn unknown_draft_fallback_never_overrules_a_known_unsafe_control() {
        assert!(reject_unsafe_fallback(Some(true), Some(true), Some("edit"), None));
        assert!(reject_unsafe_fallback(None, Some(false), None, None));
        assert!(reject_unsafe_fallback(None, Some(true), Some("edit"), Some(true)));
        assert!(reject_unsafe_fallback(None, Some(true), Some("button"), None));
        assert!(!reject_unsafe_fallback(Some(false), Some(true), None, None));
        assert!(!reject_unsafe_fallback(Some(false), Some(true), Some("text_button"), None));
    }

    #[test]
    fn enter_requires_the_exact_new_draft_in_the_original_readable_field() {
        let field = UiElement { focused_text_input: true, id: 3, role: "edit".into(),
            name: "Message".into(), value: Some(String::new()), bounds: [5, 40, 110, 90] };
        let text = "Bonjour مرحبا";
        let mut read = field.clone();
        read.value = Some(text.into());
        assert!(same_field_holds_draft(&field, &read, text));
        assert!(!same_field_holds_draft(&read, &read, text));
        read.name = "Other".into();
        assert!(!same_field_holds_draft(&field, &read, text));
        read.name = field.name.clone();
        read.bounds[3] += 16; // a multiline composer can grow on the same bound object
        assert!(same_field_holds_draft(&field, &read, text));
        read.value = Some(format!(" {text} "));
        assert!(!same_field_holds_draft(&field, &read, text));
        assert!(same_field_holds_draft(&field, &read, &format!(" {text} ")));
        read.value = Some(format!("old {text}"));
        assert!(!same_field_holds_draft(&field, &read, text));
        read.value = None;
        assert!(!same_field_holds_draft(&field, &read, text));
    }
}

/// Lower ranks win. Rank before capping so deep controls survive crowded pages.
pub(crate) fn priority(el: &UiElement, goal: &str) -> u8 {
    let name = el.name.to_lowercase();
    let goal_lower = goal.to_lowercase();
    if goal_lower
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| {
            word.len() >= 3
                && !matches!(
                    word,
                    "the" | "open" | "and" | "settings" | "windows" | "find" | "show" | "for"
                        | "locate" | "without" | "changing" | "anything"
                )
                && name.contains(word)
        })
    {
        return 0;
    }
    match el.role.as_str() {
        "edit" | "combo_box" => 1,
        "hyperlink" | "list_item" | "text_button" if !name.is_empty() => 2,
        _ if !name.is_empty() => 3,
        _ => 4,
    }
}

/// Filters noisy, empty, giant, or tiny UIA elements, deduplicates elements whose
/// centers fall within 10 normalized units on both axes, caps at `max_elements`,
/// and re-numbers IDs cleanly `1..=N`.
pub fn filter_and_dedup_elements(raw: Vec<UiElement>, max_elements: usize) -> Vec<UiElement> {
    if max_elements == 0 {
        return Vec::new();
    }

    let mut kept: Vec<UiElement> = Vec::with_capacity(raw.len().min(max_elements));
    for el in raw {
        let has_name = !el.name.trim().is_empty();
        let has_value = !el.value.as_deref().unwrap_or("").trim().is_empty();
        let is_input = matches!(el.role.as_str(), "edit" | "combo_box");
        if !has_name && !has_value && !is_input {
            continue;
        }

        let [l, t, r, b] = el.bounds;
        let w = r.saturating_sub(l);
        let h = b.saturating_sub(t);
        if w < 8 || h < 8 {
            continue;
        }
        if (w as u64) * (h as u64) > 650_000 {
            continue;
        }

        let (cx, cy) = el.center();
        if let Some(existing) = kept.iter_mut().find(|k| {
            let (kx, ky) = k.center();
            cx.abs_diff(kx) <= 10 && cy.abs_diff(ky) <= 10
        }) {
            let existing_is_input = matches!(existing.role.as_str(), "edit" | "combo_box");
            let replace_unnamed = existing.name.trim().is_empty() && has_name;
            let prefer_input = is_input && !existing_is_input && (has_name || has_value);
            if el.focused_text_input || (!existing.focused_text_input && (replace_unnamed || prefer_input)) {
                *existing = el;
            }
            continue;
        }

        kept.push(el);
    }

    kept.truncate(max_elements);
    for (idx, el) in kept.iter_mut().enumerate() {
        el.id = (idx + 1) as u32;
    }
    kept
}

/// Normalizes a physical pixel rectangle `[left, top, right, bottom]` into `[0..1000]`.
/// Returns `None` if the rectangle is degenerate (zero/negative area) or fully off-screen.
pub(crate) fn normalize_rect(
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    screen_w: u32,
    screen_h: u32,
) -> Option<[u32; 4]> {
    if screen_w == 0 || screen_h == 0 || right <= left || bottom <= top {
        return None;
    }
    let sw = screen_w as i32;
    let sh = screen_h as i32;
    if right <= 0 || bottom <= 0 || left >= sw || top >= sh {
        return None;
    }

    let cl = left.clamp(0, sw) as f64 / screen_w as f64;
    let ct = top.clamp(0, sh) as f64 / screen_h as f64;
    let cr = right.clamp(0, sw) as f64 / screen_w as f64;
    let cb = bottom.clamp(0, sh) as f64 / screen_h as f64;

    let nl = (cl * 1000.0).round().clamp(0.0, 1000.0) as u32;
    let nt = (ct * 1000.0).round().clamp(0.0, 1000.0) as u32;
    let nr = (cr * 1000.0).round().clamp(0.0, 1000.0) as u32;
    let nb = (cb * 1000.0).round().clamp(0.0, 1000.0) as u32;

    if nr <= nl || nb <= nt {
        return None;
    }
    Some([nl, nt, nr, nb])
}

pub(crate) fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{collected}...")
    } else {
        collected
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_element_center() {
        let el = UiElement {
            focused_text_input: false,
            id: 1,
            role: "button".into(),
            name: "OK".into(),
            value: None,
            bounds: [100, 200, 300, 400],
        };
        assert_eq!(el.center(), (200, 300));
        let odd = UiElement { bounds: [900, 900, 921, 921], ..el };
        assert_eq!(odd.physical_center(3840, 2160), (3496, 1966));
    }

    #[test]
    fn normalizes_and_clips_rects() {
        assert_eq!(
            normalize_rect(0, 0, 1920, 1080, 1920, 1080),
            Some([0, 0, 1000, 1000])
        );
        assert_eq!(
            normalize_rect(960, 540, 1440, 810, 1920, 1080),
            Some([500, 500, 750, 750])
        );
        // Partially off-screen gets clipped cleanly
        assert_eq!(
            normalize_rect(-50, 100, 192, 200, 1920, 1080),
            Some([0, 93, 100, 185])
        );
    }

    #[test]
    fn rejects_zero_or_offscreen_rects() {
        assert_eq!(normalize_rect(10, 10, 10, 50, 1920, 1080), None);
        assert_eq!(normalize_rect(10, 50, 50, 50, 1920, 1080), None);
        assert_eq!(normalize_rect(-100, -100, -10, -10, 1920, 1080), None);
        assert_eq!(normalize_rect(2000, 0, 2100, 100, 1920, 1080), None);
        assert_eq!(normalize_rect(0, 0, 100, 100, 0, 1080), None);
    }

    #[test]
    fn truncates_utf8_safely() {
        assert_eq!(truncate_chars("hello", 10), "hello");
        assert_eq!(truncate_chars("héllo world", 5), "héllo...");
    }

    fn make_el(id: u32, role: &str, name: &str, value: Option<&str>, bounds: [u32; 4]) -> UiElement {
        UiElement {
            focused_text_input: false,
            id,
            role: role.into(),
            name: name.into(),
            value: value.map(str::to_string),
            bounds,
        }
    }

    #[test]
    fn prioritizes_deep_settings_controls_before_capping() {
        let mut raw = vec![
            make_el(3, "button", "Help", None, [10, 10, 50, 50]),
            make_el(7, "edit", "Find a setting", None, [100, 10, 200, 50]),
            make_el(8, "hyperlink", "Advanced display", None, [300, 10, 400, 50]),
            make_el(9, "combo_box", "Choose a refresh rate", None, [500, 10, 600, 50]),
        ];
        raw.sort_by_cached_key(|el| priority(el, "open refresh rate in the settings"));
        let out = filter_and_dedup_elements(raw, 2);
        assert_eq!(out[0].name, "Choose a refresh rate");
        assert_eq!(out[1].name, "Find a setting");
        assert_eq!(out[1].id, 2);
    }

    #[test]
    fn filter_drops_empty_non_inputs_and_keeps_empty_edits() {
        let raw = vec![
            make_el(1, "button", "   ", None, [10, 10, 50, 50]),
            make_el(2, "list_item", "", Some("  "), [60, 10, 100, 50]),
            make_el(3, "edit", "", None, [110, 10, 200, 50]),
            make_el(4, "combo_box", "", None, [210, 10, 300, 50]),
            make_el(5, "button", "", Some("Submit"), [310, 10, 400, 50]),
        ];
        let out = filter_and_dedup_elements(raw, 10);
        let roles: Vec<&str> = out.iter().map(|e| e.role.as_str()).collect();
        assert_eq!(roles, vec!["edit", "combo_box", "button"]);
        assert_eq!(out.iter().map(|e| e.id).collect::<Vec<_>>(), vec![1, 2, 3]);
    }

    #[test]
    fn filter_drops_giant_and_tiny_rects() {
        let raw = vec![
            make_el(1, "button", "Giant", None, [0, 0, 900, 800]), // area = 720_000
            make_el(2, "button", "Thin", None, [10, 10, 17, 60]),  // w = 7
            make_el(3, "button", "Flat", None, [10, 10, 60, 17]),  // h = 7
            make_el(4, "button", "JustRight", None, [100, 100, 108, 108]), // 8x8
        ];
        let out = filter_and_dedup_elements(raw, 10);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].name, "JustRight");
        assert_eq!(out[0].id, 1);
    }

    #[test]
    fn filter_dedups_near_centers_prefers_named_caps_and_renumbers() {
        let raw = vec![
            make_el(10, "edit", "", Some("url"), [100, 100, 200, 140]), // center (150, 120)
            make_el(11, "button", "Address Bar", None, [104, 102, 204, 142]), // center (154, 122)
            make_el(12, "button", "First", None, [300, 100, 360, 140]), // center (330, 120)
            make_el(13, "button", "Duplicate", None, [308, 108, 368, 148]), // center (338, 128)
            make_el(14, "button", "Third", None, [500, 100, 560, 140]),
        ];
        let out = filter_and_dedup_elements(raw, 2);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].name, "Address Bar");
        assert_eq!(out[0].id, 1);
        assert_eq!(out[1].name, "First");
        assert_eq!(out[1].id, 2);
    }

    #[test]
    fn compatible_target_handles_wrappers_hover_drift_and_rejects_mismatch() {
        let original = make_el(1, "edit", "", Some("first"), [100,100,200,150]);
        let changed = make_el(1, "edit", "", Some("second"), original.bounds);
        assert!(!is_compatible_target(&original, &changed, 150, 125));
        let expected = make_el(4, "button", "Advanced display", None, [220, 400, 760, 460]);
        // WinUI/browser wrapper role equivalence + minor scroll drift + hover value churn
        let wrapped = make_el(9, "hyperlink", "advanced display", Some("focused"), [224, 406, 764, 466]);
        assert!(is_compatible_target(&expected, &wrapped, 490, 430));

        // Larger shift still accepted when click lands inside padded bounds and center drift <= 24
        let drifted = make_el(9, "list_item", "Advanced display", None, [232, 412, 772, 472]);
        assert!(is_compatible_target(&expected, &drifted, 490, 430));

        // Different name rejected
        let wrong_name = make_el(9, "button", "Graphics", None, [220, 400, 760, 460]);
        assert!(!is_compatible_target(&expected, &wrong_name, 490, 430));

        // Edit box never matches a clickable button wrapper
        let input = make_el(9, "edit", "Advanced display", None, [220, 400, 760, 460]);
        assert!(!is_compatible_target(&expected, &input, 490, 430));
    }

    #[test]
    fn prioritizes_mixed_case_goals_and_prefers_input_on_dedup() {
        let btn = make_el(1, "text_button", "Bluetooth", None, [100, 100, 200, 140]);
        let edit = make_el(2, "edit", "Bluetooth filter", Some("on"), [102, 102, 202, 142]);
        assert_eq!(priority(&btn, "Open Bluetooth Settings"), 0);
        let deduped = filter_and_dedup_elements(vec![btn, edit], 5);
        assert_eq!(deduped.len(), 1);
        assert_eq!(deduped[0].role, "edit");
        assert_eq!(deduped[0].value.as_deref(), Some("on"));
    }

    #[test]
    fn normalizes_rects_across_dpi_and_negative_monitor_offsets() {
        for scale in [100, 125, 150, 200] {
            let (w, h) = (16 * scale, 12 * scale);
            assert_eq!(
                normalize_rect(w / 4, h / 4, w / 2, h / 2, w as u32, h as u32),
                Some([250, 250, 500, 500])
            );
        }
        // 150% DPI 2560x1600 monitor
        assert_eq!(normalize_rect(1280, 800, 1920, 1200, 2560, 1600), Some([500, 500, 750, 750]));
        // 200% DPI 3840x2160 monitor
        assert_eq!(normalize_rect(960, 540, 2880, 1620, 3840, 2160), Some([250, 250, 750, 750]));
        // Secondary monitor to the left (negative coordinates) is fully outside primary
        assert_eq!(normalize_rect(-1920, 0, -100, 1080, 1920, 1080), None);
        // Window spanning left edge onto primary monitor clips cleanly at 0
        assert_eq!(normalize_rect(-400, 100, 480, 300, 1920, 1080), Some([0, 93, 250, 278]));
    }
}
