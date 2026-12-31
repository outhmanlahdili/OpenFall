#[cfg(windows)]
mod win32;

/// Unique marker stamped into `SendInput` `dwExtraInfo` on every event injected
/// by OpenFall so low-level hooks can tell OpenFall input apart from third-party
/// injected input or human takeover.
pub const OPENFALL_EVENT_TAG: usize = 0x4F46_414C;

/// Adaptive inter-cluster typing delay for RichEdit / Document / long drafts.
pub const TYPE_GAP_MS: u64 = 15;
pub const DEFAULT_TYPE_CHUNK_CLUSTERS: usize = 8;
pub const LONG_DRAFT_PACING_THRESHOLD: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TypePacing {
    pub gap_ms: u64,
    pub chunk_size: usize,
}

impl Default for TypePacing {
    fn default() -> Self {
        Self {
            gap_ms: 0,
            chunk_size: DEFAULT_TYPE_CHUNK_CLUSTERS,
        }
    }
}

impl TypePacing {
    /// Chooses adaptive pacing: `15ms` gap for `Document`/RichEdit targets or
    /// drafts longer than 40 clusters, with chunks capped at `<= 8` clusters.
    pub fn for_target(is_rich_or_document: bool, cluster_count: usize) -> Self {
        let gap_ms = if is_rich_or_document || cluster_count > LONG_DRAFT_PACING_THRESHOLD {
            TYPE_GAP_MS
        } else {
            0
        };
        Self {
            gap_ms,
            chunk_size: DEFAULT_TYPE_CHUNK_CLUSTERS,
        }
    }

    pub fn normalized(self) -> Self {
        Self {
            gap_ms: self.gap_ms,
            chunk_size: self.chunk_size.clamp(1, DEFAULT_TYPE_CHUNK_CLUSTERS),
        }
    }
}

