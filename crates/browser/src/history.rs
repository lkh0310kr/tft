//! Persistent address-bar history.
//!
//! The pane keeps the recent list in memory for suggestions; this module is
//! the small on-disk copy that makes autocomplete useful across restarts. It
//! is deliberately plain JSON: a corrupt or missing file just means an empty
//! history, never a failed browser launch.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// How many navigations the on-disk list keeps. Suggestions only show the
/// first few, but a longer tail still matches older pages.
pub const MAX_HISTORY: usize = 200;

const VERSION: u32 = 1;

#[derive(Serialize, Deserialize, Default)]
struct Store {
    version: u32,
    urls: Vec<String>,
}

/// The history file path. `TFT_BROWSER_HISTORY` overrides it for tests and
/// tools; otherwise it sits next to the CEF profile.
pub fn data_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("TFT_BROWSER_HISTORY") {
        let path = PathBuf::from(path);
        return (!path.as_os_str().is_empty()).then_some(path);
    }
    let dir = profile_dir()?;
    Some(dir.join("history.json"))
}

fn profile_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("TFT/browser"))
    }

    #[cfg(target_os = "macos")]
    {
        Some(
            PathBuf::from(std::env::var_os("HOME")?)
                .join("Library/Application Support/TFT/browser"),
        )
    }

    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        let base = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share")
            });
        Some(base.join("tft/browser"))
    }
}

/// Loads the history, dropping malformed or duplicate entries.
pub fn load() -> Vec<String> {
    data_path().map_or_else(Vec::new, |path| load_from(&path))
}

pub fn load_from(path: &Path) -> Vec<String> {
    let Ok(bytes) = fs::read(path) else {
        return Vec::new();
    };
    let Ok(store) = serde_json::from_slice::<Store>(&bytes) else {
        return Vec::new();
    };
    normalize(store.urls)
}

/// Saves the history atomically. Failures are ignored: history is a
/// convenience, not browser state the user can lose work in.
pub fn save(urls: &[String]) {
    if let Some(path) = data_path() {
        let _ = save_to(&path, urls);
    }
}

pub fn save_to(path: &Path, urls: &[String]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let store = Store {
        version: VERSION,
        urls: normalize(urls.to_vec()),
    };
    let bytes = serde_json::to_vec_pretty(&store)?;
    // A per-process temporary name keeps two TFT instances from colliding.
    let temp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    fs::write(&temp, bytes)?;
    if fs::rename(&temp, path).is_ok() {
        return Ok(());
    }
    // Windows cannot rename over an existing file.
    let removed = fs::remove_file(path).is_ok();
    let result = if removed {
        fs::rename(&temp, path)
    } else {
        Err(std::io::Error::other(
            "history destination could not be replaced",
        ))
    };
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

/// Records a completed navigation. Returns whether the list changed.
pub fn record(urls: &mut Vec<String>, url: &str) -> bool {
    let url = url.trim();
    if url.is_empty() || url == "about:blank" || url.starts_with("devtools://") {
        return false;
    }
    if urls.first().map(String::as_str) == Some(url) {
        return false;
    }
    urls.retain(|existing| existing != url);
    urls.insert(0, url.to_string());
    urls.truncate(MAX_HISTORY);
    true
}

fn normalize(urls: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    urls.into_iter()
        .filter_map(|url| {
            let url = url.trim();
            (!url.is_empty()
                && url != "about:blank"
                && !url.starts_with("devtools://")
                && seen.insert(url.to_string()))
            .then(|| url.to_string())
        })
        .take(MAX_HISTORY)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_moves_repeated_urls_to_the_front() {
        let mut urls = vec!["https://b.example/".into(), "https://a.example/".into()];
        assert!(record(&mut urls, "https://a.example/"));
        assert_eq!(urls, vec!["https://a.example/", "https://b.example/"]);
        assert!(!record(&mut urls, "https://a.example/"));
    }

    #[test]
    fn record_skips_blank_pages() {
        let mut urls = Vec::new();
        assert!(!record(&mut urls, "about:blank"));
        assert!(!record(
            &mut urls,
            " devtools://devtools/bundled/inspector.html"
        ));
        assert!(!record(&mut urls, ""));
        assert!(urls.is_empty());
    }

    #[test]
    fn save_and_load_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested/history.json");
        let urls = vec![
            "https://a.example/".to_string(),
            "https://b.example/".to_string(),
        ];
        save_to(&path, &urls).unwrap();
        assert_eq!(load_from(&path), urls);
        // A second save replaces the existing file.
        let urls = vec!["https://c.example/".to_string()];
        save_to(&path, &urls).unwrap();
        assert_eq!(load_from(&path), urls);
    }

    #[test]
    fn malformed_history_loads_empty() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.json");
        fs::write(&path, b"not json").unwrap();
        assert!(load_from(&path).is_empty());
    }
}
