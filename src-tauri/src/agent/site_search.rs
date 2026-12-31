//! Resolve a single, explicit site search to one navigation. Compound tasks
//! and requests for a specific app/profile stay with the vision planner.
use super::ObservedScreen;

pub(super) struct SiteSearch {
    pub url: reqwest::Url,
    pub site: &'static str,
    pub query: String,
}

/// Match the application suffix, never a document or inactive tab name.
pub(super) fn browser_title_brand(title: &str) -> Option<&'static str> {
    let cleaned: String = title
        .chars()
        .filter(|c| !matches!(*c, '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{FEFF}'))
        .collect();
    let normalized = cleaned
        .trim()
        .to_ascii_lowercase()
        .replace(['\u{2014}', '\u{2013}'], " - ");
    let (_, app) = normalized.rsplit_once(" - ")?;
    match app.trim() {
        "google chrome" | "chrome" => Some("chrome"),
        "microsoft edge" | "edge" => Some("edge"),
        "mozilla firefox" | "firefox" => Some("firefox"),
        "brave" | "brave browser" => Some("brave"),
        "opera" | "opera gx" => Some("opera"),
        "chromium" => Some("chromium"),
        "vivaldi" => Some("vivaldi"),
        _ => None,
    }
}

// A browser profile chooser or a file manager must not receive a page action.
// Require a tab title or a web address in the browser toolbar.
pub(super) fn has_browser_tab(screen: &ObservedScreen) -> bool {
    let title = screen.foreground_title.to_ascii_lowercase();
    if browser_title_brand(&title).is_some() {
        return true;
    }
    screen.elements.iter().any(|el| {
        if el.bounds[1] > 200 || !matches!(el.role.as_str(), "edit" | "combo_box") {
            return false;
        }
        let name = el.name.to_ascii_lowercase();
        let is_address_bar = name.contains("address")
            || name.contains("adresse")
            || name.contains("dirección")
            || name.contains("url");
        is_address_bar
            && el
                .value
                .as_deref()
                .is_some_and(|value| value.starts_with("https://") || value.starts_with("http://"))
    })
}

impl SiteSearch {
    pub fn parse(goal: &str) -> Option<Self> {
        if goal.contains(['\n', '\r']) {
            return None;
        }
        let text = goal.split_whitespace().collect::<Vec<_>>().join(" ");
        let lower = text.to_ascii_lowercase();
        let command = lower.strip_prefix("please ").unwrap_or(&lower);
        let mut end = text.len();
        let (site, query) = if let Some(rest) = command
            .strip_prefix("open ")
            .or_else(|| command.strip_prefix("go to "))
        {
            let (site, rest) = rest.split_once(' ')?;
            let search = ["and ", "adn ", "then "]
                .iter()
                .find_map(|prefix| rest.strip_prefix(prefix))?;
            (site.trim_end_matches(','), search.strip_prefix("search ")?)
        } else {
            let rest = command.strip_prefix("search ")?;
            if let Some((query, site)) = rest.rsplit_once(" on ") {
                end -= " on ".len() + site.len();
                (site, query)
            } else {
                let (site, query) = rest
                    .strip_prefix("on ")
                    .unwrap_or(rest)
                    .split_once(" for ")?;
                (site, query)
            }
        };
        let query = query.strip_prefix("for ").unwrap_or(query);
        // Preserve original case and Unicode. Only the site and command are folded.
        let original = text.get(end - query.len()..end)?;
        let original = original
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .unwrap_or(original);
        let query = query
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .unwrap_or(query);
        if query.is_empty()
            || query.len() > 150
            || query.contains([';', ',', '"'])
            || query == "for"
            || query.split_whitespace().any(|word| {
                matches!(
                    word,
                    "and" | "then" | "next" | "after" | "using" | "profile" | "without" | "instead"
                )
            })
            || [
                " in chrome",
                " in edge",
                " in firefox",
                " in my ",
                " with my ",
                " on ",
                " in brave",
                " in incognito",
                " in private",
                " in google chrome",
            ]
            .iter()
            .any(|suffix| query.contains(suffix))
        {
            return None;
        }
        // Fixed HTTPS origins and parameter names only. User input is a value,
        // never a hostname, path, or second parameter.
        let (site, endpoint, key) = match site.trim_start_matches("www.") {
            "twitch" | "twich" | "twitch.tv" => ("twitch", "https://www.twitch.tv/search", "term"),
            "youtube" | "youtube.com" => {
                ("youtube", "https://www.youtube.com/results", "search_query")
            }
            "google" | "google.com" => ("google", "https://www.google.com/search", "q"),
            "bing" | "bing.com" => ("bing", "https://www.bing.com/search", "q"),
            "github" | "github.com" => ("github", "https://github.com/search", "q"),
            "reddit" | "reddit.com" => ("reddit", "https://www.reddit.com/search/", "q"),
            _ => return None,
        };
        let mut url = reqwest::Url::parse(endpoint).ok()?;
        url.query_pairs_mut().append_pair(key, original);
        Some(Self {
            url,
            site,
            query: query.to_owned(),
        })
    }

