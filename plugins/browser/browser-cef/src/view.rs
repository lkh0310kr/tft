//! The GPUI browser pane: toolbar, the host's off-screen frame, and input.

use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::ops::Range as StdRange;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    canvas, div, img, prelude::*, px, size, App, Bounds, Context, Corners, CursorStyle,
    ElementInputHandler, Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, NavigationDirection,
    ObjectFit, PathPromptOptions, Pixels, Render, RenderImage, ScrollDelta, ScrollWheelEvent,
    SharedString, Subscription, UTF16Selection, Window,
};
use tft_browser::ipc::{
    Command as HostCommand, ContextMenu, CursorKind, EditKind, ImeKind, MouseKind,
    State as HostState, Target,
};
use tft_browser::{normalize_input, BrowserState};
use tft_shared_ui::component::text_input::{InputEvent as TextInputEvent, TextInput};
use tft_shared_ui::foundation::theme::Theme;

use crate::client::BrowserClient;
use crate::frame::FrameReader;

/// The toolbar ellipsis menu's minimum width, and its inset from the page's
/// top-right corner.
const MORE_MENU_WIDTH: f32 = 190.;
const MORE_MENU_INSET: f32 = 8.;
const MORE_MENU_TOP: f32 = 6.;

/// The bundled SVG shown beside the address: lock for HTTPS, a warning for
/// plain HTTP, and a globe for non-web URLs.
fn security_icon(url: &str) -> &'static str {
    if url.starts_with("https://") {
        "lock"
    } else if url.starts_with("http://") {
        "triangle-alert"
    } else {
        "globe-2"
    }
}

/// A loopback request to the host's DevTools endpoint. The endpoint is
/// unavailable if the port could not be bound.
fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn devtools_target(port: u16, active_url: &str) -> Option<String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(800)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(800)));
    stream
        .write_all(b"GET /json/list HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
        .ok()?;
    let mut response = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                response.extend_from_slice(&chunk[..n]);
                // Content-Length is the end of the response even though the
                // DevTools server keeps the socket open.
                if let Some(header_end) = find_bytes(&response, b"\r\n\r\n") {
                    let headers = String::from_utf8_lossy(&response[..header_end]).to_lowercase();
                    if let Some(length) = headers
                        .lines()
                        .find_map(|line| line.strip_prefix("content-length:"))
                        .and_then(|value| value.trim().parse::<usize>().ok())
                    {
                        if response.len() >= header_end + 4 + length {
                            break;
                        }
                    }
                }
            }
            Err(_) => break,
        }
    }
    let response = String::from_utf8_lossy(&response);
    let body = response.split_once("\r\n\r\n")?.1;
    let targets: serde_json::Value = serde_json::from_str(body.trim()).ok()?;
    let mut fallback = None;
    for target in targets.as_array()? {
        if target.get("type").and_then(|v| v.as_str()) != Some("page") {
            continue;
        }
        let url = target
            .get("url")
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        let ws = target
            .get("webSocketDebuggerUrl")
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        let id = ws.rsplit('/').next().unwrap_or_default();
        if id.is_empty() {
            continue;
        }
        let frontend = format!(
            "http://127.0.0.1:{port}/devtools/inspector.html?ws=127.0.0.1:{port}/devtools/page/{id}"
        );
        if url == active_url {
            return Some(frontend);
        }
        fallback.get_or_insert(frontend);
    }
    fallback
}

enum BrowserDialog {
    Js {
        id: u64,
        kind: String,
        message: String,
        prompt: Option<(Entity<TextInput>, Vec<Subscription>)>,
    },
    Auth {
        id: u64,
        origin: String,
        realm: String,
        user: Entity<TextInput>,
        pass: Entity<TextInput>,
        _subs: Vec<Subscription>,
    },
    Permission {
        id: u64,
        origin: String,
        label: String,
        media: bool,
    },
}

#[derive(Clone)]
pub struct DownloadStatus {
    pub id: u32,
    pub name: String,
    pub path: String,
    pub received: i64,
    pub total: i64,
    pub complete: bool,
    pub canceled: bool,
}

pub enum BrowserEvent {
    StateChanged(BrowserState),
    OpenTab { url: String, foreground: bool },
    OpenExternal { url: String },
}

pub struct BrowserView {
    id: u64,
    state: BrowserState,
    focus: FocusHandle,
    address: Entity<TextInput>,
    _address_subscription: Subscription,
    find: Entity<TextInput>,
    _find_subscription: Subscription,
    find_open: bool,
    find_count: i32,
    find_active: i32,
    refocus_web: bool,
    zoom_level: f64,
    /// Last appearance sent to the host; `Theme` already resolves `system`.
    dark: Option<bool>,
    progress: f64,
    history: Vec<String>,
    suggestions: Vec<String>,
    suggestion_ix: Option<usize>,
    address_focused: bool,
    suggestions_open: bool,
    suppress_suggestion_update: bool,
    focus_subscriptions: Vec<Subscription>,
    downloads: Vec<DownloadStatus>,
    dialog: Option<BrowserDialog>,
    notice: Option<String>,
    cursor: Option<CursorKind>,
    menu: Option<ContextMenu>,
    /// The toolbar's ellipsis menu. Right-click is not forwarded to the page,
    /// so this is where the pane's own actions live.
    more_menu_open: bool,
    client: Option<Arc<BrowserClient>>,
    frame: FrameReader,
    popup_frame: FrameReader,
    widget_frame: FrameReader,
    last_generation: u64,
    popup_generation: u64,
    widget_generation: u64,
    image: Option<Arc<RenderImage>>,
    popup_image: Option<Arc<RenderImage>>,
    widget_image: Option<Arc<RenderImage>>,
    popup_visible: bool,
    popup_size: (f32, f32),
    widget_visible: bool,
    widget_bounds: (i32, i32, i32, i32),
    bounds: Option<Bounds<Pixels>>,
    last_size: (f32, f32),
    scale: f32,
    marked: Option<StdRange<usize>>,
    /// Space/Enter are sent to CEF with a CHAR so the page scrolls/submits;
    /// GPUI also commits the same character through the input handler, so
    /// that duplicate commit is dropped here.
    skip_text: Option<String>,
    navigation_attempts: u64,
    /// Workspace tab id → host logical tab id (0 is the host's first browser).
    tabs: HashMap<u64, u64>,
    next_host_tab: u64,
    active_tab: u64,
    host_tabs: Vec<tft_browser::ipc::TabInfo>,
    host_active_tab: u64,
}

impl EventEmitter<BrowserEvent> for BrowserView {}

impl Focusable for BrowserView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

fn modifiers_bits(modifiers: &gpui::Modifiers, left_down: bool) -> u32 {
    (if modifiers.shift { 2 } else { 0 })
        | (if modifiers.control { 4 } else { 0 })
        | (if modifiers.alt { 8 } else { 0 })
        | (if modifiers.platform { 128 } else { 0 })
        | (if left_down { 16 } else { 0 })
}

fn permission_label(mask: u32) -> String {
    let names = [
        (1, "AR session"),
        (4, "Camera"),
        (16, "Clipboard"),
        (256, "Location"),
        (4096, "Microphone"),
        (32768, "Notifications"),
        (262144, "Protected media"),
        (16777216, "File system"),
    ];
    let mut labels: Vec<&str> = names
        .iter()
        .filter(|(bit, _)| mask & bit != 0)
        .map(|(_, name)| *name)
        .collect();
    if labels.is_empty() {
        labels.push("Permission");
    }
    labels.join(", ")
}

fn button_bits(button: MouseButton) -> u32 {
    match button {
        MouseButton::Left => 16,   // EVENTFLAG_LEFT_MOUSE_BUTTON
        MouseButton::Middle => 32, // EVENTFLAG_MIDDLE_MOUSE_BUTTON
        MouseButton::Right => 64,  // EVENTFLAG_RIGHT_MOUSE_BUTTON
        MouseButton::Navigate(_) => 0,
    }
}

