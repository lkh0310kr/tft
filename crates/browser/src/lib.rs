//! The browser pane's engine-neutral state: what the address bar accepts and
//! what the tab shows. The protocol to the CEF host lives here too; nothing
//! here depends on Chromium or GPUI.
#![allow(unsafe_code, reason = "the shared frame header is read from raw bytes")]

pub mod history;
pub mod ipc;

/// What the address bar does with what the user typed.
///
/// A scheme is kept, a bare host gets `https://` (local hosts and explicit
/// ports get `http://`), and anything else is a search. The encoded query is
/// deliberately the only place a search engine is named.
pub fn normalize_input(input: &str) -> String {
    let input = input.trim();
    if input.is_empty() {
        return "about:blank".to_string();
    }
    if has_scheme(input) {
        return input.to_string();
    }
    if looks_like_host(input) {
        let scheme = if is_local_host(input) {
            "http"
        } else {
            "https"
        };
        return format!("{scheme}://{input}");
    }
    format!("https://duckduckgo.com/?q={}", percent_encode(input))
}

fn has_scheme(input: &str) -> bool {
    let Some((scheme, rest)) = input.split_once(':') else {
        return false;
    };
    let known = matches!(
        scheme.to_ascii_lowercase().as_str(),
        "http" | "https" | "file" | "about" | "data" | "view-source" | "ftp" | "mailto" | "tel"
    );
    known && (rest.starts_with("//") || matches!(scheme, "about" | "data" | "mailto" | "tel"))
}

fn looks_like_host(input: &str) -> bool {
    if input.chars().any(char::is_whitespace) {
        return false;
    }
    let host = input
        .split(['/', '?', '#'])
        .next()
        .unwrap_or(input)
        .rsplit('@')
        .next()
        .unwrap_or(input);
    if host.is_empty() {
        return false;
    }
    // An explicit port without a dot is a local service: `localhost:3000`.
    if host.contains(':') && !host.starts_with('[') {
        let (name, port) = host.rsplit_once(':').unwrap_or((host, ""));
        return name == "localhost" || port.chars().all(|c| c.is_ascii_digit());
    }
    host.contains('.') || host == "localhost" || host.starts_with('[')
}

fn is_local_host(input: &str) -> bool {
    let host = input
        .split(['/', '?', '#'])
        .next()
        .unwrap_or(input)
        .rsplit('@')
        .next()
        .unwrap_or(input);
    let name = host.rsplit_once(':').map_or(host, |(name, _)| name);
    name == "localhost"
        || name == "[::1]"
        || name.starts_with("127.")
        || name.starts_with("10.")
        || name.starts_with("192.168.")
        || name
            .strip_prefix("172.")
            .and_then(|rest| rest.split('.').next())
            .and_then(|part| part.parse::<u8>().ok())
            .is_some_and(|second| (16..=31).contains(&second))
}

fn percent_encode(text: &str) -> String {
    const HEX: &[u8] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(text.len());
    for byte in text.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char)
            }
            b' ' => out.push('+'),
            _ => {
                out.push('%');
                out.push(HEX[(byte >> 4) as usize] as char);
                out.push(HEX[(byte & 0x0f) as usize] as char);
            }
        }
    }
    out
}

/// What the pane title reads before Chromium reports a page title.
pub fn host_of(url: &str) -> Option<&str> {
    let without_scheme = url.split_once("://").map_or(url, |(_, rest)| rest);
    let host = without_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
        .rsplit('@')
        .next()
        .unwrap_or_default();
    (!host.is_empty()).then_some(host)
}

/// The data a browser tab persists and restores.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BrowserState {
    pub url: String,
    pub title: String,
    pub loading: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub error: Option<String>,
}

impl BrowserState {
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            ..Self::default()
        }
    }

    /// The tab label: the page title, else the host, else `Browser`.
    pub fn display_title(&self) -> &str {
        let title = self.title.trim();
        if !title.is_empty() {
            return title;
        }
        host_of(&self.url).unwrap_or("Browser")
    }

    pub fn address_text(&self) -> &str {
        &self.url
    }

    pub fn begin_navigation(&mut self, url: impl Into<String>) {
        let url = url.into();
        if !url.is_empty() {
            self.url = url;
        }
        self.loading = true;
        self.error = None;
    }

    pub fn report_title(&mut self, title: impl Into<String>) {
        let title = title.into();
        if !title.trim().is_empty() {
            self.title = title;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_explicit_schemes() {
        assert_eq!(
            normalize_input("https://example.com/a"),
            "https://example.com/a"
        );
        assert_eq!(normalize_input("http://example.com"), "http://example.com");
        assert_eq!(normalize_input("about:blank"), "about:blank");
        assert_eq!(
            normalize_input("file:///tmp/note.html"),
            "file:///tmp/note.html"
        );
    }

    #[test]
    fn bare_hosts_get_a_scheme() {
        assert_eq!(normalize_input("example.com"), "https://example.com");
        assert_eq!(
            normalize_input("sub.example.com/path?q=1"),
            "https://sub.example.com/path?q=1"
        );
        assert_eq!(normalize_input("localhost:8080"), "http://localhost:8080");
        assert_eq!(
            normalize_input("127.0.0.1:3000/app"),
            "http://127.0.0.1:3000/app"
        );
    }

    #[test]
    fn other_input_is_a_search() {
        assert_eq!(
            normalize_input("gpui browser"),
            "https://duckduckgo.com/?q=gpui+browser"
        );
        assert_eq!(
            normalize_input("한글 검색"),
            "https://duckduckgo.com/?q=%ED%95%9C%EA%B8%80+%EA%B2%80%EC%83%89"
        );
    }

    #[test]
    fn external_schemes_are_kept() {
        assert_eq!(
            normalize_input("mailto:test@example.com"),
            "mailto:test@example.com"
        );
        assert_eq!(normalize_input("tel:+1234"), "tel:+1234");
    }

    #[test]
    fn empty_input_is_a_blank_page() {
        assert_eq!(normalize_input("   "), "about:blank");
    }

    #[test]
    fn title_falls_back_to_the_host() {
        let mut state = BrowserState::new("https://example.com/a");
        assert_eq!(state.display_title(), "example.com");
        state.report_title("Example");
        assert_eq!(state.display_title(), "Example");
        state.report_title("   ");
        assert_eq!(state.display_title(), "Example");
        assert_eq!(BrowserState::default().display_title(), "Browser");
    }

    #[test]
    fn navigation_clears_the_previous_error() {
        let mut state = BrowserState::new("https://example.com");
        state.error = Some("offline".into());
        state.begin_navigation("https://example.org");
        assert_eq!(state.url, "https://example.org");
        assert!(state.loading);
        assert_eq!(state.error, None);
    }
}
