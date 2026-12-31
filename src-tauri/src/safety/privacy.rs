/// Built-in window title keywords that trigger an automatic privacy pause before
/// screenshots are transmitted to any cloud vision model.
pub const DEFAULT_BLOCKED_WINDOW_KEYWORDS: &[&str] = &[
    "1password",
    "bitwarden",
    "keepass",
    "lastpass",
    "dashlane",
    "proton pass",
    "nordpass",
    "roboform",
    "enpass",
    "authy",
    "bitlocker",
    "windows security",
    "credential manager",
    "keychain",
    "private browsing",
    "incognito",
    "inprivate",
    "bank",
    "paypal",
    "stripe checkout",
    "metamask",
    "ledger live",
    "trezor suite",
];

/// Built-in executable names (case-insensitive) for password managers and OS
/// credential prompts that trigger privacy blackout even when side-by-side.
pub const DEFAULT_BLOCKED_EXES: &[&str] = &[
    "1password.exe",
    "bitwarden.exe",
    "keepassxc.exe",
    "keepass.exe",
    "dashlane.exe",
    "lastpass.exe",
    "protonpass.exe",
    "credentialuibroker.exe",
];

/// Metadata for a visible sensitive window detected on screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockedWindowMatch {
    pub title: String,
    pub exe_name: Option<String>,
    pub rect: Option<(i32, i32, i32, i32)>,
}

/// Checks whether a window executable name (or full path) matches the built-in
/// password-manager / credential-UI blocklist (case-insensitive).
pub fn is_blocked_exe(exe_name: &str) -> bool {
    let base = exe_name
        .trim()
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if base.is_empty() {
        return false;
    }
    DEFAULT_BLOCKED_EXES.contains(&base.as_str())
}

/// Checks whether a window title matches any built-in or user-configured sensitive keyword.
///
/// Matching is case-insensitive and ignores empty/whitespace-only keywords.
/// Returns `Some(matched_keyword)` on the first match, or `None` if the window is safe to observe.
pub fn check_sensitive_window(title: &str, user_keywords: &[String]) -> Option<String> {
    let normalized_title = title.trim().to_lowercase();
    if normalized_title.is_empty() {
        return None;
    }

    for &keyword in DEFAULT_BLOCKED_WINDOW_KEYWORDS {
        if normalized_title.contains(keyword) {
            return Some(keyword.to_string());
        }
    }

    for keyword in user_keywords {
        let trimmed = keyword.trim();
        if trimmed.is_empty() {
            continue;
        }
        if normalized_title.contains(&trimmed.to_lowercase()) {
            return Some(trimmed.to_string());
        }
    }

    None
}

/// Returns `true` if the window title matches any built-in or user-configured sensitive keyword.
pub fn is_sensitive_window(title: &str, user_keywords: &[String]) -> bool {
    check_sensitive_window(title, user_keywords).is_some()
}

#[cfg(any(windows, test))]
pub(crate) fn matches_sensitive_window(
    title: &str,
    exe_name: Option<&str>,
    extra_keywords: &[String],
) -> bool {
    exe_name.is_some_and(is_blocked_exe) || check_sensitive_window(title, extra_keywords).is_some()
}

/// Enumerates all visible, non-minimized top-level windows and returns any that
/// match the password-manager executable blocklist or sensitive title keywords.
pub fn check_visible_sensitive_windows(extra_keywords: &[String]) -> Vec<BlockedWindowMatch> {
    #[cfg(windows)]
    {
        win32::check_visible_sensitive_windows(extra_keywords)
    }
    #[cfg(not(windows))]
    {
        let _ = extra_keywords;
        Vec::new()
    }
}