/// Returns `true` when any user modifier key (Ctrl/Alt/Shift/Win) is currently pressed.
pub fn is_user_modifier_held() -> bool {
    #[cfg(windows)]
    {
        win32::is_user_modifier_held()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Returns `true` if `text` contains a line break that could accidentally submit
/// single-line chat composers when `press_enter` is `false`.
pub fn has_embedded_newline(text: &str) -> bool {
    text.contains('\n') || text.contains('\r')
}

/// Formats a clear diagnostic error when `SendInput` injects fewer events than requested.
pub fn send_input_uipi_error(sent: u32, expected: usize, last_error: u32) -> String {
    if sent == 0 || last_error == 5 {
        format!(
            "SendInput injected {sent}/{expected} events: blocked by UIPI / elevation mismatch (Win32 error {last_error}). Focus a non-elevated window or run OpenFall at matching elevation."
        )
    } else {
        format!(
            "SendInput injected {sent}/{expected} events (partial delivery, possible UIPI / elevation mismatch, Win32 error {last_error})."
        )
    }
}

/// Verifies that the current foreground window matches the observed `WindowIdentity`.
pub fn check_foreground_identity(expected: &crate::uia::WindowIdentity) -> Result<(), String> {
    let current = crate::uia::current_window_identity();
    if current != *expected {
        return Err(format!(
            "Foreground window changed during input (expected hwnd={} pid={}, got hwnd={} pid={}).",
            expected.hwnd, expected.pid, current.hwnd, current.pid
        ));
    }
    Ok(())
}

/// Types `text` as grapheme-atomic clusters with adaptive pacing, chunking (`<= 8`
/// clusters per chunk), modifier checks, foreground-identity verification, and
/// abort checks between chunks.
pub fn type_text_paced(
    text: &str,
    pacing: TypePacing,
    expected_window: Option<&crate::uia::WindowIdentity>,
    should_abort: impl Fn() -> bool,
) -> Result<(), String> {
    if text.is_empty() {
        return Ok(());
    }
    let pacing = pacing.normalized();
    let clusters = plan_type_text_clusters(text);
    if clusters.is_empty() {
        return Ok(());
    }

    let check_guards = || -> Result<(), String> {
        if should_abort() {
            return Err("Typing aborted before completion.".into());
        }
        if is_user_modifier_held() {
            return Err("User modifier key is held; typing aborted to prevent unintended shortcuts.".into());
        }
        if let Some(expected) = expected_window {
            check_foreground_identity(expected)?;
        }
        Ok(())
    };

    check_guards()?;

    let mut sent_clusters = 0usize;
    for chunk in clusters.chunks(pacing.chunk_size) {
        check_guards()?;
        for cluster in chunk {
            if should_abort() {
                return Err("Typing aborted before completion.".into());
            }
            if pacing.gap_ms > 0 && sent_clusters > 0 {
                std::thread::sleep(std::time::Duration::from_millis(pacing.gap_ms));
                check_guards()?;
            }
            #[cfg(windows)]
            {
                win32::send_text_cluster(cluster)?;
            }
            #[cfg(not(windows))]
            {
                let _ = cluster;
                return Err("Input automation is only supported on Windows".into());
            }
            sent_clusters += 1;
        }
    }
    Ok(())
}

#[cfg(windows)]
pub(crate) use win32::click_at_cursor;
#[cfg(not(windows))]
pub(crate) fn click_at_cursor(_: i32, _: i32, _: MouseButton, _: bool) -> Result<(), String> {
    Err("Input automation is only supported on Windows".into())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

/// Generates smooth interpolated points between two screen positions for natural mouse movement.
pub fn lerp_cursor_path(from: (i32, i32), to: (i32, i32), steps: u32) -> Vec<(i32, i32)> {
    let steps = steps.max(1);
    let dx = to.0 as i64 - from.0 as i64;
    let dy = to.1 as i64 - from.1 as i64;
    (1..=steps)
        .map(|i| {
            let t = i as f64 / steps as f64;
            // Smoothstep easing for natural deceleration
            let eased = t * t * (3.0 - 2.0 * t);
            let x = from.0 as f64 + dx as f64 * eased;
            let y = from.1 as f64 + dy as f64 * eased;
            (x.round() as i32, y.round() as i32)
        })
        .collect()
}

/// Maps a human-readable key name (case-insensitive) to its Windows Virtual-Key code.
pub fn parse_virtual_key(key_name: &str) -> Option<u16> {
    if key_name == " " {
        return Some(0x20); // VK_SPACE
    }
    let trimmed = key_name.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    match lower.as_str() {
        "enter" | "return" => Some(0x0D),
        "tab" => Some(0x09),
        "escape" | "esc" => Some(0x1B),
        "space" | "spacebar" => Some(0x20),
        "backspace" | "back" => Some(0x08),
        "delete" | "del" => Some(0x2E),
        "ctrl" | "control" => Some(0x11),
        "alt" | "menu" => Some(0x12),
        "shift" => Some(0x10),
        "win" | "super" | "meta" | "windows" | "lwin" => Some(0x5B),
        "rwin" => Some(0x5C),
        "up" | "arrowup" => Some(0x26),
        "down" | "arrowdown" => Some(0x28),
        "left" | "arrowleft" => Some(0x25),
        "right" | "arrowright" => Some(0x27),
        "home" => Some(0x24),
        "end" => Some(0x23),
        "pageup" | "pgup" => Some(0x21),
        "pagedown" | "pgdn" => Some(0x22),
        "insert" | "ins" => Some(0x2D),
        "f1" => Some(0x70),
        "f2" => Some(0x71),
        "f3" => Some(0x72),
        "f4" => Some(0x73),
        "f5" => Some(0x74),
        "f6" => Some(0x75),
        "f7" => Some(0x76),
        "f8" => Some(0x77),
        "f9" => Some(0x78),
        "f10" => Some(0x79),
        "f11" => Some(0x7A),
        "f12" => Some(0x7B),
        s if s.len() == 1 => {
            let b = s.as_bytes()[0];
            if b.is_ascii_lowercase() {
                Some(b.to_ascii_uppercase() as u16)
            } else if b.is_ascii_digit() {
                Some(b as u16)
            } else {
                None
            }
        }
        _ => None,
    }
}

pub(crate) fn is_extended_vk(vk: u16) -> bool {
    matches!(
        vk,
        0x21..=0x28 // Prior, Next, End, Home, Left, Up, Right, Down
            | 0x2D  // Insert
            | 0x2E  // Delete
            | 0x5B  // LWin
            | 0x5C  // RWin
    )
}

/// Maps physical screen pixel coordinates `(x, y)` to Win32 `0..=65535`
/// absolute mouse coordinates for `SendInput(MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE)`.
pub fn physical_to_absolute_mouse(x: i32, y: i32, screen_w: u32, screen_h: u32) -> (i32, i32) {
    // SendInput maps each bucket of the 16-bit range to one physical pixel.
    fn axis(pixel: i32, size: u32) -> i32 {
        if size <= 1 || pixel <= 0 {
            0
        } else if pixel as u32 >= size - 1 {
            65535
        } else {
            ((i64::from(pixel) * 65536 + 32768) / i64::from(size)) as i32
        }
    }
    (axis(x, screen_w), axis(y, screen_h))
}

pub(crate) fn speed_to_motion_params(speed_percent: u8) -> (u32, u64) {
    let clamped = speed_percent.clamp(10, 100);
    // 100% -> 2 steps @ 1ms; 70% -> 6 steps @ 3ms; 10% -> 14 steps @ 8ms
    let t = (100 - clamped) as f64 / 90.0;
    let steps = (2.0 + t * 12.0).round() as u32;
    let delay_ms = (1.0 + t * 7.0).round() as u64;
    (steps, delay_ms)
}

pub fn get_cursor_pos() -> Result<(i32, i32), String> {
    #[cfg(windows)]
    {
        win32::get_cursor_pos()
    }
    #[cfg(not(windows))]
    {
        Err("Input automation is only supported on Windows".into())
    }
}

pub fn move_mouse_smooth(x: i32, y: i32, speed_percent: u8) -> Result<(), String> {
    #[cfg(windows)]
    {
        win32::move_mouse_smooth(x, y, speed_percent)
    }
    #[cfg(not(windows))]
    {
        let _ = (x, y, speed_percent);
        Err("Input automation is only supported on Windows".into())
    }
}

pub fn click(
    x: i32,
    y: i32,
    button: MouseButton,
    double: bool,
    speed_percent: u8,
) -> Result<(), String> {
    #[cfg(windows)]
    {
        win32::click(x, y, button, double, speed_percent)
    }
    #[cfg(not(windows))]
    {
        let _ = (x, y, button, double, speed_percent);
        Err("Input automation is only supported on Windows".into())
    }
}

pub fn drag(
    from_x: i32,
    from_y: i32,
    to_x: i32,
    to_y: i32,
    speed_percent: u8,
) -> Result<(), String> {
    #[cfg(windows)]
    {
        win32::drag(from_x, from_y, to_x, to_y, speed_percent)
    }
    #[cfg(not(windows))]
    {
        let _ = (from_x, from_y, to_x, to_y, speed_percent);
        Err("Input automation is only supported on Windows".into())
    }
}

pub fn scroll(delta_y: i32) -> Result<(), String> {
    #[cfg(windows)]
    {
        win32::scroll(delta_y)
    }
    #[cfg(not(windows))]
    {
        let _ = delta_y;
        Err("Input automation is only supported on Windows".into())
    }
}

pub fn type_text(text: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        win32::type_text(text)
    }
    #[cfg(not(windows))]
    {
        let _ = text;
        Err("Input automation is only supported on Windows".into())
    }
}

pub fn press_key(key_name: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        win32::press_key(key_name)
    }
    #[cfg(not(windows))]
    {
        let _ = key_name;
        Err("Input automation is only supported on Windows".into())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TextKeyEvent {
    Vk(u16),
    UnicodeUnits([u16; 2], usize),
}

impl TextKeyEvent {
    pub(crate) fn input_event_count(self) -> usize {
        match self {
            Self::Vk(_) => 2,
            Self::UnicodeUnits(_, len) => len * 2,
        }
    }
}

fn is_regional_indicator(ch: char) -> bool {
    matches!(ch as u32, 0x1F1E6..=0x1F1FF)
}

fn is_skin_tone_modifier(ch: char) -> bool {
    matches!(ch as u32, 0x1F3FB..=0x1F3FF)
}

fn is_combining_or_extend(ch: char) -> bool {
    let cp = ch as u32;
    matches!(
        cp,
        0x0300..=0x036F   // Combining Diacritical Marks
            | 0x0483..=0x0489 // Cyrillic combining
            | 0x0591..=0x05BD // Hebrew marks
            | 0x05BF
            | 0x05C1..=0x05C2
            | 0x05C4..=0x05C5
            | 0x05C7
            | 0x0610..=0x061A // Arabic marks
            | 0x064B..=0x065F
            | 0x0670
            | 0x06D6..=0x06DC
            | 0x06DF..=0x06E4
            | 0x06E7..=0x06E8
            | 0x06EA..=0x06ED
            | 0x0711
            | 0x0730..=0x074A // Syriac
            | 0x07A6..=0x07B0 // Thaana
            | 0x0900..=0x0903 // Devanagari
            | 0x093A..=0x094F
            | 0x0951..=0x0957
            | 0x0962..=0x0963
            | 0x0E31 | 0x0E34..=0x0E3A | 0x0E47..=0x0E4E // Thai
            | 0x1AB0..=0x1AFF // Combining Diacritical Marks Extended
            | 0x1DC0..=0x1DFF // Combining Diacritical Marks Supplement
            | 0x20D0..=0x20FF // Combining Diacritical Marks for Symbols (incl. 20E3 keycap)
            | 0xFE00..=0xFE0F // Variation Selectors (incl. VS16 U+FE0F)
            | 0xFE20..=0xFE2F // Combining Half Marks
            | 0x1F3FB..=0x1F3FF // Emoji Fitzpatrick skin tone modifiers
            | 0xE0020..=0xE007F // Emoji tag sequences (e.g. subdivisions)
            | 0xE0100..=0xE01EF // Variation Selectors Supplement
    )
}

/// Splits `text` into grapheme-cluster-atomic strings so surrogate pairs, ZWJ
/// emoji sequences, paired regional-indicator flags, keycaps, CRLF pairs, and
/// combining marks are never split across `SendInput` calls.
pub fn plan_type_text_clusters(text: &str) -> Vec<String> {
    let mut clusters = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(first) = chars.next() {
        let mut cluster = String::new();
        cluster.push(first);

        if first == '\r' {
            if chars.peek() == Some(&'\n') {
                cluster.push(chars.next().unwrap());
            }
            clusters.push(cluster);
            continue;
        }

        if is_regional_indicator(first) {
            if let Some(&next) = chars.peek() {
                if is_regional_indicator(next) {
                    cluster.push(chars.next().unwrap());
                }
            }
            clusters.push(cluster);
            continue;
        }

        // Consume trailing combining marks, variation selectors, skin tones, and ZWJ chains.
        loop {
            match chars.peek().copied() {
                Some('\u{200D}') => {
                    cluster.push(chars.next().unwrap());
                    // Join the following base character of the ZWJ sequence (if present).
                    if let Some(joined) = chars.next() {
                        cluster.push(joined);
                    } else {
                        break;
                    }
                }
                Some(next) if is_combining_or_extend(next) || is_skin_tone_modifier(next) => {
                    cluster.push(chars.next().unwrap());
                }
                _ => break,
            }
        }

        clusters.push(cluster);
    }
    clusters
}

/// Plans keyboard events for `type_text`, normalizing CRLF/CR/LF to `VK_RETURN`,
/// tabs to `VK_TAB`, skipping other control characters, and keeping UTF-16
/// surrogate pairs grouped so they are never split across `SendInput` batches.
pub(crate) fn plan_type_text_events(text: &str) -> Vec<TextKeyEvent> {
    let mut events = Vec::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                events.push(TextKeyEvent::Vk(0x0D));
            }
            '\n' => events.push(TextKeyEvent::Vk(0x0D)),
            '\t' => events.push(TextKeyEvent::Vk(0x09)),
            c if c.is_control() => {}
            c => {
                let mut buf = [0u16; 2];
                let len = c.encode_utf16(&mut buf).len();
                events.push(TextKeyEvent::UnicodeUnits(buf, len));
            }
        }
    }
    events
}