impl BrowserView {
    pub fn new(
        id: u64,
        workspace_tab: u64,
        initial_url: impl Into<String>,
        cx: &mut Context<Self>,
    ) -> Self {
        let initial_url = initial_url.into();
        let initial_url = if initial_url.trim().is_empty() {
            "about:blank".to_string()
        } else {
            initial_url
        };
        let mut state = BrowserState::new(initial_url.clone());
        let client = match BrowserClient::spawn(&initial_url) {
            Ok(client) => Some(Arc::new(client)),
            Err(error) => {
                state.error = Some(error);
                None
            }
        };
        let frame = FrameReader::new(
            client
                .as_ref()
                .map(|client| client.frame_path())
                .unwrap_or_default(),
        );
        let popup_frame = FrameReader::new(
            client
                .as_ref()
                .map(|client| client.popup_frame_path())
                .unwrap_or_default(),
        );
        let widget_frame = FrameReader::new(
            client
                .as_ref()
                .map(|client| client.widget_frame_path())
                .unwrap_or_default(),
        );
        let address = cx.new(|cx| {
            let mut input = TextInput::new("Search or enter address", cx);
            input.set_text(state.url.clone(), cx);
            input
        });
        let subscription = cx.subscribe(
            &address,
            |view, _, event: &TextInputEvent, cx| match event {
                TextInputEvent::Submit => {
                    let selected = view
                        .suggestion_ix
                        .and_then(|ix| view.suggestions.get(ix).cloned());
                    let input =
                        selected.unwrap_or_else(|| view.address.read(cx).text().trim().to_owned());
                    let url = normalize_input(&input);
                    view.suggestions.clear();
                    view.suggestion_ix = None;
                    view.suggestions_open = false;
                    view.suppress_suggestion_update = true;
                    view.state.begin_navigation(url.clone());
                    view.send(HostCommand::Navigate { url: url.clone() });
                    view.address.update(cx, |input, cx| input.set_text(url, cx));
                    cx.emit(BrowserEvent::StateChanged(view.state.clone()));
                    cx.notify();
                }
                TextInputEvent::Changed => view.update_suggestions(cx),
                TextInputEvent::Up => view.move_suggestion(-1, cx),
                TextInputEvent::Down => view.move_suggestion(1, cx),
                TextInputEvent::Cancel => {
                    let url = view.state.url.clone();
                    view.suggestions.clear();
                    view.suggestion_ix = None;
                    view.suggestions_open = false;
                    view.suppress_suggestion_update = true;
                    view.address.update(cx, |input, cx| input.set_text(url, cx));
                    cx.notify();
                }
            },
        );
        let focus = cx.focus_handle();
        let find = cx.new(|cx| TextInput::new("Find in page", cx));
        let find_subscription =
            cx.subscribe(&find, |view, _, event: &TextInputEvent, cx| match event {
                TextInputEvent::Changed => view.run_find(true, false, cx),
                TextInputEvent::Submit | TextInputEvent::Down => view.run_find(true, true, cx),
                TextInputEvent::Up => view.run_find(false, true, cx),
                TextInputEvent::Cancel => view.close_find(cx),
            });
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(16))
                .await;
            if this.update(cx, |_, cx| cx.notify()).is_err() {
                break;
            }
        })
        .detach();
        Self {
            id,
            state,
            focus,
            address,
            _address_subscription: subscription,
            find,
            _find_subscription: find_subscription,
            find_open: false,
            find_count: 0,
            find_active: 0,
            refocus_web: false,
            zoom_level: 0.,
            dark: None,
            progress: 0.,
            history: tft_browser::history::load(),
            suggestions: Vec::new(),
            suggestion_ix: None,
            address_focused: false,
            suggestions_open: false,
            suppress_suggestion_update: false,
            focus_subscriptions: Vec::new(),
            downloads: Vec::new(),
            dialog: None,
            notice: None,
            cursor: None,
            menu: None,
            client,
            frame,
            popup_frame,
            widget_frame,
            last_generation: 0,
            popup_generation: 0,
            widget_generation: 0,
            image: None,
            popup_image: None,
            widget_image: None,
            popup_visible: false,
            popup_size: (480., 600.),
            widget_visible: false,
            widget_bounds: (0, 0, 0, 0),
            bounds: None,
            last_size: (0., 0.),
            scale: 1.,
            marked: None,
            more_menu_open: false,
            skip_text: None,
            navigation_attempts: 0,
            tabs: HashMap::from([(workspace_tab, 0)]),
            next_host_tab: 1,
            active_tab: workspace_tab,
            host_tabs: Vec::new(),
            host_active_tab: 0,
        }
    }

    pub fn state(&self) -> &BrowserState {
        &self.state
    }

    pub fn address_text(&self, cx: &App) -> String {
        self.address.read(cx).text().to_owned()
    }

    pub fn find_status(&self) -> (bool, i32, i32) {
        (self.find_open, self.find_count, self.find_active)
    }

    pub fn zoom_level(&self) -> f64 {
        self.zoom_level
    }

    pub fn host_tabs(&self) -> &[tft_browser::ipc::TabInfo] {
        &self.host_tabs
    }

    /// Reads the host's latest tab list even while the pane is not painted
    /// (for example after the last browser tab closed and a markdown tab is
    /// active, so `poll_host` is not running).
    pub fn live_tabs(&self) -> Vec<tft_browser::ipc::TabInfo> {
        self.client
            .as_ref()
            .map(|client| client.state().tabs)
            .unwrap_or_default()
    }

    pub fn live_active_tab(&self) -> u64 {
        self.client
            .as_ref()
            .map(|client| client.state().active_tab)
            .unwrap_or(0)
    }

    pub fn host_active_tab(&self) -> u64 {
        self.host_active_tab
    }

    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    pub fn dialog_info(&self) -> Option<(String, String)> {
        self.dialog.as_ref().map(|dialog| match dialog {
            BrowserDialog::Js { kind, message, .. } => (kind.clone(), message.clone()),
            BrowserDialog::Auth { origin, realm, .. } => {
                ("auth".to_string(), format!("{origin} {realm}"))
            }
            BrowserDialog::Permission { origin, label, .. } => {
                ("permission".to_string(), format!("{label} {origin}"))
            }
        })
    }

    pub fn history(&self) -> &[String] {
        &self.history
    }

    pub fn suggestions(&self) -> &[String] {
        &self.suggestions
    }

    pub fn address_focused(&self) -> bool {
        self.address_focused
    }

    pub fn selected_suggestion(&self) -> Option<usize> {
        self.suggestion_ix
    }

    /// The most recent painted frame, in device pixels.
    pub fn frame_size(&self) -> Option<(u32, u32)> {
        self.image.as_ref().map(|image| {
            let size = image.size(0);
            (size.width.0.max(0) as u32, size.height.0.max(0) as u32)
        })
    }

    pub fn progress(&self) -> f64 {
        self.progress
    }

    pub fn downloads(&self) -> &[DownloadStatus] {
        &self.downloads
    }

    pub fn overlays(&self) -> (bool, f32, f32, bool, (i32, i32, i32, i32)) {
        (
            self.popup_visible,
            self.popup_size.0,
            self.popup_size.1,
            self.widget_visible,
            self.widget_bounds,
        )
    }

    /// Makes a workspace tab the visible host tab, registering it on first use.
    pub fn select_workspace_tab(&mut self, workspace_tab: u64, url: &str, cx: &mut Context<Self>) {
        let host_tab = match self.tabs.get(&workspace_tab) {
            Some(id) => *id,
            None => {
                let id = self.next_host_tab;
                self.next_host_tab += 1;
                self.tabs.insert(workspace_tab, id);
                self.send(HostCommand::NewTab {
                    id,
                    url: url.to_string(),
                });
                id
            }
        };
        self.active_tab = workspace_tab;
        self.send(HostCommand::SelectTab { id: host_tab });
        cx.notify();
    }

    /// Closes host tabs whose workspace tab disappeared without a direct
    /// close (bulk closes, layout restore).
    pub fn retain_tabs(&mut self, keep: &HashSet<u64>, cx: &mut Context<Self>) {
        let stale: Vec<u64> = self
            .tabs
            .keys()
            .filter(|id| !keep.contains(*id))
            .copied()
            .collect();
        for id in stale {
            self.close_workspace_tab(id, cx);
        }
    }

    pub fn close_workspace_tab(&mut self, workspace_tab: u64, cx: &mut Context<Self>) {
        if let Some(id) = self.tabs.remove(&workspace_tab) {
            self.send(HostCommand::CloseTab { id });
        }
        cx.notify();
    }

    /// The pane moved to a non-browser tab: stop painting every host browser.
    pub fn hide(&mut self) {
        self.send(HostCommand::HideAll);
    }

    pub fn cursor(&self) -> Option<CursorKind> {
        self.cursor
    }

    pub fn menu(&self) -> Option<ContextMenu> {
        if self.more_menu_open {
            let (x, y) = self.more_menu_position();
            return Some(ContextMenu {
                x,
                y,
                link_url: String::new(),
                image_url: String::new(),
            });
        }
        self.menu.clone()
    }

    /// Where the toolbar's ellipsis menu sits inside the page area: its
    /// top-right corner, below the toolbar.
    fn more_menu_position(&self) -> (i32, i32) {
        (
            (self.last_size.0 - MORE_MENU_WIDTH - MORE_MENU_INSET).max(MORE_MENU_INSET) as i32,
            MORE_MENU_TOP as i32,
        )
    }

    /// The page rect in window coordinates, for control-socket automation.
    pub fn bounds(&self) -> Option<(f32, f32, f32, f32)> {
        self.bounds.map(|bounds| {
            (
                f32::from(bounds.origin.x),
                f32::from(bounds.origin.y),
                f32::from(bounds.size.width),
                f32::from(bounds.size.height),
            )
        })
    }

    pub fn set_restored_url(&mut self, url: impl Into<String>, cx: &mut Context<Self>) {
        let url = url.into();
        if url == self.state.url {
            return;
        }
        self.state.begin_navigation(url.clone());
        self.address
            .update(cx, |input, cx| input.set_text(url.clone(), cx));
        self.send(HostCommand::Navigate { url });
        cx.notify();
    }

    pub fn focus_web(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
    }

    fn accept_dialog(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = self.dialog.take() else {
            return;
        };
        match dialog {
            BrowserDialog::Js {
                id, kind, prompt, ..
            } => {
                let text = prompt
                    .as_ref()
                    .map(|(input, _)| input.read(cx).text().to_owned())
                    .unwrap_or_default();
                let _ = kind;
                self.send(HostCommand::JsDialogResult {
                    id,
                    accept: true,
                    prompt: text,
                });
            }
            BrowserDialog::Auth { id, user, pass, .. } => {
                let username = user.read(cx).text().to_owned();
                let password = pass.read(cx).text().to_owned();
                self.send(HostCommand::AuthResult {
                    id,
                    username,
                    password,
                });
            }
            BrowserDialog::Permission { id, media, .. } => {
                let _ = media;
                self.send(HostCommand::PermissionResult { id, accept: true });
            }
        }
        self.refocus_web = true;
        cx.notify();
    }

    fn cancel_dialog(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = self.dialog.take() else {
            return;
        };
        match dialog {
            BrowserDialog::Js { id, .. } => self.send(HostCommand::JsDialogResult {
                id,
                accept: false,
                prompt: String::new(),
            }),
            BrowserDialog::Auth { id, .. } => self.send(HostCommand::AuthResult {
                id,
                username: String::new(),
                password: String::new(),
            }),
            BrowserDialog::Permission { id, .. } => {
                self.send(HostCommand::PermissionResult { id, accept: false })
            }
        }
        self.refocus_web = true;
        cx.notify();
    }

    /// Closes the address popover. Returns whether anything was open.
    fn dismiss_suggestions(&mut self) -> bool {
        let changed =
            self.suggestions_open || !self.suggestions.is_empty() || self.suggestion_ix.is_some();
        self.suggestions_open = false;
        self.suggestions.clear();
        self.suggestion_ix = None;
        changed
    }

    fn update_suggestions(&mut self, cx: &mut Context<Self>) {
        if self.suppress_suggestion_update {
            self.suppress_suggestion_update = false;
            self.suggestions_open = false;
            self.suggestions.clear();
            self.suggestion_ix = None;
            cx.notify();
            return;
        }
        if !self.address_focused {
            self.suggestions_open = false;
            self.suggestions.clear();
            self.suggestion_ix = None;
            cx.notify();
            return;
        }
        self.suggestions_open = true;
        let query = self.address.read(cx).text().trim().to_lowercase();
        self.suggestion_ix = None;
        self.suggestions = if query.is_empty() {
            self.history.iter().take(6).cloned().collect()
        } else {
            let mut matches: Vec<(u8, String)> = self
                .history
                .iter()
                .filter_map(|url| {
                    let lower = url.to_lowercase();
                    let rank = if lower.starts_with(&query) {
                        0
                    } else if lower.contains(&query) {
                        1
                    } else {
                        return None;
                    };
                    Some((rank, url.clone()))
                })
                .collect();
            matches.sort_by_key(|(rank, _)| *rank);
            matches.into_iter().take(8).map(|(_, url)| url).collect()
        };
        cx.notify();
    }

    fn move_suggestion(&mut self, delta: isize, cx: &mut Context<Self>) {
        if self.suggestions.is_empty() {
            return;
        }
        let len = self.suggestions.len() as isize;
        let next = match self.suggestion_ix {
            Some(ix) => (ix as isize + delta).rem_euclid(len) as usize,
            None if delta < 0 => self.suggestions.len() - 1,
            None => 0,
        };
        self.suggestion_ix = Some(next);
        cx.notify();
    }

    fn choose_suggestion(&mut self, url: String, cx: &mut Context<Self>) {
        self.suggestions.clear();
        self.suggestion_ix = None;
        self.suggestions_open = false;
        self.suppress_suggestion_update = true;
        self.address
            .update(cx, |input, cx| input.set_text(url.clone(), cx));
        self.navigate(&url, cx);
    }

    pub fn focus_address(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.address_focused = true;
        self.address.update(cx, |input, cx| {
            input.select_all(cx);
            let focus = input.focus_handle(cx);
            window.focus(&focus, cx);
        });
        self.update_suggestions(cx);
    }

    /// Opens the find bar and searches for whatever it already holds.
    pub fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find_open = true;
        self.run_find(true, false, cx);
        self.find.update(cx, |input, cx| {
            input.select_all(cx);
            let focus = input.focus_handle(cx);
            window.focus(&focus, cx);
        });
        cx.notify();
    }

    pub fn find_next(&mut self, forward: bool, cx: &mut Context<Self>) {
        if self.find_open {
            self.run_find(forward, true, cx);
        }
    }

    pub fn close_find(&mut self, cx: &mut Context<Self>) {
        self.find_open = false;
        self.find_count = 0;
        self.find_active = 0;
        self.refocus_web = true;
        self.send(HostCommand::StopFind);
        cx.notify();
    }

    fn run_find(&mut self, forward: bool, find_next: bool, cx: &mut Context<Self>) {
        let query = self.find.read(cx).text().trim().to_owned();
        if query.is_empty() {
            self.find_count = 0;
            self.find_active = 0;
            self.send(HostCommand::StopFind);
        } else {
            self.send(HostCommand::Find {
                query,
                forward,
                match_case: false,
                find_next,
            });
        }
        cx.notify();
    }

    pub fn save_pdf(&mut self, cx: &mut Context<Self>) {
        if let Ok(path) = std::env::var("TFT_BROWSER_PDF_PATH") {
            self.send(HostCommand::SavePdf { path });
            return;
        }
        let directory = std::env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("."))
            .join("Downloads");
        let picked = cx.prompt_for_new_path(&directory, Some("page.pdf"));
        let client = self.client.clone();
        cx.spawn(async move |_this, _cx| {
            let Ok(Ok(Some(path))) = picked.await else {
                return;
            };
            if let Some(client) = client {
                client.send(HostCommand::SavePdf {
                    path: path.to_string_lossy().into_owned(),
                });
            }
        })
        .detach();
    }

    pub fn print(&mut self) {
        self.send(HostCommand::Print);
    }

    pub fn open_devtools(&mut self, cx: &mut Context<Self>) {
        let Some(port) = self
            .client
            .as_ref()
            .and_then(|client| client.state().debug_port)
        else {
            return;
        };
        let active = self.state.url.clone();
        // The DevTools HTTP endpoint lives in the host; querying it from the
        // GPUI thread can stall while the host is writing a frame. Do it in
        // the background and open the resulting tab from an update.
        cx.spawn(async move |this, cx| {
            let url = cx
                .background_executor()
                .spawn(async move { devtools_target(port, &active) })
                .await;
            if let Some(url) = url {
                let _ = this.update(cx, |_, cx| {
                    cx.emit(BrowserEvent::OpenTab {
                        url,
                        foreground: true,
                    });
                });
            }
        })
        .detach();
    }

    pub fn zoom(&mut self, steps: i32, cx: &mut Context<Self>) {
        self.zoom_level = (self.zoom_level + f64::from(steps) * 0.1).clamp(-2.0, 3.0);
        self.send(HostCommand::Zoom {
            level: self.zoom_level,
        });
        cx.notify();
    }

    pub fn zoom_reset(&mut self, cx: &mut Context<Self>) {
        self.zoom_level = 0.;
        self.send(HostCommand::Zoom { level: 0. });
        cx.notify();
    }

    fn dismiss_menu(&mut self, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            self.send(HostCommand::DismissContextMenu);
            cx.notify();
        }
    }

    fn menu_action(&mut self, action: &str, cx: &mut Context<Self>) {
        self.more_menu_open = false;
        match action {
            "back" => self.go_back(cx),
            "forward" => self.go_forward(cx),
            "reload" => self.reload(cx),
            "copy" => self.send(HostCommand::Edit {
                kind: EditKind::Copy,
            }),
            "select-all" => self.send(HostCommand::Edit {
                kind: EditKind::SelectAll,
            }),
            "open-link" => {
                if let Some(menu) = &self.menu {
                    if !menu.link_url.is_empty() {
                        cx.open_url(&menu.link_url);
                    }
                }
            }
            "open-link-tab" => {
                if let Some(menu) = &self.menu {
                    if !menu.link_url.is_empty() {
                        cx.emit(BrowserEvent::OpenTab {
                            url: menu.link_url.clone(),
                            foreground: true,
                        });
                    }
                }
            }
            "copy-link" => {
                if let Some(menu) = &self.menu {
                    if !menu.link_url.is_empty() {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                            menu.link_url.clone(),
                        ));
                    }
                }
            }
            "save-image" => {
                if let Some(menu) = &self.menu {
                    if !menu.image_url.is_empty() {
                        self.send(HostCommand::Download {
                            url: menu.image_url.clone(),
                        });
                    }
                }
            }
            _ => {}
        }
        self.dismiss_menu(cx);
        cx.notify();
    }

    pub fn go_back(&mut self, cx: &mut Context<Self>) {
        self.send(HostCommand::Back);
        self.state.loading = true;
        cx.notify();
    }

    pub fn go_forward(&mut self, cx: &mut Context<Self>) {
        self.send(HostCommand::Forward);
        self.state.loading = true;
        cx.notify();
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.send(HostCommand::Reload);
        self.state.loading = true;
        cx.notify();
    }

    pub fn navigate(&mut self, input: &str, cx: &mut Context<Self>) {
        let url = normalize_input(input);
        self.state.begin_navigation(url.clone());
        self.address
            .update(cx, |input, cx| input.set_text(url.clone(), cx));
        self.send(HostCommand::Navigate { url });
        cx.emit(BrowserEvent::StateChanged(self.state.clone()));
        cx.notify();
    }

    fn send(&self, command: HostCommand) {
        if let Some(client) = &self.client {
            client.send(command);
        }
    }

    fn apply_host_state(
        &mut self,
        host: HostState,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut changed = false;
        if !host.url.is_empty()
            && host.url != self.state.url
            && !(host.url == "about:blank" && self.state.url != "about:blank")
        {
            let previous = self.state.url.clone();
            let address_text = self.address.read(cx).text();
            let editing = self.address.read(cx).focus_handle(cx).is_focused(window)
                && address_text != previous;
            self.state.url = host.url.clone();
            if !editing {
                self.address
                    .update(cx, |input, cx| input.set_text(host.url.clone(), cx));
            }
            changed = true;
        }
        if !host.title.trim().is_empty() && host.title != self.state.title {
            self.state.title = host.title;
            changed = true;
        }
        if host.loading != self.state.loading {
            self.state.loading = host.loading;
            changed = true;
        }
        if host.can_go_back != self.state.can_go_back {
            self.state.can_go_back = host.can_go_back;
            changed = true;
        }
        if host.can_go_forward != self.state.can_go_forward {
            self.state.can_go_forward = host.can_go_forward;
            changed = true;
        }
        if host.error != self.state.error {
            self.state.error = host.error;
            changed = true;
        }
        if host.cursor != self.cursor {
            self.cursor = host.cursor;
            changed = true;
        }
        if (host.find_count, host.find_active) != (self.find_count, self.find_active) {
            self.find_count = host.find_count;
            self.find_active = host.find_active;
            changed = true;
        }
        if host.context_menu != self.menu {
            self.menu = host.context_menu;
            changed = true;
        }
        if host.tabs != self.host_tabs || host.active_tab != self.host_active_tab {
            self.host_tabs = host.tabs;
            self.host_active_tab = host.active_tab;
            changed = true;
        }
        if (host.popup_visible, host.popup_width, host.popup_height)
            != (self.popup_visible, self.popup_size.0, self.popup_size.1)
        {
            self.popup_visible = host.popup_visible;
            self.popup_size = (host.popup_width, host.popup_height);
            changed = true;
        }
        if (host.widget_visible, host.widget_bounds) != (self.widget_visible, self.widget_bounds) {
            self.widget_visible = host.widget_visible;
            self.widget_bounds = host.widget_bounds;
            changed = true;
        }
        if host.progress != self.progress {
            self.progress = host.progress;
            changed = true;
        }
        if self.state.url == host.url && tft_browser::history::record(&mut self.history, &host.url)
        {
            tft_browser::history::save(&self.history);
        }
        changed
    }

    fn poll_host(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let host = client.state();
        let changed = self.apply_host_state(host, window, cx);
        for (id, title, multiple, save, suggested) in client.take_file_requests() {
            self.prompt_file(id, title, multiple, save, suggested, cx);
        }
        for (url, foreground) in client.take_open_tabs() {
            cx.emit(BrowserEvent::OpenTab { url, foreground });
        }
        for url in client.take_external_urls() {
            cx.emit(BrowserEvent::OpenExternal { url });
        }
        let ui_events = client.take_ui_events();
        for event in ui_events {
            match event {
                tft_browser::ipc::Event::JsDialog {
                    id,
                    kind,
                    message,
                    default_prompt,
                } => {
                    let prompt = if kind == "prompt" {
                        let input = cx.new(|cx| {
                            let mut input = TextInput::new("Value", cx);
                            input.set_text(default_prompt, cx);
                            input
                        });
                        let subs =
                            vec![cx.subscribe(&input, |view, _, event: &TextInputEvent, cx| {
                                match event {
                                    TextInputEvent::Submit => view.accept_dialog(cx),
                                    TextInputEvent::Cancel => view.cancel_dialog(cx),
                                    _ => {}
                                }
                            })];
                        window.focus(&input.read(cx).focus_handle(cx), cx);
                        Some((input, subs))
                    } else {
                        window.focus(&self.focus, cx);
                        None
                    };
                    self.dialog = Some(BrowserDialog::Js {
                        id,
                        kind,
                        message,
                        prompt,
                    });
                }
                tft_browser::ipc::Event::AuthRequest {
                    id,
                    origin,
                    realm,
                    is_proxy,
                } => {
                    let user = cx.new(|cx| TextInput::new("Username", cx));
                    let pass = cx.new(|cx| TextInput::new("Password", cx));
                    let mut subs = Vec::new();
                    for input in [&user, &pass] {
                        subs.push(cx.subscribe(input, |view, _, event: &TextInputEvent, cx| {
                            match event {
                                TextInputEvent::Submit => view.accept_dialog(cx),
                                TextInputEvent::Cancel => view.cancel_dialog(cx),
                                _ => {}
                            }
                        }));
                    }
                    window.focus(&user.read(cx).focus_handle(cx), cx);
                    self.dialog = Some(BrowserDialog::Auth {
                        id,
                        origin: if is_proxy {
                            format!("proxy {origin}")
                        } else {
                            origin
                        },
                        realm,
                        user,
                        pass,
                        _subs: subs,
                    });
                }
                tft_browser::ipc::Event::PdfSaved { path, ok } => {
                    self.notice = Some(if ok {
                        format!("Saved PDF {path}")
                    } else {
                        format!("Could not save PDF {path}")
                    });
                }
                tft_browser::ipc::Event::PermissionRequest {
                    id,
                    origin,
                    permissions,
                    media,
                } => {
                    window.focus(&self.focus, cx);
                    self.dialog = Some(BrowserDialog::Permission {
                        id,
                        origin,
                        label: permission_label(permissions),
                        media,
                    });
                }
                _ => {}
            }
            cx.notify();
        }
        for (id, name, path, received, total, complete, canceled) in client.take_downloads() {
            if let Some(existing) = self.downloads.iter_mut().find(|item| item.id == id) {
                existing.name = name;
                existing.path = path;
                existing.received = received;
                existing.total = total;
                existing.complete = complete;
                existing.canceled = canceled;
            } else {
                self.downloads.push(DownloadStatus {
                    id,
                    name,
                    path,
                    received,
                    total,
                    complete,
                    canceled,
                });
            }
            cx.notify();
        }
        self.frame.set_path(client.frame_path());

        if self.state.url != "about:blank"
            && self.state.url != client.state().url
            && client.state().url == "about:blank"
        {
            self.navigation_attempts = self.navigation_attempts.wrapping_add(1);
            if self.navigation_attempts % 30 == 1 {
                self.send(HostCommand::Navigate {
                    url: self.state.url.clone(),
                });
            }
        }

        if let Some(frame) = self.frame.next(self.last_generation) {
            if let Some(buffer) = image::RgbaImage::from_raw(frame.width, frame.height, frame.data)
            {
                self.last_generation = frame.generation;
                let previous = self
                    .image
                    .replace(Arc::new(RenderImage::new(smallvec::smallvec![
                        image::Frame::new(buffer)
                    ])));
                // GPUI's sprite atlas keys pixels by image id and holds them
                // until `drop_image`; replacing the frame without dropping it
                // grows memory by one pane-sized image per CEF frame.
                if let Some(previous) = previous {
                    let _ = window.drop_image(previous);
                }
                cx.notify();
            }
        }

        self.popup_frame.set_path(client.popup_frame_path());
        self.widget_frame.set_path(client.widget_frame_path());
        if let Some(frame) = self.popup_frame.next(self.popup_generation) {
            if let Some(buffer) = image::RgbaImage::from_raw(frame.width, frame.height, frame.data)
            {
                self.popup_generation = frame.generation;
                let previous =
                    self.popup_image
                        .replace(Arc::new(RenderImage::new(smallvec::smallvec![
                            image::Frame::new(buffer)
                        ])));
                if let Some(previous) = previous {
                    let _ = window.drop_image(previous);
                }
            }
        }
        if let Some(frame) = self.widget_frame.next(self.widget_generation) {
            if let Some(buffer) = image::RgbaImage::from_raw(frame.width, frame.height, frame.data)
            {
                self.widget_generation = frame.generation;
                let previous =
                    self.widget_image
                        .replace(Arc::new(RenderImage::new(smallvec::smallvec![
                            image::Frame::new(buffer)
                        ])));
                if let Some(previous) = previous {
                    let _ = window.drop_image(previous);
                }
            }
        }
        if changed {
            cx.emit(BrowserEvent::StateChanged(self.state.clone()));
            cx.notify();
        }
    }

    fn paint_image(&self, bounds: Bounds<Pixels>, window: &mut Window) {
        if let Some(image) = self.image.clone() {
            let _ = window.paint_image(bounds, Corners::default(), image, 0, false);
        }
    }

    /// Popover size in web-local pixels. It shrinks with the pane so a narrow
    /// Browser never paints suggestions past its right edge.
    fn suggestions_size(&self) -> (f32, f32) {
        let width = self
            .bounds
            .map(|bounds| (f32::from(bounds.size.width) - 48.0).clamp(240.0, 620.0))
            .unwrap_or(620.0);
        (width, self.suggestions.len() as f32 * 30.0 + 10.0)
    }

    fn mouse_local(&self, position: gpui::Point<Pixels>) -> Option<(i32, i32)> {
        let bounds = self.bounds?;
        if !bounds.contains(&position) {
            return None;
        }
        Some((
            f32::from(position.x - bounds.origin.x) as i32,
            f32::from(position.y - bounds.origin.y) as i32,
        ))
    }

    fn input_target(&self) -> Target {
        if self.popup_visible {
            Target::Popup
        } else {
            Target::Main
        }
    }

    fn prompt_file(
        &mut self,
        id: u64,
        title: String,
        multiple: bool,
        save: bool,
        suggested: String,
        cx: &mut Context<Self>,
    ) {
        if save {
            let directory = std::env::var_os("HOME")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| std::path::PathBuf::from("."))
                .join("Downloads");
            let name = (!suggested.is_empty()).then(|| {
                std::path::Path::new(&suggested)
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or(suggested)
            });
            let picked = cx.prompt_for_new_path(&directory, name.as_deref());
            let client = self.client.clone();
            cx.spawn(async move |_this, _cx| {
                let paths = match picked.await {
                    Ok(Ok(Some(path))) => vec![path],
                    _ => Vec::new(),
                };
                if let Some(client) = client {
                    client.send(HostCommand::FileDialogResult {
                        id,
                        paths: paths
                            .into_iter()
                            .map(|path| path.to_string_lossy().into_owned())
                            .collect(),
                    });
                }
            })
            .detach();
            return;
        }
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple,
            prompt: Some(title.into()),
        });
        let client = self.client.clone();
        cx.spawn(async move |_this, _cx| {
            let paths = match picked.await {
                Ok(Ok(Some(paths))) => paths,
                _ => Vec::new(),
            };
            if let Some(client) = client {
                client.send(HostCommand::FileDialogResult {
                    id,
                    paths: paths
                        .into_iter()
                        .map(|path| path.to_string_lossy().into_owned())
                        .collect(),
                });
            }
        })
        .detach();
    }

    fn popup_rect(&self) -> Option<(f32, f32, f32, f32)> {
        let bounds = self.bounds?;
        let (bw, bh) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        let (pw, ph) = self.popup_size;
        Some((
            f32::from(bounds.origin.x) + (bw - pw) / 2.,
            f32::from(bounds.origin.y) + (bh - ph) / 2.,
            pw,
            ph,
        ))
    }

    /// Where a pointer event goes: the popup overlay while it is visible, else
    /// the page. Coordinates are local to that surface.
    fn input_route(&self, position: gpui::Point<Pixels>) -> Option<(Target, i32, i32)> {
        if self.popup_visible {
            if let Some((x, y, w, h)) = self.popup_rect() {
                let px = f32::from(position.x);
                let py = f32::from(position.y);
                if px >= x && px <= x + w && py >= y && py <= y + h {
                    return Some((Target::Popup, (px - x) as i32, (py - y) as i32));
                }
            }
        }
        self.mouse_local(position)
            .map(|(x, y)| (Target::Main, x, y))
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu.is_some() {
            self.dismiss_menu(cx);
            return;
        }
        if let MouseButton::Navigate(direction) = event.button {
            match direction {
                NavigationDirection::Back => self.go_back(cx),
                NavigationDirection::Forward => self.go_forward(cx),
            }
            return;
        }
        if self.address_focused && self.suggestions_open && !self.suggestions.is_empty() {
            if let Some((x, y)) = self.mouse_local(event.position) {
                let (panel_w, panel_h) = self.suggestions_size();
                if (36.0..=36.0 + panel_w).contains(&(x as f32))
                    && (0..=(panel_h as i32)).contains(&y)
                {
                    return;
                }
            }
        }
        // A page click moves focus to the web content; a toolbar click above
        // reaches this pane's root instead and leaves the address focused.
        window.focus(&self.focus, cx);
        self.address_focused = false;
        self.dismiss_suggestions();
        if event.button == MouseButton::Right {
            // Right-click is not a TFT action in the Browser pane: the toolbar's
            // ellipsis menu carries those actions. It is not forwarded either, so
            // a site's own context menu cannot open beside TFT's chrome.
            return;
        }
        let Some((target, x, y)) = self.input_route(event.position) else {
            return;
        };
        let right = event.button == MouseButton::Right;
        let middle = event.button == MouseButton::Middle;
        self.send(HostCommand::Focus { focused: true });
        self.send(HostCommand::Mouse {
            kind: if right {
                MouseKind::RightDown
            } else if middle {
                MouseKind::MiddleDown
            } else {
                MouseKind::Down
            },
            x,
            y,
            modifiers: modifiers_bits(&event.modifiers, false) | button_bits(event.button),
            click_count: event.click_count as u32,
            target,
        });
    }

    fn mouse_up(&mut self, event: &MouseUpEvent) {
        if event.button == MouseButton::Right {
            return;
        }
        let Some((target, x, y)) = self.input_route(event.position) else {
            return;
        };
        let right = event.button == MouseButton::Right;
        let middle = event.button == MouseButton::Middle;
        self.send(HostCommand::Mouse {
            kind: if right {
                MouseKind::RightUp
            } else if middle {
                MouseKind::MiddleUp
            } else {
                MouseKind::Up
            },
            x,
            y,
            modifiers: modifiers_bits(&event.modifiers, false) | button_bits(event.button),
            click_count: event.click_count as u32,
            target,
        });
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent) {
        let Some((target, x, y)) = self.input_route(event.position) else {
            return;
        };
        self.send(HostCommand::Mouse {
            kind: MouseKind::Move,
            x,
            y,
            modifiers: modifiers_bits(&event.modifiers, false)
                | event.pressed_button.map(button_bits).unwrap_or(0),
            click_count: 1,
            target,
        });
    }

    fn drop_files(
        &mut self,
        paths: &gpui::ExternalPaths,
        window: &Window,
        _cx: &mut Context<Self>,
    ) {
        let position = window.mouse_position();
        let Some((Target::Main, x, y)) = self.input_route(position) else {
            return;
        };
        let paths: Vec<String> = paths
            .paths()
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect();
        if paths.is_empty() {
            return;
        }
        self.send(HostCommand::DragEnter {
            x,
            y,
            paths,
            modifiers: 0,
        });
        self.send(HostCommand::Drop { x, y, modifiers: 0 });
    }

    fn wheel(&mut self, event: &ScrollWheelEvent) {
        let Some((target, x, y)) = self.input_route(event.position) else {
            return;
        };
        let (dx, dy) = match event.delta {
            ScrollDelta::Pixels(p) => (f32::from(p.x) as i32, f32::from(p.y) as i32),
            ScrollDelta::Lines(p) => ((p.x * 40.0) as i32, (p.y * 40.0) as i32),
        };
        self.send(HostCommand::Wheel {
            x,
            y,
            dx,
            dy,
            modifiers: modifiers_bits(&event.modifiers, false),
            target,
        });
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if self.dialog.is_some() {
            match keystroke.key.as_str() {
                "escape" => self.cancel_dialog(cx),
                "enter" => self.accept_dialog(cx),
                _ => {}
            }
            return;
        }
        if keystroke.key == "escape" && self.more_menu_open {
            self.more_menu_open = false;
            cx.notify();
            return;
        }
        if keystroke.key == "escape" && self.find_open {
            self.close_find(cx);
            return;
        }
        if keystroke.modifiers.platform || keystroke.modifiers.control {
            // When a GPUI text field owns the keyboard, its own editor
            // handles select-all/copy/cut/paste/undo. Do not also send the
            // shortcut to the page.
            let editing = self.address.read(cx).focus_handle(cx).is_focused(window)
                || (self.find_open && self.find.read(cx).focus_handle(cx).is_focused(window));
            if editing && matches!(keystroke.key.as_str(), "a" | "c" | "x" | "v" | "z") {
                return;
            }
            match keystroke.key.as_str() {
                "l" => {
                    self.focus_address(window, cx);
                    return;
                }
                "r" if !keystroke.modifiers.shift => {
                    self.reload(cx);
                    return;
                }
                "[" => {
                    self.go_back(cx);
                    return;
                }
                "]" => {
                    self.go_forward(cx);
                    return;
                }
                "f" => {
                    self.open_find(window, cx);
                    return;
                }
                "g" => {
                    self.run_find(!keystroke.modifiers.shift, true, cx);
                    return;
                }
                "=" | "+" => {
                    self.zoom(1, cx);
                    return;
                }
                "-" => {
                    self.zoom(-1, cx);
                    return;
                }
                "0" => {
                    self.zoom_reset(cx);
                    return;
                }
                _ => {}
            }
        }
        self.skip_text = match keystroke.key.as_str() {
            "space" => Some(" ".to_string()),
            "enter" => Some("\n".to_string()),
            _ => None,
        };
        let mut modifiers = modifiers_bits(&keystroke.modifiers, false);
        if event.is_held {
            modifiers |= 8192; // CEF EVENTFLAG_IS_REPEAT
        }
        self.send(HostCommand::Key {
            key: keystroke.key.clone(),
            platform: keystroke.modifiers.platform,
            shift: keystroke.modifiers.shift,
            control: keystroke.modifiers.control,
            modifiers,
            allow_text: self.marked.is_none(),
            target: self.input_target(),
        });
    }

    fn menu_row(
        &self,
        label: &'static str,
        action: &'static str,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        div()
            .id(SharedString::from(format!(
                "browser-menu-{}-{action}",
                self.id
            )))
            .px_3()
            .h(px(28.))
            .flex()
            .items_center()
            .text_sm()
            .cursor_pointer()
            .hover(|style| style.bg(theme.tokens.background_modifier_hover))
            .on_click(cx.listener(move |view, _, _, cx| view.menu_action(action, cx)))
            .child(SharedString::from(label))
    }

    fn context_menu(&self, menu: ContextMenu, theme: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let tokens = &theme.tokens;
        div()
            .absolute()
            .left(px(menu.x as f32))
            .top(px(menu.y as f32))
            .min_w(px(190.))
            .flex()
            .flex_col()
            .py_1()
            .rounded_md()
            .bg(tokens.background_secondary)
            .border_1()
            .border_color(tokens.background_modifier_border)
            .text_color(tokens.text_normal)
            .child(self.menu_row("Back", "back", theme, cx))
            .child(self.menu_row("Forward", "forward", theme, cx))
            .child(self.menu_row("Reload", "reload", theme, cx))
            .child(self.menu_row("Copy", "copy", theme, cx))
            .child(self.menu_row("Select All", "select-all", theme, cx))
            .when(!menu.link_url.is_empty(), |menu_div| {
                menu_div.child(self.menu_row(
                    "Open Link in Default Browser",
                    "open-link",
                    theme,
                    cx,
                ))
            })
    }

    fn toolbar_button(
        &self,
        id: &'static str,
        name: &'static str,
        theme: &Theme,
        disabled: bool,
    ) -> gpui::Stateful<gpui::Div> {
        let button = tft_shared_ui::component::controls::icon_button_with_id(
            SharedString::from(format!("browser-{}-{}", self.id, id)),
            SharedString::from(format!("browser-{}-{}", self.id, id)),
            name,
            theme,
        );
        if disabled {
            button.opacity(0.35)
        } else {
            button
        }
    }
}