#[cfg(windows)]
mod win32 {
    use super::{matches_sensitive_window, BlockedWindowMatch};
    use windows::core::BOOL;
    use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, RECT};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowRect, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId,
        IsIconic, IsWindowVisible,
    };

    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

    extern "system" {
        fn OpenProcess(
            desired_access: u32,
            inherit_handle: i32,
            process_id: u32,
        ) -> HANDLE;
        fn QueryFullProcessImageNameW(
            process: HANDLE,
            flags: u32,
            exe_name: *mut u16,
            size: *mut u32,
        ) -> i32;
    }

    struct EnumContext<'a> {
        own_pid: u32,
        extra_keywords: &'a [String],
        matches: Vec<BlockedWindowMatch>,
    }

    fn query_process_exe_name(pid: u32) -> Option<String> {
        if pid == 0 {
            return None;
        }
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_invalid() {
                return None;
            }
            let mut buf = vec![0u16; 1024];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len);
            let _ = CloseHandle(handle);
            if ok == 0 || len == 0 {
                return None;
            }
            let full_path = String::from_utf16_lossy(&buf[..len as usize]);
            full_path
                .rsplit(['\\', '/'])
                .next()
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        }
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam.0 as *mut EnumContext<'_>);
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return BOOL(1);
        }

        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == ctx.own_pid {
            return BOOL(1);
        }

        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect).is_err()
            || rect.right <= rect.left
            || rect.bottom <= rect.top
        {
            return BOOL(1);
        }

        let title_len = GetWindowTextLengthW(hwnd);
        let title = if title_len > 0 {
            let mut buf = vec![0u16; (title_len + 1) as usize];
            let copied = GetWindowTextW(hwnd, &mut buf);
            if copied > 0 {
                String::from_utf16_lossy(&buf[..copied as usize])
            } else {
                String::new()
            }
        } else {
            String::new()
        };

        let exe_name = query_process_exe_name(pid);
        if matches_sensitive_window(&title, exe_name.as_deref(), ctx.extra_keywords) {
            ctx.matches.push(BlockedWindowMatch {
                title,
                exe_name,
                rect: Some((rect.left, rect.top, rect.right, rect.bottom)),
            });
        }

        BOOL(1)
    }

    pub(super) fn check_visible_sensitive_windows(
        extra_keywords: &[String],
    ) -> Vec<BlockedWindowMatch> {
        let mut ctx = EnumContext {
            own_pid: std::process::id(),
            extra_keywords,
            matches: Vec::new(),
        };
        unsafe {
            let _ = EnumWindows(Some(enum_proc), LPARAM((&mut ctx as *mut EnumContext<'_>) as isize));
        }
        ctx.matches
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_all_default_keywords_case_insensitively() {
        let cases = [
            ("1Password Vault - Chrome", "1password"),
            ("Bitwarden Web Vault", "bitwarden"),
            ("KeePassXC - passwords.kdbx", "keepass"),
            ("LastPass Browser Extension", "lastpass"),
            ("DASHLANE Password Manager", "dashlane"),
            ("Windows Security", "windows security"),
            ("Credential Manager - Control Panel", "credential manager"),
            ("Keychain Access", "keychain"),
            ("Mozilla Firefox (Private Browsing)", "private browsing"),
            ("New Tab - Incognito - Google Chrome", "incognito"),
            ("Microsoft Edge - InPrivate", "inprivate"),
            ("Online Banking - Chase Bank", "bank"),
            ("PayPal: Checkout", "paypal"),
            ("Stripe Checkout - Payment", "stripe checkout"),
            ("MetaMask Notification", "metamask"),
            ("Ledger Live - Portfolio", "ledger live"),
            ("Proton Pass - Vault", "proton pass"),
            ("NordPass Desktop", "nordpass"),
            ("Authy Desktop", "authy"),
            ("BitLocker Recovery Key", "bitlocker"),
            ("Trezor Suite", "trezor suite"),
        ];

        for (title, expected) in cases {
            assert_eq!(
                check_sensitive_window(title, &[]),
                Some(expected.to_string()),
                "expected '{title}' to match '{expected}'"
            );
            assert!(is_sensitive_window(title, &[]));
        }
    }

    #[test]
    fn matches_user_keywords_with_whitespace_trimming() {
        let user = vec![
            "   ".to_string(),
            "".to_string(),
            "  Tax Return  ".to_string(),
            "CorpVPN".to_string(),
        ];

        assert_eq!(
            check_sensitive_window("2025_tax return_final.pdf", &user),
            Some("Tax Return".to_string())
        );
        assert_eq!(
            check_sensitive_window("corpvpn client", &user),
            Some("CorpVPN".to_string())
        );
        assert!(is_sensitive_window("2025_tax return_final.pdf", &user));
    }

    #[test]
    fn allows_safe_window_titles_and_blank_titles() {
        let user = vec!["   ".to_string(), "Medical Portal".to_string()];
        let safe_titles = [
            "",
            "   ",
            "Untitled - Notepad",
            "lib.rs - OpenFall - Visual Studio Code",
            "File Explorer",
            "Windows Terminal",
            "Calendar - Outlook",
        ];

        for title in safe_titles {
            assert_eq!(
                check_sensitive_window(title, &user),
                None,
                "expected '{title}' to be allowed"
            );
            assert!(!is_sensitive_window(title, &user));
        }
    }

    #[test]
    fn ignores_empty_user_keywords() {
        let user = vec!["".to_string(), " \t\n ".to_string()];
        assert_eq!(check_sensitive_window("Notepad", &user), None);
    }

    #[test]
    fn blocks_password_manager_executables_case_insensitively() {
        for exe in [
            "1Password.exe",
            "bitwarden.exe",
            "C:\\Program Files\\KeePassXC\\KeePassXC.exe",
            "keepass.exe",
            "Dashlane.exe",
            "LASTPASS.EXE",
            "ProtonPass.exe",
            "C:\\Windows\\System32\\CredentialUIBroker.exe",
        ] {
            assert!(is_blocked_exe(exe), "expected '{exe}' to be blocked");
            assert!(
                matches_sensitive_window("Untitled", Some(exe), &[]),
                "expected exe '{exe}' to match even with benign title"
            );
        }

        assert!(!is_blocked_exe("notepad.exe"));
        assert!(!is_blocked_exe("chrome.exe"));
        assert!(!matches_sensitive_window("Untitled", Some("notepad.exe"), &[]));
    }
}