pub(crate) fn is_window_eligible_for_maximize(
    pid: u32,
    own_pid: u32,
    is_own_title: bool,
    is_visible: bool,
    has_maximize_box: bool,
    is_zoomed: bool,
    is_iconic: bool,
) -> bool {
    pid != 0
        && pid != own_pid
        && !is_own_title
        && is_visible
        && has_maximize_box
        && !is_zoomed
        && !is_iconic
}

pub(crate) fn is_win_up_maximize_hotkey(keys: &[String]) -> bool {
    if keys.len() != 2 {
        return false;
    }
    let a = keys[0].trim().to_ascii_lowercase();
    let b = keys[1].trim().to_ascii_lowercase();
    let is_win = matches!(a.as_str(), "win" | "super" | "meta" | "windows" | "lwin" | "rwin");
    is_win && b == "up"
}

pub fn hotkey(keys: &[String]) -> Result<(), String> {
    #[cfg(windows)]
    {
        win32::hotkey(keys)
    }
    #[cfg(not(windows))]
    {
        let _ = keys;
        Err("Input automation is only supported on Windows".into())
    }
}

/// Web URLs and a closed set of Windows Settings pages. Never accept URI parameters.
pub fn validate_open_url(url: &str) -> Result<String, String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err("URL must not be empty".into());
    }
    let lower = trimmed.to_ascii_lowercase();
    if let Some(page) = lower.strip_prefix("ms-settings:") {
        if trimmed == url && matches!(page,
            "" | "display" | "display-advanced" | "sound" | "bluetooth" | "network-wifi"
            | "windowsupdate" | "powersleep" | "appsfeatures" | "personalization"
            | "mousetouchpad" | "typing" | "privacy" | "storagesense" | "about"
        ) {
            return Ok(lower);
        }
        return Err("Unsupported Settings page. Use Find a setting instead.".into());
    }
    if !(lower.starts_with("https://") || lower.starts_with("http://")) {
        return Err("Use an HTTP(S) URL or a supported ms-settings: page".into());
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("URL contains invalid whitespace or control characters".into());
    }
    let parsed = reqwest::Url::parse(trimmed).map_err(|_| "Invalid web address")?;
    if !matches!(parsed.scheme(), "http" | "https")
        || !parsed.has_host()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || trimmed.contains(['\\', '"', '<', '>'])
    {
        return Err("Use a web address without embedded credentials or invalid characters".into());
    }
    Ok(trimmed.to_string())
}

