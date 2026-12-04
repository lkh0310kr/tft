//! The browser pane's state: one Chromium surface shared by the workspace's
//! browser tabs, with each tab's URL/title persisted in its `viewState`.

use serde_json::Value;
use tft_app::Tab;

/// `TFT_BROWSER_START` lets tests point a new browser tab at a local page.
pub(super) fn start_url() -> String {
    std::env::var("TFT_BROWSER_START").unwrap_or_else(|_| "https://duckduckgo.com/".to_string())
}

/// The URL a browser tab should show.
#[cfg(test)]
pub(super) fn browser_url(tab: &Tab) -> String {
    tab.view_state
        .as_ref()
        .and_then(|state| state.get("url"))
        .and_then(Value::as_str)
        .filter(|url| !url.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(start_url)
}

pub(super) fn set_browser_url(tab: &mut Tab, url: &str) {
    let mut state = tab
        .view_state
        .take()
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default();
    state.insert("url".into(), Value::String(url.to_string()));
    tab.view_state = Some(Value::Object(state));
}

pub(super) fn set_browser_state(tab: &mut Tab, url: &str, title: &str) {
    let mut state = tab
        .view_state
        .take()
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default();
    state.insert("url".into(), Value::String(url.to_string()));
    if title.trim().is_empty() {
        state.shift_remove("title");
    } else {
        state.insert("title".into(), Value::String(title.to_string()));
    }
    tab.view_state = Some(Value::Object(state));
}

impl super::Workspace {
    /// `browser:open`: a new browser tab in the active group.
    pub fn open_browser(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) {
        self.reset_preview(cx);
        self.flush_save(cx);
        self.stash_active_tab(cx);
        let mut tab = Tab::empty(super::PaneKind::BROWSER);
        set_browser_url(&mut tab, &start_url());
        let index = tft_app::place_new_tab(
            &mut self.active_group_state.tabs,
            self.active_group_state.active_tab,
            tab,
        );
        self.active_group_state.active_tab = index;
        self.load_tab(cx);
        self.focus_main(window, cx);
        cx.notify();
    }

    /// Opens a browser tab for a page-requested target (Cmd/middle click).
    pub fn open_browser_url(&mut self, url: &str, foreground: bool, cx: &mut gpui::Context<Self>) {
        self.stash_active_tab(cx);
        let mut tab = Tab::empty(super::PaneKind::BROWSER);
        set_browser_url(&mut tab, url);
        let index = tft_app::place_new_tab(
            &mut self.active_group_state.tabs,
            self.active_group_state.active_tab,
            tab,
        );
        if foreground {
            self.active_group_state.active_tab = index;
            self.load_tab(cx);
        } else {
            cx.notify();
        }
    }

    /// `browser:toggle`: leave the browser for the previous tab, or open one.
    pub fn toggle_browser(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) {
        if self.active_group_state.mode() == super::PaneKind::BROWSER {
            if let Some(index) = self
                .active_group_state
                .tabs
                .iter()
                .position(|tab| tab.mode != super::PaneKind::BROWSER)
            {
                self.activate_tab(index, cx);
            }
            return;
        }
        self.open_browser(window, cx);
    }

    /// `browser:close`: close the active browser tab.
    pub fn close_browser(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) {
        if self.active_group_state.mode() != super::PaneKind::BROWSER {
            return;
        }
        let index = self.active_group_state.active_tab;
        self.close_tab(index, cx);
        self.focus_main(window, cx);
    }

    /// Whether a group other than the one being loaded has a browser tab on
    /// its active tab. That group paints the shared Chromium surface.
    fn another_group_shows_browser(&self) -> bool {
        let current = self.active_group_id();
        self.groups.iter().any(|group| {
            group.state.id != current
                && group
                    .state
                    .tabs
                    .get(group.state.active_tab)
                    .is_some_and(|tab| tab.mode == super::PaneKind::BROWSER)
        })
    }

    pub(super) fn ensure_browser_for_active(&mut self, cx: &mut gpui::Context<Self>) {
        let index = self.active_group_state.active_tab;
        let tab = self
            .active_group_state
            .tabs
            .get(index)
            .filter(|tab| tab.mode == super::PaneKind::BROWSER)
            .cloned();
        if tab.is_none() {
            // The Chromium surface is shared. A split group can still show a
            // browser tab while the focused group shows a note; hiding here
            // would blank that pane (and does so while restoring a layout
            // whose active leaf is the note side).
            if self.another_group_shows_browser() {
                return;
            }
        }
        let host = crate::pane::PaneHost {
            vault: None,
            requests: None,
        };
        self.panes
            .sync_tab(super::PaneKind::BROWSER, tab.as_ref(), &host, cx);
    }

    /// A browser tab asked for its URL/title to be stored.
    pub(super) fn store_browser_state(
        &mut self,
        workspace_tab: u64,
        url: &str,
        title: &str,
        cx: &mut gpui::Context<Self>,
    ) {
        let Some(tab) = self
            .active_group_state
            .tabs
            .iter_mut()
            .find(|tab| tab.id == workspace_tab)
        else {
            return;
        };
        if tab.mode != super::PaneKind::BROWSER {
            return;
        }
        set_browser_state(tab, url, title);
        cx.notify();
    }

    pub(super) fn close_browser_for_tab(&mut self, id: u64, cx: &mut gpui::Context<Self>) {
        self.panes.close_tab(super::PaneKind::BROWSER, id, cx);
    }

    pub(super) fn prune_browser_tabs(&mut self, cx: &mut gpui::Context<Self>) {
        let keep: std::collections::HashSet<u64> = self
            .active_group_state
            .tabs
            .iter()
            .filter(|tab| tab.mode == super::PaneKind::BROWSER)
            .map(|tab| tab.id)
            .collect();
        self.panes.prune_tabs(super::PaneKind::BROWSER, &keep, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{browser_url, set_browser_state, set_browser_url, start_url};
    use tft_app::{PaneKind, Tab};

    fn tab() -> Tab {
        Tab::empty(PaneKind::BROWSER)
    }

    #[test]
    fn a_browser_tab_keeps_its_url_and_title_in_view_state() {
        let mut tab = tab();
        assert_eq!(browser_url(&tab), start_url());
        set_browser_url(&mut tab, "https://example.com/page");
        assert_eq!(browser_url(&tab), "https://example.com/page");
        set_browser_state(&mut tab, "https://example.com/next", "Next");
        assert_eq!(browser_url(&tab), "https://example.com/next");
        assert_eq!(
            tab.view_state.as_ref().and_then(|s| s.get("title")),
            Some(&serde_json::json!("Next"))
        );
    }

    #[test]
    fn storing_browser_state_keeps_the_tabs_other_keys() {
        let mut tab = tab();
        set_browser_url(&mut tab, "https://example.com/");
        set_browser_state(&mut tab, "https://example.com/", "Title");
        let state = tab.view_state.as_ref().unwrap();
        assert_eq!(state["url"], serde_json::json!("https://example.com/"));
        assert_eq!(state["title"], serde_json::json!("Title"));
    }
}
