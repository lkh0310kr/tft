//! The browser pane's state: one Chromium surface shared by the workspace's
//! browser tabs, with each tab's URL/title persisted in its `viewState`.

use serde_json::Value;
use tft_app::Tab;

/// `TFT_BROWSER_START` lets tests point a new browser tab at a local page.
pub(super) fn start_url() -> String {
    std::env::var("TFT_BROWSER_START").unwrap_or_else(|_| "https://duckduckgo.com/".to_string())
}

/// The URL a browser tab should show.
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

fn open_browser(host: &mut dyn tft_plugin_api::ShellHost) {
    host.open_pane(super::PaneKind::BROWSER);
}

fn toggle_browser(host: &mut dyn tft_plugin_api::ShellHost) {
    host.toggle_pane(super::PaneKind::BROWSER);
}

fn close_browser(host: &mut dyn tft_plugin_api::ShellHost) {
    host.close_pane(super::PaneKind::BROWSER);
}

#[cfg(target_os = "macos")]
pub(super) const PLUGIN: tft_plugin_api::Plugin<crate::pane::PaneFactory> =
    tft_plugin_api::Plugin {
        id: "browser",
        manifest: tft_plugin_api::PluginManifest {
            panes: &[tft_plugin_api::PaneContribution {
                kind: super::PaneKind::BROWSER,
                spec: crate::pane::PaneSpec::new(crate::pane::PaneScope::Singleton)
                    .leaf(crate::pane::PaneLeaf::Browser)
                    .missing("The browser is starting"),
                factory: Some(macos::create_pane),
            }],
            commands: &[
                tft_plugin_api::CommandContribution {
                    id: "browser:open",
                    run: tft_plugin_api::CommandRun::Shell(open_browser),
                },
                tft_plugin_api::CommandContribution {
                    id: "browser:new",
                    run: tft_plugin_api::CommandRun::Shell(open_browser),
                },
                tft_plugin_api::CommandContribution {
                    id: "browser:toggle",
                    run: tft_plugin_api::CommandRun::Shell(toggle_browser),
                },
                tft_plugin_api::CommandContribution {
                    id: "browser:close",
                    run: tft_plugin_api::CommandRun::Shell(close_browser),
                },
                tft_plugin_api::CommandContribution {
                    id: "browser:back",
                    run: tft_plugin_api::CommandRun::Pane(super::PaneKind::BROWSER),
                },
                tft_plugin_api::CommandContribution {
                    id: "browser:forward",
                    run: tft_plugin_api::CommandRun::Pane(super::PaneKind::BROWSER),
                },
                tft_plugin_api::CommandContribution {
                    id: "browser:reload",
                    run: tft_plugin_api::CommandRun::Pane(super::PaneKind::BROWSER),
                },
                tft_plugin_api::CommandContribution {
                    id: "browser:focus-address",
                    run: tft_plugin_api::CommandRun::Pane(super::PaneKind::BROWSER),
                },
                tft_plugin_api::CommandContribution {
                    id: "browser:find",
                    run: tft_plugin_api::CommandRun::Pane(super::PaneKind::BROWSER),
                },
                tft_plugin_api::CommandContribution {
                    id: "browser:find-next",
                    run: tft_plugin_api::CommandRun::Pane(super::PaneKind::BROWSER),
                },
                tft_plugin_api::CommandContribution {
                    id: "browser:find-previous",
                    run: tft_plugin_api::CommandRun::Pane(super::PaneKind::BROWSER),
                },
                tft_plugin_api::CommandContribution {
                    id: "browser:zoom-in",
                    run: tft_plugin_api::CommandRun::Pane(super::PaneKind::BROWSER),
                },
                tft_plugin_api::CommandContribution {
                    id: "browser:zoom-out",
                    run: tft_plugin_api::CommandRun::Pane(super::PaneKind::BROWSER),
                },
                tft_plugin_api::CommandContribution {
                    id: "browser:zoom-reset",
                    run: tft_plugin_api::CommandRun::Pane(super::PaneKind::BROWSER),
                },
                tft_plugin_api::CommandContribution {
                    id: "browser:devtools",
                    run: tft_plugin_api::CommandRun::Pane(super::PaneKind::BROWSER),
                },
                tft_plugin_api::CommandContribution {
                    id: "browser:print",
                    run: tft_plugin_api::CommandRun::Pane(super::PaneKind::BROWSER),
                },
                tft_plugin_api::CommandContribution {
                    id: "browser:save-pdf",
                    run: tft_plugin_api::CommandRun::Pane(super::PaneKind::BROWSER),
                },
                tft_plugin_api::CommandContribution {
                    id: "browser:open-external",
                    run: tft_plugin_api::CommandRun::Pane(super::PaneKind::BROWSER),
                },
            ],
        },
    };