impl EntityInputHandler for BrowserView {
    fn text_for_range(
        &mut self,
        _range: StdRange<usize>,
        _adjusted: &mut Option<StdRange<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        None
    }

    fn selected_text_range(
        &mut self,
        _ignore_focus: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: 0..0,
            reversed: false,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<StdRange<usize>> {
        self.marked.clone()
    }

    fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        self.marked = None;
        self.send(HostCommand::Ime {
            kind: ImeKind::Finish,
            text: String::new(),
            selection: None,
            target: self.input_target(),
        });
    }

    fn replace_text_in_range(
        &mut self,
        _range: Option<StdRange<usize>>,
        text: &str,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        self.marked = None;
        if let Some(skip) = self.skip_text.take() {
            if skip == text {
                return;
            }
        }
        self.send(HostCommand::Ime {
            kind: ImeKind::Commit,
            text: text.to_string(),
            selection: None,
            target: self.input_target(),
        });
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _range: Option<StdRange<usize>>,
        text: &str,
        selection: Option<StdRange<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        let len = text.encode_utf16().count();
        self.marked = Some(0..len);
        self.skip_text = None;
        self.send(HostCommand::Ime {
            kind: ImeKind::Composition,
            text: text.to_string(),
            selection: selection.map(|selection| (selection.start, selection.end)),
            target: self.input_target(),
        });
    }

