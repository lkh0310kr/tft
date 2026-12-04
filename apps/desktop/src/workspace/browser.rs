//! The browser pane's state: one Chromium surface shared by the workspace's
//! browser tabs, with each tab's URL/title persisted in its `viewState`.

use serde_json::Value;
use tft_app::{PaneKind, Tab};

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

pub(super) fn browser_id(tab: &Tab) -> Option<u64> {
    tab.view_state
        .as_ref()
        .and_then(|state| state.get("browser"))
        .and_then(Value::as_u64)
}

pub(super) fn set_browser_id(tab: &mut Tab, id: u64) {
    let mut state = tab
        .view_state
        .take()
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default();
    state.insert("browser".into(), Value::from(id));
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

#[cfg(target_os = "macos")]
pub(super) use macos::BrowserPaneState;

#[cfg(target_os = "macos")]
mod macos {
    use gpui::{
        div, prelude::*, App, AppContext, Context, Entity, FocusHandle, Focusable, IntoElement,
        Render, Subscription, Window,
    };
    use tft_browser::BrowserState;
    use tft_browser_cef::{BrowserEvent, BrowserView};

    use crate::pane::{PaneHost, PaneInstance, PaneKind, PaneRegistry, PaneRequest, PaneScope};

    /// The stable registry entry for the one browser surface. The lifecycle
    /// stays in `BrowserPaneState`; this entity only paints and focuses the
    /// view that state currently holds.
    pub(crate) struct BrowserPane {
        view: Option<Entity<BrowserView>>,
        focus: FocusHandle,
    }

    impl BrowserPane {
        fn new(cx: &mut Context<Self>) -> Self {
            Self {
                view: None,
                focus: cx.focus_handle(),
            }
        }

        fn set_view(&mut self, view: Option<Entity<BrowserView>>, cx: &mut Context<Self>) {
            self.view = view;
            cx.notify();
        }
    }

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
    }

    impl BrowserPaneInstance {
        pub(crate) fn new(pane: Entity<BrowserPane>) -> Self {
            Self { pane }
        }
    }

    impl PaneInstance for BrowserPaneInstance {
        fn kind(&self) -> PaneKind {
            PaneKind::BROWSER
        }

        fn scope(&self) -> PaneScope {
            PaneScope::Singleton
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
                .as_ref()
                .map_or(serde_json::Value::Null, |view| view_state_json(view, cx))
        }

        fn refresh(&mut self, _host: &PaneHost<'_>, _cx: &mut App) {}

        fn command(
            &mut self,
            id: &str,
            host: &mut PaneHost<'_>,
            _window: &mut Window,
            _cx: &mut App,
        ) -> bool {
            if !id.starts_with("browser:") {
                return false;
            }
            if let Some(requests) = host.requests.as_mut() {
                requests.push(PaneRequest::RunCommand(id.to_string()));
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

    pub(crate) struct BrowserPaneState {
        pub(crate) view: Option<Entity<BrowserView>>,
        pub(crate) subscription: Option<Subscription>,
        pub(crate) next_id: u64,
        pane: Entity<BrowserPane>,
    }

    impl BrowserPaneState {
        pub(crate) fn new(cx: &mut Context<super::super::Workspace>) -> Self {
            Self {
                view: None,
                subscription: None,
                next_id: 0,
                pane: cx.new(BrowserPane::new),
            }
        }

        pub(crate) fn register(&self, panes: &mut PaneRegistry, _cx: &App) {
            panes.register(PaneKind::BROWSER, PaneScope::Singleton);
            panes.insert(Box::new(BrowserPaneInstance::new(self.pane.clone())));
        }

        pub(crate) fn view(&self) -> Option<Entity<BrowserView>> {
            self.view.clone()
        }

        pub(crate) fn allocate_id(&mut self) -> u64 {
            if self.next_id == 0 {
                self.next_id = 1;
            }
            let id = self.next_id;
            self.next_id += 1;
            id
        }

        pub(crate) fn note_id(&mut self, id: u64) {
            self.next_id = self.next_id.max(id + 1);
        }

        pub(crate) fn create(
            &mut self,
            workspace_tab: u64,
            url: String,
            cx: &mut Context<super::super::Workspace>,
        ) -> FocusHandle {
            let view = cx.new(|cx| BrowserView::new(1, workspace_tab, url, cx));
            let subscription =
                cx.subscribe(
                    &view,
                    move |this, _, event: &BrowserEvent, cx| match event {
                        BrowserEvent::StateChanged(state) => {
                            this.store_browser_state(workspace_tab, state.clone(), cx)
                        }
                        BrowserEvent::OpenTab { url, foreground } => {
                            this.open_browser_url(url, *foreground, cx)
                        }
                        BrowserEvent::OpenExternal { url } => cx.open_url(url),
                    },
                );
            let focus = view.read(cx).focus_handle(cx);
            self.pane
                .update(cx, |pane, cx| pane.set_view(Some(view.clone()), cx));
            self.view = Some(view);
            self.subscription = Some(subscription);
            focus
        }

        pub(crate) fn select(
            &self,
            workspace_tab: u64,
            url: &str,
            cx: &mut Context<super::super::Workspace>,
        ) {
            let Some(view) = self.view.clone() else {
                return;
            };
            view.update(cx, |view, cx| {
                view.select_workspace_tab(workspace_tab, url, cx)
            });
        }

        pub(crate) fn close(&self, workspace_tab: u64, cx: &mut Context<super::super::Workspace>) {
            let Some(view) = self.view.clone() else {
                return;
            };
            view.update(cx, |view, cx| view.close_workspace_tab(workspace_tab, cx));
        }

        pub(crate) fn hide(&self, cx: &mut Context<super::super::Workspace>) {
            if let Some(view) = self.view.clone() {
                view.update(cx, |view, _| view.hide());
            }
        }

        pub(crate) fn find(&self, window: &mut Window, cx: &mut Context<super::super::Workspace>) {
            if let Some(view) = self.view.clone() {
                view.update(cx, |view, cx| view.open_find(window, cx));
            }
        }

        pub(crate) fn save_pdf(&self, cx: &mut Context<super::super::Workspace>) {
            if let Some(view) = self.view.clone() {
                view.update(cx, |view, cx| view.save_pdf(cx));
            }
        }

        pub(crate) fn print(&self, cx: &mut Context<super::super::Workspace>) {
            if let Some(view) = self.view.clone() {
                view.update(cx, |view, _| view.print());
            }
        }

        pub(crate) fn devtools(&self, cx: &mut Context<super::super::Workspace>) {
            if let Some(view) = self.view.clone() {
                view.update(cx, |view, cx| view.open_devtools(cx));
            }
        }

        pub(crate) fn find_next(&self, forward: bool, cx: &mut Context<super::super::Workspace>) {
            if let Some(view) = self.view.clone() {
                view.update(cx, |view, cx| view.find_next(forward, cx));
            }
        }

        pub(crate) fn zoom(&self, steps: i32, cx: &mut Context<super::super::Workspace>) {
            if let Some(view) = self.view.clone() {
                view.update(cx, |view, cx| view.zoom(steps, cx));
            }
        }

        pub(crate) fn zoom_reset(&self, cx: &mut Context<super::super::Workspace>) {
            if let Some(view) = self.view.clone() {
                view.update(cx, |view, cx| view.zoom_reset(cx));
            }
        }

        pub(crate) fn back(&self, cx: &mut Context<super::super::Workspace>) {
            if let Some(view) = self.view.clone() {
                view.update(cx, |view, cx| view.go_back(cx));
            }
        }

        pub(crate) fn forward(&self, cx: &mut Context<super::super::Workspace>) {
            if let Some(view) = self.view.clone() {
                view.update(cx, |view, cx| view.go_forward(cx));
            }
        }

        pub(crate) fn reload(&self, cx: &mut Context<super::super::Workspace>) {
            if let Some(view) = self.view.clone() {
                view.update(cx, |view, cx| view.reload(cx));
            }
        }

        pub(crate) fn focus_address(
            &self,
            window: &mut Window,
            cx: &mut Context<super::super::Workspace>,
        ) {
            if let Some(view) = self.view.clone() {
                view.update(cx, |view, cx| view.focus_address(window, cx));
            }
        }

        pub(crate) fn browser_state(&self, cx: &App) -> Option<BrowserState> {
            self.view.as_ref().map(|view| view.read(cx).state().clone())
        }
    }
}

#[cfg(not(target_os = "macos"))]
#[derive(Default)]
pub(super) struct BrowserPaneState {
    next_id: u64,
}

#[cfg(not(target_os = "macos"))]
impl BrowserPaneState {
    pub(crate) fn new(_cx: &mut gpui::Context<super::Workspace>) -> Self {
        Self::default()
    }

    pub(crate) fn register(&self, _panes: &mut crate::pane::PaneRegistry, _cx: &gpui::App) {}

    pub(crate) fn allocate_id(&mut self) -> u64 {
        if self.next_id == 0 {
            self.next_id = 1;
        }
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub(crate) fn note_id(&mut self, id: u64) {
        self.next_id = self.next_id.max(id + 1);
    }
}

impl super::Workspace {
    /// `browser:open`: a new browser tab in the active group.
    pub fn open_browser(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) {
        self.reset_preview(cx);
        self.flush_save(cx);
        self.active_group_state.stash_active_tab();
        let mut tab = Tab::empty(super::ViewMode::Pane(PaneKind::BROWSER));
        let start = start_url();
        let id = self.browser.allocate_id();
        set_browser_id(&mut tab, id);
        set_browser_url(&mut tab, &start);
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
        self.active_group_state.stash_active_tab();
        let mut tab = Tab::empty(super::ViewMode::Pane(PaneKind::BROWSER));
        let id = self.browser.allocate_id();
        set_browser_id(&mut tab, id);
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
        if self.active_group_state.mode == super::ViewMode::Pane(PaneKind::BROWSER) {
            if let Some(index) = self
                .active_group_state
                .tabs
                .iter()
                .position(|tab| tab.mode != super::ViewMode::Pane(PaneKind::BROWSER))
            {
                self.activate_tab(index, cx);
            }
            return;
        }
        self.open_browser(window, cx);
    }

    /// `browser:close`: close the active browser tab.
    pub fn close_browser(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) {
        if self.active_group_state.mode != super::ViewMode::Pane(PaneKind::BROWSER) {
            return;
        }
        let index = self.active_group_state.active_tab;
        self.close_tab(index, cx);
        self.focus_main(window, cx);
    }

    /// Whether a group other than the one being loaded has a browser tab on
    /// its active tab. That group paints the shared Chromium surface.
    #[cfg(target_os = "macos")]
    fn another_group_shows_browser(&self) -> bool {
        let current = self.active_group_id();
        self.groups.iter().any(|group| {
            group.state.id != current
                && group
                    .state
                    .tabs
                    .get(group.state.active_tab)
                    .is_some_and(|tab| tab.mode == super::ViewMode::Pane(PaneKind::BROWSER))
        })
    }

    #[cfg(target_os = "macos")]
    pub(super) fn ensure_browser_for_active(&mut self, cx: &mut gpui::Context<Self>) {
        let index = self.active_group_state.active_tab;
        let Some((url, id)) = self
            .active_group_state
            .tabs
            .get(index)
            .filter(|tab| tab.mode == super::ViewMode::Pane(PaneKind::BROWSER))
            .map(|tab| (browser_url(tab), browser_id(tab)))
        else {
            // The Chromium surface is shared. A split group can still show a
            // browser tab while the focused group shows a note; hiding here
            // would blank that pane (and does so while restoring a layout
            // whose active leaf is the note side).
            if !self.another_group_shows_browser() {
                self.browser.hide(cx);
            }
            return;
        };
        let id = match id {
            Some(id) => {
                self.browser.note_id(id);
                id
            }
            None => {
                let id = self.browser.allocate_id();
                if let Some(tab) = self.active_group_state.tabs.get_mut(index) {
                    set_browser_id(tab, id);
                }
                id
            }
        };
        if self.browser.view().is_none() {
            self.browser.create(id, url, cx);
        } else {
            self.browser.select(id, &url, cx);
        }
    }

    #[cfg(not(target_os = "macos"))]
    pub(super) fn ensure_browser_for_active(&mut self, _cx: &mut gpui::Context<Self>) {}

    #[cfg(target_os = "macos")]
    fn store_browser_state(
        &mut self,
        workspace_tab: u64,
        state: tft_browser::BrowserState,
        cx: &mut gpui::Context<Self>,
    ) {
        let Some(tab) = self
            .active_group_state
            .tabs
            .iter_mut()
            .find(|tab| browser_id(tab) == Some(workspace_tab))
        else {
            return;
        };
        if tab.mode != super::ViewMode::Pane(PaneKind::BROWSER) {
            return;
        }
        set_browser_state(tab, &state.url, &state.title);
        cx.notify();
    }

    pub fn browser_back(&mut self, cx: &mut gpui::Context<Self>) {
        #[cfg(target_os = "macos")]
        self.browser.back(cx);
        #[cfg(not(target_os = "macos"))]
        let _ = cx;
    }

    pub fn browser_forward(&mut self, cx: &mut gpui::Context<Self>) {
        #[cfg(target_os = "macos")]
        self.browser.forward(cx);
        #[cfg(not(target_os = "macos"))]
        let _ = cx;
    }

    pub fn browser_reload(&mut self, cx: &mut gpui::Context<Self>) {
        #[cfg(target_os = "macos")]
        self.browser.reload(cx);
        #[cfg(not(target_os = "macos"))]
        let _ = cx;
    }

    pub fn browser_focus_address(
        &mut self,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) {
        #[cfg(target_os = "macos")]
        self.browser.focus_address(window, cx);
        #[cfg(not(target_os = "macos"))]
        {
            let _ = window;
            let _ = cx;
        }
    }

    pub(super) fn close_browser_for_tab(&mut self, id: u64, cx: &mut gpui::Context<Self>) {
        #[cfg(target_os = "macos")]
        self.browser.close(id, cx);
        #[cfg(not(target_os = "macos"))]
        let _ = (id, cx);
    }

    pub(super) fn prune_browser_tabs(&mut self, cx: &mut gpui::Context<Self>) {
        #[cfg(target_os = "macos")]
        {
            use std::collections::HashSet;
            let keep: HashSet<u64> = self
                .active_group_state
                .tabs
                .iter()
                .filter(|tab| tab.mode == super::ViewMode::Pane(PaneKind::BROWSER))
                .filter_map(browser_id)
                .collect();
            if let Some(view) = self.browser.view() {
                view.update(cx, |view, cx| view.retain_tabs(&keep, cx));
            }
        }
        #[cfg(not(target_os = "macos"))]
        let _ = cx;
    }

    pub fn browser_find(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) {
        #[cfg(target_os = "macos")]
        self.browser.find(window, cx);
        #[cfg(not(target_os = "macos"))]
        {
            let _ = window;
            let _ = cx;
        }
    }

    pub fn browser_save_pdf(&mut self, cx: &mut gpui::Context<Self>) {
        #[cfg(target_os = "macos")]
        self.browser.save_pdf(cx);
        #[cfg(not(target_os = "macos"))]
        let _ = cx;
    }

    pub fn browser_print(&mut self, cx: &mut gpui::Context<Self>) {
        #[cfg(target_os = "macos")]
        self.browser.print(cx);
        #[cfg(not(target_os = "macos"))]
        let _ = cx;
    }

    pub fn browser_devtools(&mut self, cx: &mut gpui::Context<Self>) {
        #[cfg(target_os = "macos")]
        self.browser.devtools(cx);
        #[cfg(not(target_os = "macos"))]
        let _ = cx;
    }

    pub fn browser_find_next(&mut self, forward: bool, cx: &mut gpui::Context<Self>) {
        #[cfg(target_os = "macos")]
        self.browser.find_next(forward, cx);
        #[cfg(not(target_os = "macos"))]
        let _ = (forward, cx);
    }

    pub fn browser_zoom(&mut self, steps: i32, cx: &mut gpui::Context<Self>) {
        #[cfg(target_os = "macos")]
        self.browser.zoom(steps, cx);
        #[cfg(not(target_os = "macos"))]
        let _ = (steps, cx);
    }

    pub fn browser_zoom_reset(&mut self, cx: &mut gpui::Context<Self>) {
        #[cfg(target_os = "macos")]
        self.browser.zoom_reset(cx);
        #[cfg(not(target_os = "macos"))]
        let _ = cx;
    }

    pub fn browser_open_external(&mut self, cx: &mut gpui::Context<Self>) {
        #[cfg(target_os = "macos")]
        let url = self
            .browser
            .browser_state(cx)
            .map(|state| state.url)
            .filter(|url: &String| !url.is_empty());
        #[cfg(not(target_os = "macos"))]
        let url: Option<String> = None;
        if let Some(url) = url {
            cx.open_url(&url);
        } else {
            self.report("The browser has no page to open yet", cx);
        }
    }
}

impl super::Workspace {
    /// Browser commands the shell forwards to this pane. False means the id
    /// belongs to another pane or the workspace.
    pub(super) fn run_browser_command(
        &mut self,
        id: &str,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> bool {
        match id {
            "browser:open" | "browser:new" => self.open_browser(window, cx),
            "browser:toggle" => self.toggle_browser(window, cx),
            "browser:close" => self.close_browser(window, cx),
            "browser:back" => self.browser_back(cx),
            "browser:forward" => self.browser_forward(cx),
            "browser:reload" => self.browser_reload(cx),
            "browser:focus-address" => self.browser_focus_address(window, cx),
            "browser:find" => self.browser_find(window, cx),
            "browser:find-next" => self.browser_find_next(true, cx),
            "browser:find-previous" => self.browser_find_next(false, cx),
            "browser:zoom-in" => self.browser_zoom(1, cx),
            "browser:zoom-out" => self.browser_zoom(-1, cx),
            "browser:zoom-reset" => self.browser_zoom_reset(cx),
            "browser:devtools" => self.browser_devtools(cx),
            "browser:print" => self.browser_print(cx),
            "browser:save-pdf" => self.browser_save_pdf(cx),
            "browser:open-external" => self.browser_open_external(cx),
            _ => return false,
        }
        true
    }
}