/// Returns `true` if a string contains shell metacharacters unsafe for `cmd.exe /C start`.
#[cfg(windows)]
pub(crate) fn has_shell_metachar(s: &str) -> bool {
    s.chars().any(|c| {
        matches!(
            c,
            '&' | '|' | ';' | '<' | '>' | '^' | '%' | '!' | '(' | ')' | '"' | '\'' | '`' | '$' | '\r' | '\n'
        )
    })
}

pub(crate) const OPENFALL_PROFILE_QUERY_PREFIX: &str = "--openfall-profile-query=";

fn is_safe_profile_text(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && !s.chars().any(|c| {
            c.is_control()
                || matches!(
                    c,
                    '&' | '|' | ';' | '<' | '>' | '^' | '%' | '!' | '(' | ')' | '`' | '$'
                )
        })
}

fn is_safe_profile_dir_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 64
        && key == key.trim()
        && !key.starts_with('-')
        && !key.starts_with('.')
        && !key.ends_with('.')
        && !key.contains("..")
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '_' | '.' | '-'))
}

fn strip_matching_quotes(s: &str) -> &str {
    let t = s.trim();
    if t.len() >= 2
        && ((t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\'')))
    {
        &t[1..t.len() - 1]
    } else {
        t
    }
}

/// Parses safe Chromium profile launch requests such as:
/// - `chrome --profile-directory="Outhman Lahdili"`
/// - `google chrome --profile-directory=Profile 1`
/// - `chrome with Outhman Lahdili profile`
/// - `edge profile Work`
pub fn parse_chromium_profile_request(name: &str) -> Option<(&'static str, String)> {
    let trimmed = name.trim();
    let lower = trimmed.to_ascii_lowercase();
    let (exe, rest_start) = [
        ("google chrome", "chrome.exe"),
        ("chrome.exe", "chrome.exe"),
        ("chrome", "chrome.exe"),
        ("microsoft edge", "msedge.exe"),
        ("msedge.exe", "msedge.exe"),
        ("edge", "msedge.exe"),
    ]
    .into_iter()
    .find_map(|(prefix, exe)| {
        let after = lower.strip_prefix(prefix)?;
        if after.starts_with(char::is_whitespace) {
            Some((exe, prefix.len()))
        } else {
            None
        }
    })?;

    let rest = trimmed[rest_start..].trim();
    let rest_lower = rest.to_ascii_lowercase();
    let raw_query = if let Some(after_flag) = rest_lower.strip_prefix("--profile-directory=") {
        let offset = rest.len() - after_flag.len();
        strip_matching_quotes(&rest[offset..])
    } else if let Some(after_flag) = rest_lower.strip_prefix("--profile-directory ") {
        let offset = rest.len() - after_flag.len();
        strip_matching_quotes(&rest[offset..])
    } else if let Some(after_with) = rest_lower.strip_prefix("with ") {
        let offset = rest.len() - after_with.len();
        let inner = rest[offset..].trim();
        let inner_lower = inner.to_ascii_lowercase();
        let before_profile = inner_lower.strip_suffix(" profile")?;
        strip_matching_quotes(&inner[..before_profile.len()])
    } else {
        let after_prof = rest_lower.strip_prefix("profile ")?;
        let offset = rest.len() - after_prof.len();
        strip_matching_quotes(&rest[offset..])
    };

    let query = raw_query.trim();
    if query.is_empty() || query.contains('"') || query.contains('\'') || !is_safe_profile_text(query)
    {
        return None;
    }
    Some((exe, query.to_string()))
}