#[cfg(not(target_os = "macos"))]
pub(super) const PLUGIN: tft_plugin_api::Plugin<crate::pane::PaneFactory> =
    tft_plugin_api::Plugin {
        id: "browser",
        manifest: tft_plugin_api::PluginManifest {
            panes: &[tft_plugin_api::PaneContribution {
                kind: super::PaneKind::BROWSER,
                spec: crate::pane::PaneSpec::new(crate::pane::PaneScope::Singleton)
                    .leaf(crate::pane::PaneLeaf::Browser)
                    .missing("The browser is starting"),
                factory: None,
            }],
            commands: &[
                tft_plugin_api::CommandContribution {
                    id: "browser:open",
                    run: tft_plugin_api::CommandRun::Shell(open_browser),
                },
                tft_plugin_api::CommandContribution {
                    id: "browser:new",
                    run: tft_plugin_api::CommandRun::Shell(open_browser),
                },
                tft_plugin_api::CommandContribution {
                    id: "browser:toggle",
                    run: tft_plugin_api::CommandRun::Shell(toggle_browser),
                },
                tft_plugin_api::CommandContribution {
                    id: "browser:close",
                    run: tft_plugin_api::CommandRun::Shell(close_browser),
                },
            ],
        },
    };

#[cfg(target_os = "macos")]
mod macos {
    use gpui::{
        div, prelude::*, App, AppContext, Context, Entity, EventEmitter, FocusHandle, Focusable,
        IntoElement, Render, Subscription, Window,
    };
    use tft_browser_cef::{BrowserEvent, BrowserView};

    use crate::pane::{PaneEvent, PaneHost, PaneInstance, PaneKind, PaneRequest};

    /// The one Chromium surface. It owns the view, its subscription and the
    /// workspace-tab selection; the registry instance only adapts it to the
    /// pane contract.
    pub(crate) struct BrowserPane {
        view: Option<Entity<BrowserView>>,
        subscription: Option<Subscription>,
        focus: FocusHandle,
    }

    impl BrowserPane {
        fn new(cx: &mut Context<Self>) -> Self {
            Self {
                view: None,
                subscription: None,
                focus: cx.focus_handle(),
            }
        }

        fn show(&mut self, workspace_tab: u64, url: &str, cx: &mut Context<Self>) {
            if let Some(view) = self.view.clone() {
                view.update(cx, |view, cx| {
                    view.select_workspace_tab(workspace_tab, url, cx)
                });
                return;
            }
            let view = cx.new(|cx| BrowserView::new(1, workspace_tab, url, cx));
            let subscription =
                cx.subscribe(&view, move |_, _, event: &BrowserEvent, cx| match event {
                    BrowserEvent::StateChanged(state) => cx.emit(PaneEvent::TabState {
                        tab: workspace_tab,
                        url: state.url.clone(),
                        title: state.title.clone(),
                    }),
                    BrowserEvent::OpenTab { url, foreground } => cx.emit(PaneEvent::OpenUrl {
                        url: url.clone(),
                        foreground: *foreground,
                    }),
                    BrowserEvent::OpenExternal { url } => {
                        cx.emit(PaneEvent::OpenExternal(url.clone()))
                    }
                });
            self.view = Some(view);
            self.subscription = Some(subscription);
            cx.notify();
        }

        fn hide(&self, cx: &mut Context<Self>) {
            if let Some(view) = self.view.clone() {
                view.update(cx, |view, _| view.hide());
            }
        }

        fn close_workspace_tab(&self, workspace_tab: u64, cx: &mut Context<Self>) {
            if let Some(view) = self.view.clone() {
                view.update(cx, |view, cx| view.close_workspace_tab(workspace_tab, cx));
            }
        }