    pub async fn wait_for_document(
        &self,
        env: std::sync::Arc<dyn super::AgentEnvironment>,
    ) -> bool {
        // Poll the browser document only. Do not capture unrelated foreground
        // windows or submit a new model request while a page is loading.
        let check = async {
            loop {
                let env = env.clone();
                let (site, query, url) = (self.site, self.query.clone(), self.url.clone());
                let loaded = tokio::task::spawn_blocking(move || {
                    !env.is_aborted() && env.browser_search_loaded(site, &query, &url)
                })
                .await
                .unwrap_or(false);
                if loaded {
                    return true;
                }
                tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            }
        };
        tokio::time::timeout(std::time::Duration::from_secs(10), check)
            .await
            .unwrap_or(false)
    }

    pub fn verified(&self, screen: &ObservedScreen) -> bool {
        let title = screen.foreground_title.to_ascii_lowercase();
        if !has_browser_tab(screen)
            || !title
                .split(|c: char| !c.is_alphanumeric())
                .any(|word| word == self.site)
        {
            return false;
        }
        let mut address_matches = false;
        let mut search_matches = false;
        for field in screen
            .elements
            .iter()
            .filter(|el| el.role == "edit" || el.role == "combo_box")
        {
            let Some(value) = field.value.as_deref() else {
                continue;
            };
            if value.trim().eq_ignore_ascii_case(&self.query) {
                search_matches = true;
            }
            if field.bounds[1] > 200 || !value.contains('?') {
                continue;
            }
            let address = value.strip_prefix("https://").unwrap_or(value);
            if crate::uia::matches_search_url(&self.url, &format!("https://{address}")) {
                address_matches = true;
            }
        }
        let query_in_title = title.contains(&self.query);
        address_matches && (query_in_title || search_matches)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::uia::{matches_search_url, UiElement};

    #[test]
    fn search_encodes_only_the_requested_query() {
        for goal in [
            "Open Twitch and search for Kai Cenat",
            "Open twich adn search kai cenat",
            "search for Kai Cenat on Twitch",
            "Search Twitch for \"Kai Cenat\"",
        ] {
            let search = SiteSearch::parse(goal).unwrap();
            assert_eq!(search.url.host_str(), Some("www.twitch.tv"));
            assert_eq!(search.query, "kai cenat");
        }
        let search = SiteSearch::parse("Search YouTube for C++ & Rust#1").unwrap();
        assert_eq!(
            search.url.as_str(),
            "https://www.youtube.com/results?search_query=C%2B%2B+%26+Rust%231"
        );
        assert!(matches_search_url(
            &search.url,
            "https://youtube.com/results?search_query=C%2B%2B%20%26%20Rust%231"
        ));
        for bad in [
            "https://youtube.com.evil.example/results?search_query=C%2B%2B+%26+Rust%231",
            "https://youtube.com/results?search_query=other",
            "https://youtube.com/watch?search_query=C%2B%2B+%26+Rust%231",
        ] {
            assert!(!matches_search_url(&search.url, bad));
        }
    }

    #[test]
    fn leaves_ambiguous_and_compound_tasks_to_the_planner() {
        for goal in [
            "Open Twitch and search for",
            "Open Twitch and search for Kai Cenat then play the first video",
            "Open Twitch and search for Kai Cenat in Chrome",
            "Search for cats on youtube.com.example",
            "Open Chrome profile Work and search for cats on YouTube",
            "Search Google for maps and open directions",
            "Open Downloads",
        ] {
            assert!(SiteSearch::parse(goal).is_none(), "{goal}");
        }
    }

    #[test]
    fn folder_or_unsubmitted_text_cannot_verify_a_search() {
        let search = SiteSearch::parse("Search GitHub for tauri").unwrap();
        let mut screen = ObservedScreen {
            width: 1920,
            height: 1080,
            jpeg_base64: String::new(),
            changed: true,
            foreground_title: "Documents".into(),
            elements: vec![UiElement {
                focused_text_input: false,
                id: 1,
                name: "Address".into(),
                role: "edit".into(),
                value: Some("github.com/search?q=tauri".into()),
                bounds: [120, 40, 820, 70],
                ..Default::default()
            }],
        };
        assert!(!search.verified(&screen));
        assert!(!has_browser_tab(&screen));
        screen.foreground_title = "Google Chrome".into();
        assert!(!has_browser_tab(&screen));
        screen.foreground_title = "tauri - GitHub - Google Chrome".into();
        assert!(has_browser_tab(&screen));
        assert!(search.verified(&screen));
        assert_eq!(
            browser_title_brand(
                "Rust (programming language) - Wikipedia and 4 more pages - Personal - Microsoft\u{200B} Edge"
            ),
            Some("edge")
        );
        screen.elements[0].value = Some("tauri".into());
        assert!(!search.verified(&screen));

        // Localized browser toolbar address bar still detects active browser tab.
        let french_browser = ObservedScreen {
            width: 1920,
            height: 1080,
            jpeg_base64: String::new(),
            changed: true,
            foreground_title: "Accueil".into(),
            elements: vec![UiElement {
                focused_text_input: false,
                id: 1,
                name: "Barre d'adresse et de recherche".into(),
                role: "edit".into(),
                value: Some("https://example.com".into()),
                bounds: [120, 40, 820, 70],
                ..Default::default()
            }],
        };
        assert!(has_browser_tab(&french_browser));
    }
}