fn levenshtein_distance(a: &str, b: &str) -> usize {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    if a_chars.is_empty() {
        return b_chars.len();
    }
    if b_chars.is_empty() {
        return a_chars.len();
    }
    let mut prev: Vec<usize> = (0..=b_chars.len()).collect();
    let mut curr = vec![0usize; b_chars.len() + 1];
    for (i, ca) in a_chars.iter().enumerate() {
        curr[0] = i + 1;
        for (j, cb) in b_chars.iter().enumerate() {
            let cost = usize::from(ca != cb);
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[b_chars.len()]
}

fn fuzzy_profile_matches(query_lower: &str, candidate_lower: &str) -> bool {
    let q_tokens: Vec<&str> = query_lower.split_whitespace().collect();
    let c_tokens: Vec<&str> = candidate_lower.split_whitespace().collect();
    if q_tokens.is_empty() || c_tokens.is_empty() {
        return false;
    }
    q_tokens.iter().all(|qt| {
        c_tokens.iter().any(|ct| {
            if ct == qt {
                return true;
            }
            if qt.len() >= 4 && ct.len() >= 4 {
                let max_dist = if qt.len() >= 6 && ct.len() >= 6 { 2 } else { 1 };
                levenshtein_distance(qt, ct) <= max_dist
            } else {
                false
            }
        })
    })
}

/// Resolves a requested profile display name, email, or typo against Chromium's
/// `Local State` JSON (`profile.info_cache`), returning a validated directory key
/// such as `"Default"` or `"Profile 1"`.
pub fn resolve_chromium_profile_dir(local_state_json: &str, requested: &str) -> Option<String> {
    let query = requested.trim().to_lowercase();
    if query.is_empty() {
        return None;
    }
    let query_is_email = query.contains('@');
    let root: serde_json::Value = serde_json::from_str(local_state_json).ok()?;
    let cache = root.get("profile")?.get("info_cache")?.as_object()?;

    let candidates: Vec<(&str, Vec<String>)> = cache
        .iter()
        .filter(|(dir_key, _)| is_safe_profile_dir_key(dir_key))
        .map(|(dir_key, info)| {
            let mut fields = vec![dir_key.to_lowercase()];
            for field in ["name", "gaia_name", "shortcut_name", "user_name"] {
                if let Some(val) = info.get(field).and_then(serde_json::Value::as_str) {
                    let v = val.trim().to_lowercase();
                    if !v.is_empty() {
                        fields.push(v);
                    }
                }
            }
            (dir_key.as_str(), fields)
        })
        .collect();

    // A tie at the best matching tier must never choose an arbitrary account.
    for tier in 0..3 {
        let mut matches = candidates.iter().filter(|(_, fields)| {
            fields.iter().any(|f| match tier {
                0 => f == &query,
                1 => {
                    f.contains(&query)
                        || (!query_is_email && f.len() >= 4 && query.contains(f.as_str()))
                }
                _ => !query_is_email && fuzzy_profile_matches(&query, f),
            })
        });
        if let Some((key, _)) = matches.next() {
            return matches.next().is_none().then(|| (*key).to_string());
        }
    }
    None
}

/// Resolves a friendly desktop app name (or safe executable name) to a Windows launch target.
pub fn resolve_app_target(name: &str) -> Result<(String, Vec<String>), String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("App name must not be empty".into());
    }
    if let Some((browser_exe, profile_query)) = parse_chromium_profile_request(trimmed) {
        return Ok((
            browser_exe.to_string(),
            vec![format!("{OPENFALL_PROFILE_QUERY_PREFIX}{profile_query}")],
        ));
    }
    let lower = trimmed.to_ascii_lowercase();
    let mapped = match lower.as_str() {
        "chrome" | "google chrome" => ("chrome.exe", vec![]),
        "edge" | "microsoft edge" => ("msedge.exe", vec![]),
        "firefox" => ("firefox.exe", vec![]),
        "notepad" => ("notepad.exe", vec![]),
        "calculator" | "calc" => ("calc.exe", vec![]),
        "explorer" | "file explorer" | "files" => ("explorer.exe", vec![]),
        "settings" | "windows settings" => ("ms-settings:", vec![]),
        "refresh rate" | "display refresh rate" | "advanced display" | "advanced display settings" => {
            ("ms-settings:display-advanced", vec![])
        }
        "display" | "display settings" | "screen resolution" => ("ms-settings:display", vec![]),
        "sound" | "sound settings" | "audio settings" => ("ms-settings:sound", vec![]),
        "bluetooth" | "bluetooth settings" => ("ms-settings:bluetooth", vec![]),
        "wifi" | "wi-fi" | "network" | "network settings" => ("ms-settings:network-wifi", vec![]),
        "windows update" | "update settings" => ("ms-settings:windowsupdate", vec![]),
        "power" | "power settings" | "battery" => ("ms-settings:powersleep", vec![]),
        "apps" | "installed apps" => ("ms-settings:appsfeatures", vec![]),
        "personalization" | "wallpaper" | "themes" => ("ms-settings:personalization", vec![]),
        "mouse settings" | "touchpad" => ("ms-settings:mousetouchpad", vec![]),
        "keyboard settings" => ("ms-settings:typing", vec![]),
        "privacy" | "privacy settings" => ("ms-settings:privacy", vec![]),
        "storage" | "storage settings" => ("ms-settings:storagesense", vec![]),
        "about" | "system info" => ("ms-settings:about", vec![]),
        "task manager" | "taskmgr" => ("taskmgr.exe", vec![]),
        "paint" | "mspaint" => ("mspaint.exe", vec![]),
        "terminal" | "windows terminal" | "wt" => ("wt.exe", vec![]),
        "powershell" => ("powershell.exe", vec![]),
        "cmd" | "command prompt" => ("cmd.exe", vec![]),
        "vscode" | "vs code" | "visual studio code" | "code" => ("code.exe", vec![]),
        "spotify" => ("spotify:", vec![]),
        "discord" => ("discord:", vec![]),
        "word" | "microsoft word" => ("winword.exe", vec![]),
        "excel" | "microsoft excel" => ("excel.exe", vec![]),
        _ => {
            if lower.starts_with("ms-settings:") {
                return Ok((validate_open_url(name)?, Vec::new()));
            }
            // Allow safe alphanumeric executable / protocol names with no shell metacharacters.
            let is_safe = trimmed.len() <= 64
                && !trimmed.starts_with('-')
                && !trimmed.contains("..")
                && trimmed
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.'));
            if !is_safe {
                return Err(format!("Unsafe or unsupported app name: '{trimmed}'"));
            }
            return Ok((trimmed.to_string(), Vec::new()));
        }
    };
    Ok((
        mapped.0.to_string(),
        mapped.1.into_iter().map(str::to_string).collect(),
    ))
}

pub fn open_app(name: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        win32::open_app(name)
    }
    #[cfg(not(windows))]
    {
        let _ = name;
        Err("Opening apps is only supported on Windows".into())
    }
}

pub fn open_url(url: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        win32::open_url(url)
    }
    #[cfg(not(windows))]
    {
        let _ = url;
        Err("Opening URLs is only supported on Windows".into())
    }
}