        fn retain_tabs(&self, keep: &std::collections::HashSet<u64>, cx: &mut Context<Self>) {
            if let Some(view) = self.view.clone() {
                view.update(cx, |view, cx| view.retain_tabs(keep, cx));
            }
        }
    }

    impl EventEmitter<PaneEvent> for BrowserPane {}

    impl Focusable for BrowserPane {
        fn focus_handle(&self, cx: &App) -> FocusHandle {
            self.view
                .as_ref()
                .map_or_else(|| self.focus.clone(), |view| view.read(cx).focus_handle(cx))
        }
    }

    impl Render for BrowserPane {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            match self.view.clone() {
                Some(view) => view.into_any_element(),
                None => {
                    let theme = cx.global::<crate::theme::Theme>();
                    div()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .track_focus(&self.focus)
                        .text_color(theme.tokens.text_muted)
                        .child("The browser is starting")
                        .into_any_element()
                }
            }
        }
    }

    pub(crate) struct BrowserPaneInstance {
        pane: Entity<BrowserPane>,
        events: std::rc::Rc<std::cell::RefCell<Vec<PaneEvent>>>,
        _subscription: Subscription,
    }

    impl BrowserPaneInstance {
        pub(crate) fn new(pane: Entity<BrowserPane>, cx: &mut App) -> Self {
            let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
            let queued = events.clone();
            let subscription = cx.subscribe(&pane, move |_, event: &PaneEvent, _| {
                queued.borrow_mut().push(event.clone());
            });
            Self {
                pane,
                events,
                _subscription: subscription,
            }
        }
    }

    impl PaneInstance for BrowserPaneInstance {
        fn kind(&self) -> PaneKind {
            PaneKind::BROWSER
        }

        fn view(&self) -> gpui::AnyView {
            self.pane.clone().into()
        }

        fn focus(&self, cx: &App) -> FocusHandle {
            self.pane.read(cx).focus_handle(cx)
        }

        fn describe(&self, cx: &App, _limit: usize) -> serde_json::Value {
            self.pane
                .read(cx)
                .view
                .clone()
                .as_ref()
                .map_or(serde_json::Value::Null, |view| view_state_json(view, cx))
        }

        fn refresh(&mut self, _host: &PaneHost<'_>, _cx: &mut App) {}

        fn sync_tab(&mut self, tab: Option<&tft_app::Tab>, _host: &PaneHost<'_>, cx: &mut App) {
            let Some(tab) = tab.filter(|tab| tab.mode == PaneKind::BROWSER) else {
                self.pane.update(cx, |pane, cx| pane.hide(cx));
                return;
            };
            let url = super::browser_url(tab);
            let tab_id = tab.id;
            self.pane.update(cx, |pane, cx| pane.show(tab_id, &url, cx));
        }

        fn close_tab(&mut self, tab_id: u64, cx: &mut App) {
            self.pane
                .update(cx, |pane, cx| pane.close_workspace_tab(tab_id, cx));
        }

        fn prune_tabs(&mut self, keep: &std::collections::HashSet<u64>, cx: &mut App) {
            self.pane.update(cx, |pane, cx| pane.retain_tabs(keep, cx));
        }

        fn take_events(&mut self, _cx: &mut App) -> Vec<PaneEvent> {
            std::mem::take(&mut *self.events.borrow_mut())
        }

        fn command(
            &mut self,
            id: &str,
            host: &mut PaneHost<'_>,
            window: &mut Window,
            cx: &mut App,
        ) -> bool {
            let request = match id {
                "browser:open" | "browser:new" => PaneRequest::Open(PaneKind::BROWSER),
                "browser:toggle" => PaneRequest::Toggle(PaneKind::BROWSER),
                "browser:close" => PaneRequest::Close(PaneKind::BROWSER),
                _ => {
                    let Some(view) = self.pane.read(cx).view.clone() else {
                        return false;
                    };
                    match id {
                        "browser:back" => view.update(cx, |view, cx| view.go_back(cx)),
                        "browser:forward" => view.update(cx, |view, cx| view.go_forward(cx)),
                        "browser:reload" => view.update(cx, |view, cx| view.reload(cx)),
                        "browser:focus-address" => {
                            view.update(cx, |view, cx| view.focus_address(window, cx))
                        }
                        "browser:find" => view.update(cx, |view, cx| view.open_find(window, cx)),
                        "browser:find-next" => view.update(cx, |view, cx| view.find_next(true, cx)),
                        "browser:find-previous" => {
                            view.update(cx, |view, cx| view.find_next(false, cx))
                        }
                        "browser:zoom-in" => view.update(cx, |view, cx| view.zoom(1, cx)),
                        "browser:zoom-out" => view.update(cx, |view, cx| view.zoom(-1, cx)),
                        "browser:zoom-reset" => view.update(cx, |view, cx| view.zoom_reset(cx)),
                        "browser:devtools" => view.update(cx, |view, cx| view.open_devtools(cx)),
                        "browser:print" => view.update(cx, |view, _| view.print()),
                        "browser:save-pdf" => view.update(cx, |view, cx| view.save_pdf(cx)),
                        "browser:open-external" => {
                            let url = view.read(cx).state().url.clone();
                            cx.open_url(&url);
                        }
                        _ => return false,
                    }
                    return true;
                }
            };
            if let Some(requests) = host.requests.as_mut() {
                requests.push(request);
            }
            true
        }
    }

    fn view_state_json(view: &Entity<BrowserView>, cx: &App) -> serde_json::Value {
        let state = view.read(cx).state().clone();
        let (find_open, find_count, find_active) = view.read(cx).find_status();
        serde_json::json!({
            "url": state.url,
            "title": state.title,
            "loading": state.loading,
            "can_go_back": state.can_go_back,
            "can_go_forward": state.can_go_forward,
            "error": state.error,
            "find": {
                "open": find_open,
                "count": find_count,
                "active": find_active,
            },
            "zoom": view.read(cx).zoom_level(),
            "progress": view.read(cx).progress(),
            "history": view.read(cx).history(),
            "suggestions": view.read(cx).suggestions(),
            "address_focused": view.read(cx).address_focused(),
            "frame": view.read(cx).frame_size().map(|(width, height)| {
                serde_json::json!({"width": width, "height": height})
            }),
            "suggestion_ix": view.read(cx).selected_suggestion(),
            "dialog": view.read(cx).dialog_info().map(|(kind, message)| {
                serde_json::json!({"kind": kind, "message": message})
            }),
            "downloads": view.read(cx).downloads().iter().map(|download| {
                serde_json::json!({
                    "id": download.id,
                    "name": download.name,
                    "path": download.path,
                    "received": download.received,
                    "total": download.total,
                    "complete": download.complete,
                    "canceled": download.canceled,
                })
            }).collect::<Vec<_>>(),
            "address": view.read(cx).address_text(cx),
            "active_tab": view.read(cx).live_active_tab(),
            "overlays": {
                "popup": {
                    "visible": view.read(cx).overlays().0,
                    "width": view.read(cx).overlays().1,
                    "height": view.read(cx).overlays().2,
                },
                "widget": {
                    "visible": view.read(cx).overlays().3,
                    "bounds": view.read(cx).overlays().4,
                },
            },
            "tabs": view.read(cx).live_tabs().iter().map(|tab| {
                serde_json::json!({
                    "id": tab.id,
                    "url": tab.url,
                    "title": tab.title,
                    "paints": tab.paints,
                    "hidden": tab.hidden,
                })
            }).collect::<Vec<_>>(),
            "cursor": view.read(cx).cursor().map(|cursor| match cursor {
                tft_browser::ipc::CursorKind::Hand => "hand",
                tft_browser::ipc::CursorKind::Text => "text",
                tft_browser::ipc::CursorKind::Crosshair => "crosshair",
            }),
            "bounds": view.read(cx).bounds().map(|(x, y, width, height)| {
                serde_json::json!({
                    "x": x,
                    "y": y,
                    "width": width,
                    "height": height,
                })
            }),
            "menu": view.read(cx).menu().map(|menu| {
                serde_json::json!({
                    "x": menu.x,
                    "y": menu.y,
                    "link_url": menu.link_url,
                    "image_url": menu.image_url,
                })
            }),
        })
    }

    /// Creates the one browser surface and registers it.
    pub(super) fn create_pane(cx: &mut App) -> Option<Box<dyn PaneInstance>> {
        let pane = cx.new(BrowserPane::new);
        Some(Box::new(BrowserPaneInstance::new(pane, cx)))
    }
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