    fn bounds_for_range(
        &mut self,
        _range: StdRange<usize>,
        element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(Bounds {
            origin: element_bounds.origin,
            size: size(px(2.), px(20.)),
        })
    }

    fn character_index_for_point(
        &mut self,
        _point: gpui::Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

impl Render for BrowserView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.poll_host(window, cx);
        if self.refocus_web {
            self.refocus_web = false;
            window.focus(&self.focus, cx);
        }
        if self.focus_subscriptions.is_empty() {
            let handle = self.address.read(cx).focus_handle(cx);
            self.focus_subscriptions
                .push(cx.on_focus(&handle, window, |view, _, cx| {
                    view.address_focused = true;
                    view.update_suggestions(cx);
                }));
            self.focus_subscriptions
                .push(cx.on_blur(&handle, window, |view, _, cx| {
                    view.address_focused = false;
                    view.suggestions.clear();
                    view.suggestion_ix = None;
                    cx.notify();
                }));
        }
        let theme = cx.global::<Theme>().clone();
        if self.dark != Some(theme.dark) {
            self.dark = Some(theme.dark);
            self.send(HostCommand::Theme { dark: theme.dark });
        }
        let tokens = &theme.tokens;
        let address = self.address.clone();
        let error = self.state.error.clone();
        let focus = self.focus.clone();
        let cursor = match self.cursor {
            Some(CursorKind::Hand) => CursorStyle::PointingHand,
            Some(CursorKind::Text) => CursorStyle::IBeam,
            Some(CursorKind::Crosshair) => CursorStyle::Crosshair,
            None => CursorStyle::Arrow,
        };
        let find_query = self.find.read(cx).text().trim().to_owned();
        let find_count = if find_query.is_empty() {
            String::new()
        } else if self.find_count > 0 {
            format!("{}/{}", self.find_active.max(1), self.find_count)
        } else {
            "0/0".to_string()
        };
        let entity = cx.entity();
        let toolbar = div()
            // Same row geometry as a note's document header (no Browser header
            // is drawn, so this toolbar is the row that must line up with it).
            .h(px(tft_shared_ui::foundation::theme::HEADER_HEIGHT))
            .min_w_0()
            .flex()
            .items_center()
            .gap_1()
            .px_2()
            .bg(tokens.background_primary)
            .border_b_1()
            .border_color(tokens.background_modifier_border)
            .child(
                self.toolbar_button("back", "arrow-left", &theme, !self.state.can_go_back)
                    .on_click(cx.listener(|view, _, _, cx| view.go_back(cx))),
            )
            .child(
                self.toolbar_button("forward", "arrow-right", &theme, !self.state.can_go_forward)
                    .on_click(cx.listener(|view, _, _, cx| view.go_forward(cx))),
            )
            .child(
                self.toolbar_button(
                    "reload",
                    if self.state.loading {
                        "x"
                    } else {
                        "refresh-cw"
                    },
                    &theme,
                    false,
                )
                .on_click(cx.listener(|view, _, _, cx| {
                    if view.state.loading {
                        view.send(HostCommand::Stop);
                    } else {
                        view.reload(cx);
                    }
                })),
            )
            .child(
                div()
                    .w(px(18.))
                    .flex()
                    .justify_center()
                    .child(tft_shared_ui::foundation::assets::icon(
                        security_icon(&self.state.url),
                        14.,
                        if self.state.url.starts_with("http://") {
                            tokens.interactive_accent
                        } else {
                            tokens.text_muted
                        },
                    )),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(address),
            )
            .child(
                self.toolbar_button("more", "ellipsis-vertical", &theme, false)
                    .when(self.more_menu_open, |button| {
                        button.bg(tokens.background_modifier_hover)
                    })
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.more_menu_open = !view.more_menu_open;
                        cx.notify();
                    })),
            );
        let find_popover = self.find_open.then(|| {
            tft_shared_ui::component::controls::find_panel(("browser-find", self.id), &theme)
                .top(px(46.))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_1()
                        .child(div().w(px(220.)).child(self.find.clone()))
                        .child(
                            div()
                                .min_w(px(54.))
                                .text_xs()
                                .text_color(tokens.text_muted)
                                .child(SharedString::from(find_count)),
                        )
                        .child(
                            self.toolbar_button("find-prev", "arrow-up", &theme, false)
                                .on_click(
                                    cx.listener(|view, _, _, cx| view.run_find(false, true, cx)),
                                ),
                        )
                        .child(
                            self.toolbar_button("find-next", "arrow-down", &theme, false)
                                .on_click(
                                    cx.listener(|view, _, _, cx| view.run_find(true, true, cx)),
                                ),
                        )
                        .child(
                            self.toolbar_button("find-close", "x", &theme, false)
                                .on_click(cx.listener(|view, _, _, cx| view.close_find(cx))),
                        ),
                )
        });
        let suggestions_visible =
            self.address_focused && self.suggestions_open && !self.suggestions.is_empty();
        let (suggestion_width, _) = self.suggestions_size();
        let suggestion_rows = if !suggestions_visible {
            None
        } else {
            let browser_id = self.id;
            let selected = self.suggestion_ix;
            Some(
                self.suggestions
                    .iter()
                    .enumerate()
                    .map(|(ix, url)| {
                        let url = url.clone();
                        div()
                            .id(SharedString::from(format!(
                                "browser-suggestion-{browser_id}-{ix}"
                            )))
                            .px_3()
                            .h(px(30.))
                            .flex()
                            .items_center()
                            .overflow_hidden()
                            .text_sm()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .cursor_pointer()
                            .when(selected == Some(ix), |row| {
                                row.bg(tokens.background_modifier_hover)
                            })
                            .hover(|style| style.bg(tokens.background_modifier_hover))
                            .on_click(cx.listener({
                                let click_url = url.clone();
                                move |view, _, _, cx| view.choose_suggestion(click_url.clone(), cx)
                            }))
                            .child(
                                div()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .child(SharedString::from(url)),
                            )
                    })
                    .collect::<Vec<_>>(),
            )
        };
        let dialog_panel = self.dialog.as_ref().map(|dialog| {
            let (title, body, input, accept_label, cancel_label) = match dialog {
                BrowserDialog::Js {
                    kind,
                    message,
                    prompt,
                    ..
                } => {
                    let title = match kind.as_str() {
                        "alert" => "Alert",
                        "confirm" => "Confirm",
                        "prompt" => "Prompt",
                        "beforeunload" => "Leave site?",
                        _ => "Dialog",
                    };
                    (
                        title.to_string(),
                        message.clone(),
                        prompt.as_ref().map(|(input, _)| vec![input.clone()]),
                        if kind == "beforeunload" {
                            "Leave"
                        } else {
                            "OK"
                        },
                        "Cancel",
                    )
                }
                BrowserDialog::Auth {
                    origin,
                    realm,
                    user,
                    pass,
                    ..
                } => (
                    "Sign in".to_string(),
                    format!("{origin}\n{realm}"),
                    Some(vec![user.clone(), pass.clone()]),
                    "Sign in",
                    "Cancel",
                ),
                BrowserDialog::Permission { origin, label, .. } => (
                    "Allow permission?".to_string(),
                    format!("{label}\n{origin}"),
                    None,
                    "Allow",
                    "Deny",
                ),
            };
            let mut panel = div()
                .w(px(420.))
                .p_4()
                .flex()
                .flex_col()
                .gap_2()
                .rounded_lg()
                .bg(tokens.background_secondary)
                .border_1()
                .border_color(tokens.background_modifier_border)
                .text_color(tokens.text_normal)
                .child(div().text_lg().child(SharedString::from(title)))
                .child(
                    div()
                        .text_sm()
                        .text_color(tokens.text_muted)
                        .child(SharedString::from(body)),
                );
            if let Some(inputs) = input {
                for field in inputs {
                    panel = panel.child(div().child(field));
                }
            }
            panel.child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .mt_2()
                    .child(
                        div()
                            .id(SharedString::from(format!("dialog-cancel-{}", self.id)))
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .cursor_pointer()
                            .hover(|style| style.bg(tokens.background_modifier_hover))
                            .on_click(cx.listener(|view, _, _, cx| view.cancel_dialog(cx)))
                            .child(SharedString::from(cancel_label)),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("dialog-accept-{}", self.id)))
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .bg(tokens.interactive_accent)
                            .text_color(tokens.text_on_accent)
                            .cursor_pointer()
                            .on_click(cx.listener(|view, _, _, cx| view.accept_dialog(cx)))
                            .child(SharedString::from(accept_label)),
                    ),
            )
        });
        let more_menu = self.more_menu_open.then(|| {
            let (x, y) = self.more_menu_position();
            div()
                .id(SharedString::from(format!("browser-more-menu-{}", self.id)))
                .absolute()
                .left(px(x as f32))
                .top(px(y as f32))
                .min_w(px(MORE_MENU_WIDTH))
                .flex()
                .flex_col()
                .py_1()
                .rounded_md()
                .bg(tokens.background_secondary)
                .border_1()
                .border_color(tokens.background_modifier_border)
                .text_color(tokens.text_normal)
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(self.menu_row("Back", "back", &theme, cx))
                .child(self.menu_row("Forward", "forward", &theme, cx))
                .child(self.menu_row("Reload", "reload", &theme, cx))
                .child(self.menu_row("Copy", "copy", &theme, cx))
                .child(self.menu_row("Select All", "select-all", &theme, cx))
        });
        let web = div()
            .id(SharedString::from(format!("browser-web-{}", self.id)))
            .flex_1()
            .min_w_0()
            .min_h_0()
            .relative()
            .cursor(cursor)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, event: &MouseDownEvent, window, cx| {
                    view.mouse_down(event, window, cx)
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|view, event: &MouseDownEvent, window, cx| {
                    view.mouse_down(event, window, cx)
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|view, event: &MouseUpEvent, _, _| view.mouse_up(event)),
            )
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(|view, event: &MouseUpEvent, _, _| view.mouse_up(event)),
            )
            .on_mouse_move(cx.listener(|view, event: &MouseMoveEvent, _, _| view.mouse_move(event)))
            .on_scroll_wheel(cx.listener(|view, event: &ScrollWheelEvent, _, _| view.wheel(event)))
            .on_drop(
                cx.listener(|view, paths: &gpui::ExternalPaths, window, cx| {
                    view.drop_files(paths, window, cx)
                }),
            )
            .child(
                div().absolute().inset_0().overflow_hidden().child(
                    canvas(
                        {
                            let entity = entity.clone();
                            move |bounds, window, cx| {
                                entity.update(cx, |view, _cx| {
                                    let size_now = (
                                        f32::from(bounds.size.width),
                                        f32::from(bounds.size.height),
                                    );
                                    view.bounds = Some(bounds);
                                    let scale = window.scale_factor();
                                    if size_now != view.last_size || scale != view.scale {
                                        view.last_size = size_now;
                                        view.scale = scale;
                                        view.send(HostCommand::Resize {
                                            width: size_now.0,
                                            height: size_now.1,
                                            scale,
                                        });
                                    }
                                });
                                bounds
                            }
                        },
                        move |_, bounds, window, cx| {
                            window.handle_input(
                                &focus,
                                ElementInputHandler::new(bounds, entity.clone()),
                                cx,
                            );
                            entity.update(cx, |view, _| view.paint_image(bounds, window));
                        },
                    )
                    .size_full(),
                ),
            )
            .when_some(error, |web, error| {
                web.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(tokens.background_primary)
                        .text_color(tokens.text_muted)
                        .text_size(px(12.))
                        .child(SharedString::from(error)),
                )
            })
            .when_some(suggestion_rows, |web, rows| {
                web.child(
                    div()
                        .absolute()
                        .top_0()
                        .left(px(36.))
                        .w(px(suggestion_width))
                        .flex()
                        .flex_col()
                        .py_1()
                        .rounded_md()
                        .bg(tokens.background_secondary)
                        .border_1()
                        .border_color(tokens.background_modifier_border)
                        .text_color(tokens.text_normal)
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .children(rows),
                )
            })
            .when(self.widget_visible, |web| {
                web.when_some(self.widget_image.clone(), |web, image| {
                    let (x, y, w, h) = self.widget_bounds;
                    web.child(
                        div().absolute().left(px(x as f32)).top(px(y as f32)).child(
                            img(image)
                                .w(px(w as f32))
                                .h(px(h as f32))
                                .object_fit(ObjectFit::Fill),
                        ),
                    )
                })
            })
            .when(self.popup_visible, |web| {
                web.when_some(self.popup_image.clone(), |web, image| {
                    let (w, h) = self.popup_size;
                    web.child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(img(image).w(px(w)).h(px(h)).object_fit(ObjectFit::Fill)),
                    )
                })
            })
            .when_some(self.downloads.last().cloned(), |web, download| {
                let label = if download.canceled {
                    format!("Download canceled: {}", download.name)
                } else if download.complete {
                    format!(
                        "Saved {}",
                        if download.path.is_empty() {
                            download.name.clone()
                        } else {
                            download.path.clone()
                        }
                    )
                } else if download.total > 0 {
                    format!(
                        "Downloading {}… {}%",
                        download.name,
                        download.received.saturating_mul(100) / download.total
                    )
                } else {
                    format!("Downloading {}…", download.name)
                };
                web.child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .h(px(30.))
                        .flex()
                        .items_center()
                        .gap_2()
                        .px_3()
                        .bg(tokens.background_secondary)
                        .border_t_1()
                        .border_color(tokens.background_modifier_border)
                        .text_sm()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(SharedString::from(label)),
                        )
                        .when(!download.complete && !download.canceled, |bar| {
                            bar.child(
                                self.toolbar_button("download-cancel", "x", &theme, false)
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        view.send(HostCommand::CancelDownload { id: download.id });
                                        cx.notify();
                                    })),
                            )
                        })
                        .when(download.complete || download.canceled, |bar| {
                            bar.child(
                                self.toolbar_button("download-close", "x", &theme, false)
                                    .on_click(cx.listener(|view, _, _, cx| {
                                        view.downloads.clear();
                                        cx.notify();
                                    })),
                            )
                        }),
                )
            })
            .when_some(self.notice.clone(), |web, notice| {
                web.child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .h(px(28.))
                        .flex()
                        .items_center()
                        .px_3()
                        .bg(tokens.background_secondary)
                        .border_t_1()
                        .border_color(tokens.background_modifier_border)
                        .text_sm()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(SharedString::from(notice)),
                        )
                        .child(
                            self.toolbar_button("notice-close", "x", &theme, false)
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.notice = None;
                                    cx.notify();
                                })),
                        ),
                )
            })
            .when_some(self.menu.clone(), |web, menu| {
                web.child(self.context_menu(menu, &theme, cx))
            })
            .when_some(more_menu, |web, menu| {
                // A click anywhere on the page closes the menu instead of
                // reaching the web content; the menu itself paints above this.
                web.child(div().absolute().inset_0().on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|view, _, _, cx| {
                        view.more_menu_open = false;
                        cx.stop_propagation();
                        cx.notify();
                    }),
                ))
                .child(menu)
            });
        let web = web.when_some(dialog_panel, |web, panel| {
            web.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(gpui::hsla(0., 0., 0., 0.45))
                    .on_mouse_down(MouseButton::Left, |_, _, _| {})
                    .child(panel),
            )
        });
        let root = div()
            .size_full()
            .min_w_0()
            .relative()
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .key_context("Browser")
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                view.key_down(event, window, cx)
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, _, _, cx| {
                    if view.dismiss_suggestions() {
                        cx.notify();
                    }
                }),
            )
            .bg(tokens.background_primary)
            .text_color(tokens.text_normal)
            .child(toolbar);
        let root = root.when(
            self.state.loading && self.progress > 0.0 && self.progress < 1.0,
            |root| {
                root.child(
                    div()
                        .h(px(2.))
                        .w_full()
                        .bg(tokens.background_modifier_hover)
                        .child(
                            div()
                                .h_full()
                                .w(gpui::relative(self.progress.clamp(0.0, 1.0) as f32))
                                .bg(tokens.interactive_accent),
                        ),
                )
            },
        );
        root.child(web).children(find_popover)
    }
}

#[cfg(test)]
mod tests {
    use super::security_icon;

    #[test]
    fn security_icons_use_bundled_svgs() {
        assert_eq!(security_icon("https://example.com/"), "lock");
        assert_eq!(security_icon("http://example.com/"), "triangle-alert");
        assert_eq!(security_icon("about:blank"), "globe-2");
    }
}