/// Maximizes the current foreground window if it has a maximize button,
/// is not already maximized, and does not belong to OpenFall.
pub fn maximize_foreground_if_resizable() -> bool {
    #[cfg(windows)]
    {
        win32::maximize_foreground_if_resizable()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smooth_path_ends_at_target() {
        let path = lerp_cursor_path((0, 0), (100, 200), 5);
        assert_eq!(path.len(), 5);
        assert_eq!(*path.last().unwrap(), (100, 200));
    }

    #[test]
    fn parses_named_virtual_keys_case_insensitively() {
        assert_eq!(parse_virtual_key("enter"), Some(0x0D));
        assert_eq!(parse_virtual_key("RETURN"), Some(0x0D));
        assert_eq!(parse_virtual_key("Tab"), Some(0x09));
        assert_eq!(parse_virtual_key("esc"), Some(0x1B));
        assert_eq!(parse_virtual_key("Escape"), Some(0x1B));
        assert_eq!(parse_virtual_key("space"), Some(0x20));
        assert_eq!(parse_virtual_key(" "), Some(0x20));
        assert_eq!(parse_virtual_key("backspace"), Some(0x08));
        assert_eq!(parse_virtual_key("del"), Some(0x2E));
        assert_eq!(parse_virtual_key("DELETE"), Some(0x2E));
        assert_eq!(parse_virtual_key("ctrl"), Some(0x11));
        assert_eq!(parse_virtual_key("Control"), Some(0x11));
        assert_eq!(parse_virtual_key("alt"), Some(0x12));
        assert_eq!(parse_virtual_key("shift"), Some(0x10));
        assert_eq!(parse_virtual_key("win"), Some(0x5B));
        assert_eq!(parse_virtual_key("super"), Some(0x5B));
        assert_eq!(parse_virtual_key("meta"), Some(0x5B));
    }

    #[test]
    fn parses_navigation_function_and_alphanumeric_keys() {
        assert_eq!(parse_virtual_key("up"), Some(0x26));
        assert_eq!(parse_virtual_key("down"), Some(0x28));
        assert_eq!(parse_virtual_key("left"), Some(0x25));
        assert_eq!(parse_virtual_key("right"), Some(0x27));
        assert_eq!(parse_virtual_key("home"), Some(0x24));
        assert_eq!(parse_virtual_key("end"), Some(0x23));
        assert_eq!(parse_virtual_key("pageup"), Some(0x21));
        assert_eq!(parse_virtual_key("pagedown"), Some(0x22));
        assert_eq!(parse_virtual_key("insert"), Some(0x2D));
        assert_eq!(parse_virtual_key("f1"), Some(0x70));
        assert_eq!(parse_virtual_key("F12"), Some(0x7B));
        assert_eq!(parse_virtual_key("a"), Some(b'A' as u16));
        assert_eq!(parse_virtual_key("Z"), Some(b'Z' as u16));
        assert_eq!(parse_virtual_key("0"), Some(b'0' as u16));
        assert_eq!(parse_virtual_key("9"), Some(b'9' as u16));
        assert_eq!(parse_virtual_key("  c  "), Some(b'C' as u16));
    }

    #[test]
    fn rejects_unknown_virtual_keys() {
        assert_eq!(parse_virtual_key(""), None);
        assert_eq!(parse_virtual_key("f13"), None);
        assert_eq!(parse_virtual_key("nonexistent"), None);
        assert_eq!(parse_virtual_key("©"), None);
    }

    #[test]
    fn motion_params_clamp_speed_percent() {
        let (slow_steps, slow_delay) = speed_to_motion_params(0);
        let (ten_steps, ten_delay) = speed_to_motion_params(10);
        assert_eq!((slow_steps, slow_delay), (ten_steps, ten_delay));

        let (fast_steps, fast_delay) = speed_to_motion_params(100);
        assert!(fast_steps < slow_steps);
        assert!(fast_delay < slow_delay);
    }

    #[test]
    fn maps_physical_to_absolute_mouse_coords() {
        for width in [1366, 1920, 2560, 3840] {
            for x in 0..width {
                let (dx, _) = physical_to_absolute_mouse(x, 0, width as u32, 1080);
                assert_eq!(dx * width / 65536, x);
            }
        }
        assert_eq!(physical_to_absolute_mouse(0, 0, 1920, 1080), (0, 0));
        assert_eq!(
            physical_to_absolute_mouse(1919, 1079, 1920, 1080),
            (65535, 65535)
        );
        assert_eq!(physical_to_absolute_mouse(-50, 5000, 1920, 1080), (0, 65535));
        assert_eq!(physical_to_absolute_mouse(100, 100, 1, 1), (0, 0));
    }

    #[test]
    fn only_known_settings_pages_can_be_launched() {
        for uri in ["ms-settings:display", "ms-settings:display-advanced", "ms-settings:sound"] {
            assert_eq!(validate_open_url(uri).unwrap(), uri);
            assert_eq!(resolve_app_target(uri).unwrap().0, uri);
        }
        for suffix in ["unknown", "display&calc", "display|cmd", "display;cmd", "display\n",
            "display%26cmd", "display?x=y", "//display", "https://example.org", "sound:other",
            "display#foo", "display^", "display ", "display/../sound"] {
            let uri = format!("ms-settings:{suffix}");
            assert!(validate_open_url(&uri).is_err());
            assert!(resolve_app_target(&uri).is_err());
        }
    }

    #[test]
    fn validates_urls_and_resolves_apps_safely() {
        assert_eq!(
            validate_open_url("https://google.com").unwrap(),
            "https://google.com"
        );
        assert!(validate_open_url("javascript:alert(1)").is_err());
        assert!(validate_open_url("file:///C:/Windows/System32").is_err());
        assert!(validate_open_url("https://bad url.com").is_err());
        for bad in ["https://", "https://user:pass@example.org", r"https://example.org\file"] {
            assert!(validate_open_url(bad).is_err());
        }

        assert_eq!(resolve_app_target("Chrome").unwrap(), ("chrome.exe".into(), vec![]));
        assert_eq!(resolve_app_target("edge").unwrap(), ("msedge.exe".into(), vec![]));
        assert_eq!(resolve_app_target("firefox").unwrap(), ("firefox.exe".into(), vec![]));
        assert_eq!(resolve_app_target("vscode").unwrap(), ("code.exe".into(), vec![]));
        assert_eq!(resolve_app_target("settings").unwrap(), ("ms-settings:".into(), vec![]));
        assert_eq!(
            resolve_app_target("refresh rate").unwrap(),
            ("ms-settings:display-advanced".into(), vec![])
        );
        assert_eq!(
            resolve_app_target("ms-settings:display-advanced").unwrap(),
            ("ms-settings:display-advanced".into(), vec![])
        );
        assert_eq!(
            resolve_app_target("ms-settings:display").unwrap(),
            ("ms-settings:display".into(), vec![])
        );
        assert!(resolve_app_target("ms-settings:display & calc").is_err());
        assert!(resolve_app_target("ms-settings:bad/path").is_err());
        assert_eq!(resolve_app_target("discord").unwrap(), ("discord:".into(), vec![]));
        assert_eq!(resolve_app_target("spotify").unwrap(), ("spotify:".into(), vec![]));
        assert_eq!(resolve_app_target("word").unwrap(), ("winword.exe".into(), vec![]));
        assert_eq!(resolve_app_target("excel").unwrap(), ("excel.exe".into(), vec![]));
        assert_eq!(resolve_app_target("explorer").unwrap(), ("explorer.exe".into(), vec![]));
        assert_eq!(resolve_app_target("notepad").unwrap(), ("notepad.exe".into(), vec![]));
        assert!(resolve_app_target("notepad & calc").is_err());
        assert!(resolve_app_target("chrome|whoami").is_err());
        assert!(resolve_app_target("app;rm").is_err());
        assert!(resolve_app_target("app$(id)").is_err());
        assert!(resolve_app_target("app%PATH%").is_err());
        assert!(resolve_app_target("app`id`").is_err());
        assert!(resolve_app_target("app\"x").is_err());
        assert!(resolve_app_target("app'x").is_err());
        assert!(resolve_app_target("app<in>out").is_err());
        assert!(resolve_app_target("app^x!").is_err());
    }

    #[test]
    fn refuses_ambiguous_browser_accounts() {
        let data = r#"{"profile":{"info_cache":{"Default":{"name":"Work A"},"Profile 1":{"name":"Work B"}}}}"#;
        assert_eq!(resolve_chromium_profile_dir(data, "Work"), None);
        assert_eq!(resolve_chromium_profile_dir(data, "Work B").as_deref(), Some("Profile 1"));
    }

    #[test]
    fn parses_and_resolves_chromium_profiles_safely() {
        assert_eq!(
            parse_chromium_profile_request(r#"chrome --profile-directory="outhjman lahdili""#),
            Some(("chrome.exe", "outhjman lahdili".into()))
        );
        assert_eq!(
            parse_chromium_profile_request("google chrome with Outhman Lahdili profile"),
            Some(("chrome.exe", "Outhman Lahdili".into()))
        );
        assert_eq!(
            parse_chromium_profile_request("edge profile Work"),
            Some(("msedge.exe", "Work".into()))
        );
        // Reject shell injection inside profile names and non-browser CLI flags
        assert!(parse_chromium_profile_request(r#"chrome --profile-directory="Work & calc""#).is_none());
        assert!(parse_chromium_profile_request("notepad --profile-directory=Work").is_none());
        assert!(resolve_app_target("chrome --user-data-dir=C:\\tmp").is_err());

        let local_state = r#"{
            "profile": {
                "info_cache": {
                    "Default": { "name": "Personal", "gaia_name": "Guest User" },
                    "Profile 1": { "name": "Outhman Lahdili", "gaia_name": "Outhman Lahdili", "user_name": "outhman@example.com" },
                    "../evil": { "name": "Evil" }
                }
            }
        }"#;
        // Exact match
        assert_eq!(resolve_chromium_profile_dir(local_state, "Personal"), Some("Default".into()));
        // Substring match
        assert_eq!(resolve_chromium_profile_dir(local_state, "lahdili"), Some("Profile 1".into()));
        // Fuzzy typo match ("outhjman lahdili" -> "Outhman Lahdili")
        assert_eq!(resolve_chromium_profile_dir(local_state, "outhjman lahdili"), Some("Profile 1".into()));
        // Unsafe dir key never returned
        assert_eq!(resolve_chromium_profile_dir(local_state, "Evil"), None);

        // resolve_app_target emits sentinel for win32 resolver
        assert_eq!(
            resolve_app_target(r#"chrome --profile-directory="outhjman lahdili""#).unwrap(),
            ("chrome.exe".into(), vec![format!("{OPENFALL_PROFILE_QUERY_PREFIX}outhjman lahdili")])
        );
    }

    #[test]
    fn detects_win_up_maximize_hotkey_strictly() {
        let s = |vals: &[&str]| vals.iter().map(|v| (*v).to_string()).collect::<Vec<_>>();
        assert!(is_win_up_maximize_hotkey(&s(&["win", "up"])));
        assert!(is_win_up_maximize_hotkey(&s(&["Super", "UP"])));
        assert!(is_win_up_maximize_hotkey(&s(&["meta", "up"])));
        assert!(is_win_up_maximize_hotkey(&s(&["lwin", "up"])));
        assert!(is_win_up_maximize_hotkey(&s(&["rwin", "up"])));
        assert!(!is_win_up_maximize_hotkey(&s(&["win", "down"])));
        assert!(!is_win_up_maximize_hotkey(&s(&["ctrl", "up"])));
        assert!(!is_win_up_maximize_hotkey(&s(&["win", "shift", "up"])));
        assert!(is_win_up_maximize_hotkey(&s(&["windows", "up"])));
        assert_eq!(parse_virtual_key("lwin"), Some(0x5B));
        assert_eq!(parse_virtual_key("rwin"), Some(0x5C));
    }

    #[test]
    fn plans_type_text_events_with_crlf_and_surrogates() {
        let events = plan_type_text_events("a\r\nb\nc\rd\t😀\0e");
        assert_eq!(
            events,
            vec![
                TextKeyEvent::UnicodeUnits([b'a' as u16, 0], 1),
                TextKeyEvent::Vk(0x0D),
                TextKeyEvent::UnicodeUnits([b'b' as u16, 0], 1),
                TextKeyEvent::Vk(0x0D),
                TextKeyEvent::UnicodeUnits([b'c' as u16, 0], 1),
                TextKeyEvent::Vk(0x0D),
                TextKeyEvent::UnicodeUnits([b'd' as u16, 0], 1),
                TextKeyEvent::Vk(0x09),
                TextKeyEvent::UnicodeUnits([0xD83D, 0xDE00], 2),
                TextKeyEvent::UnicodeUnits([b'e' as u16, 0], 1),
            ]
        );
        assert_eq!(events[8].input_event_count(), 4);
    }

    #[test]
    fn chromium_profile_handles_unicode_emails_space_flag_and_tight_fuzzy() {
        assert_eq!(
            parse_chromium_profile_request(r#"chrome --profile-directory "Profile 1""#),
            Some(("chrome.exe", "Profile 1".into()))
        );
        assert!(resolve_app_target("--flag").is_err());
        assert!(resolve_app_target("foo..bar").is_err());

        let local_state = r#"{
            "profile": {
                "info_cache": {
                    "Default": { "name": "John", "user_name": "john@example.com" },
                    "Profile 1": { "name": "Élodie" },
                    "Profile 2": { "name": "Work" },
                    "-bad": { "name": "DashDir" },
                    ".hidden": { "name": "HiddenDir" }
                }
            }
        }"#;
        // Different email must not reverse-match short name "John"
        assert_eq!(resolve_chromium_profile_dir(local_state, "john@other.com"), None);
        // Unicode case folding matches accented display name
        assert_eq!(resolve_chromium_profile_dir(local_state, "élodie"), Some("Profile 1".into()));
        // 4-letter word distance 2 ("park" vs "work") must not match
        assert_eq!(resolve_chromium_profile_dir(local_state, "park"), None);
        // Unsafe directory keys rejected
        assert_eq!(resolve_chromium_profile_dir(local_state, "DashDir"), None);
        assert_eq!(resolve_chromium_profile_dir(local_state, "HiddenDir"), None);
    }

    #[test]
    fn maximize_eligibility_blocks_own_hidden_minimized_and_zero_pid() {
        assert!(is_window_eligible_for_maximize(200, 100, false, true, true, false, false));
        assert!(!is_window_eligible_for_maximize(0, 100, false, true, true, false, false));
        assert!(!is_window_eligible_for_maximize(100, 100, false, true, true, false, false));
        assert!(!is_window_eligible_for_maximize(200, 100, true, true, true, false, false));
        assert!(!is_window_eligible_for_maximize(200, 100, false, false, true, false, false));
        assert!(!is_window_eligible_for_maximize(200, 100, false, true, false, false, false));
        assert!(!is_window_eligible_for_maximize(200, 100, false, true, true, true, false));
        assert!(!is_window_eligible_for_maximize(200, 100, false, true, true, false, true));
    }

    #[test]
    fn plans_grapheme_atomic_clusters_for_emoji_flags_zwj_and_combining() {
        // Basic ASCII + CRLF + surrogate pair emoji
        assert_eq!(plan_type_text_clusters("a\r\nb😀"), vec!["a", "\r\n", "b", "😀"]);
        // ZWJ family sequence stays one atomic cluster
        assert_eq!(plan_type_text_clusters("👨‍👩‍👧‍👦!"), vec!["👨‍👩‍👧‍👦", "!"]);
        // Skin tone modifier stays attached
        assert_eq!(plan_type_text_clusters("👍🏽ok"), vec!["👍🏽", "o", "k"]);
        // Paired regional indicator flags split cleanly into pairs
        assert_eq!(plan_type_text_clusters("🇺🇸🇫🇷"), vec!["🇺🇸", "🇫🇷"]);
        // Combining acute accent stays attached to base character
        assert_eq!(plan_type_text_clusters("e\u{0301}x"), vec!["e\u{0301}", "x"]);
        // Arabic diacritic stays attached
        assert_eq!(plan_type_text_clusters("م\u{064E}ر"), vec!["م\u{064E}", "ر"]);
        // Keycap sequence with VS16 + combining enclosing keycap
        assert_eq!(plan_type_text_clusters("1\u{FE0F}\u{20E3}a"), vec!["1\u{FE0F}\u{20E3}", "a"]);
    }

    #[test]
    fn pacing_adapts_to_rich_targets_and_long_drafts() {
        assert_eq!(TypePacing::for_target(false, 10), TypePacing { gap_ms: 0, chunk_size: 8 });
        assert_eq!(TypePacing::for_target(true, 10), TypePacing { gap_ms: 15, chunk_size: 8 });
        assert_eq!(TypePacing::for_target(false, 41), TypePacing { gap_ms: 15, chunk_size: 8 });
        assert_eq!(TypePacing { gap_ms: 15, chunk_size: 99 }.normalized().chunk_size, 8);
        assert_eq!(TypePacing { gap_ms: 15, chunk_size: 0 }.normalized().chunk_size, 1);
    }

    #[test]
    fn uipi_error_message_mentions_uipi_and_elevation() {
        let zero = send_input_uipi_error(0, 2, 5);
        assert!(zero.contains("UIPI") && zero.contains("elevation"));
        let partial = send_input_uipi_error(1, 4, 0);
        assert!(partial.contains("UIPI") && partial.contains("elevation"));
    }

    #[test]
    fn detects_embedded_newlines_for_single_line_guard() {
        assert!(!has_embedded_newline("hello world"));
        assert!(has_embedded_newline("hello\nworld"));
        assert!(has_embedded_newline("hello\rworld"));
    }
}
