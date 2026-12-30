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
}
