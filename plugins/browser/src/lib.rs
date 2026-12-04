//! The Browser feature plugin: one Chromium surface, its workspace tabs and
//! the commands that drive it.

use gpui::{
    div, prelude::*, App, AppContext, Context, Entity, EventEmitter, FocusHandle, Focusable,
    IntoElement, Render, Subscription, Window,
};
use serde_json::Value;
use tft_app::Tab;
use tft_browser_cef::{BrowserEvent, BrowserView};
use tft_plugin_api::{
    CommandContribution, CommandRun, PaneContribution, PaneEvent, PaneFactory, PaneFactoryContext,
    PaneHost, PaneInstance, PaneKind, PaneLeaf, PaneRequest, PaneScope, PaneSpec, Plugin,
    PluginManifest, ShellHost,
};

/// The URL a browser tab should show.
fn browser_url(tab: &Tab) -> String {
    tab.view_state
        .as_ref()
        .and_then(|state| state.get("url"))
        .and_then(Value::as_str)
        .filter(|url| !url.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| "about:blank".to_string())
}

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
        let subscription = cx.subscribe(&view, move |_, _, event: &BrowserEvent, cx| match event {
            BrowserEvent::StateChanged(state) => cx.emit(PaneEvent::TabState {
                tab: workspace_tab,
                url: state.url.clone(),
                title: state.title.clone(),
            }),
            BrowserEvent::OpenTab { url, foreground } => cx.emit(PaneEvent::OpenUrl {
                url: url.clone(),
                foreground: *foreground,
            }),
            BrowserEvent::OpenExternal { url } => cx.emit(PaneEvent::OpenExternal(url.clone())),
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
                let theme = cx.global::<tft_app::theme::Theme>();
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

    fn describe(&self, cx: &App, _limit: usize) -> Value {
        self.pane
            .read(cx)
            .view
            .clone()
            .as_ref()
            .map_or(Value::Null, |view| view_state_json(view, cx))
    }

    fn refresh(&mut self, _host: &PaneHost<'_>, _cx: &mut App) {}

    fn sync_tab(&mut self, tab: Option<&Tab>, _host: &PaneHost<'_>, cx: &mut App) {
        let Some(tab) = tab.filter(|tab| tab.mode == PaneKind::BROWSER) else {
            self.pane.update(cx, |pane, cx| pane.hide(cx));
            return;
        };
        let url = browser_url(tab);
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

fn view_state_json(view: &Entity<BrowserView>, cx: &App) -> Value {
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
fn create_pane(cx: &mut App, _context: &PaneFactoryContext) -> Option<Box<dyn PaneInstance>> {
    let pane = cx.new(BrowserPane::new);
    Some(Box::new(BrowserPaneInstance::new(pane, cx)))
}
fn open_browser(host: &mut dyn ShellHost) {
    host.open_pane(PaneKind::BROWSER);
}

fn toggle_browser(host: &mut dyn ShellHost) {
    host.toggle_pane(PaneKind::BROWSER);
}

fn close_browser(host: &mut dyn ShellHost) {
    host.close_pane(PaneKind::BROWSER);
}

#[cfg(target_os = "macos")]
pub const PLUGIN: Plugin<PaneFactory> = Plugin {
    id: "browser",
    manifest: PluginManifest {
        panes: &[PaneContribution {
            kind: PaneKind::BROWSER,
            spec: PaneSpec::new(PaneScope::Singleton)
                .leaf(PaneLeaf::Browser)
                .missing("The browser is starting"),
            factory: Some(create_pane),
        }],
        commands: &[
            CommandContribution {
                id: "browser:open",
                run: CommandRun::Shell(open_browser),
            },
            CommandContribution {
                id: "browser:new",
                run: CommandRun::Shell(open_browser),
            },
            CommandContribution {
                id: "browser:toggle",
                run: CommandRun::Shell(toggle_browser),
            },
            CommandContribution {
                id: "browser:close",
                run: CommandRun::Shell(close_browser),
            },
            CommandContribution {
                id: "browser:back",
                run: CommandRun::Pane(PaneKind::BROWSER),
            },
            CommandContribution {
                id: "browser:forward",
                run: CommandRun::Pane(PaneKind::BROWSER),
            },
            CommandContribution {
                id: "browser:reload",
                run: CommandRun::Pane(PaneKind::BROWSER),
            },
            CommandContribution {
                id: "browser:focus-address",
                run: CommandRun::Pane(PaneKind::BROWSER),
            },
            CommandContribution {
                id: "browser:find",
                run: CommandRun::Pane(PaneKind::BROWSER),
            },
            CommandContribution {
                id: "browser:find-next",
                run: CommandRun::Pane(PaneKind::BROWSER),
            },
            CommandContribution {
                id: "browser:find-previous",
                run: CommandRun::Pane(PaneKind::BROWSER),
            },
            CommandContribution {
                id: "browser:zoom-in",
                run: CommandRun::Pane(PaneKind::BROWSER),
            },
            CommandContribution {
                id: "browser:zoom-out",
                run: CommandRun::Pane(PaneKind::BROWSER),
            },
            CommandContribution {
                id: "browser:zoom-reset",
                run: CommandRun::Pane(PaneKind::BROWSER),
            },
            CommandContribution {
                id: "browser:devtools",
                run: CommandRun::Pane(PaneKind::BROWSER),
            },
            CommandContribution {
                id: "browser:print",
                run: CommandRun::Pane(PaneKind::BROWSER),
            },
            CommandContribution {
                id: "browser:save-pdf",
                run: CommandRun::Pane(PaneKind::BROWSER),
            },
            CommandContribution {
                id: "browser:open-external",
                run: CommandRun::Pane(PaneKind::BROWSER),
            },
        ],
        bind_keys: None,
    },
};

#[cfg(not(target_os = "macos"))]
pub const PLUGIN: Plugin<PaneFactory> = Plugin {
    id: "browser",
    manifest: PluginManifest {
        panes: &[PaneContribution {
            kind: PaneKind::BROWSER,
            spec: PaneSpec::new(PaneScope::Singleton)
                .leaf(PaneLeaf::Browser)
                .missing("The browser is starting"),
            factory: None,
        }],
        commands: &[
            CommandContribution {
                id: "browser:open",
                run: CommandRun::Shell(open_browser),
            },
            CommandContribution {
                id: "browser:new",
                run: CommandRun::Shell(open_browser),
            },
            CommandContribution {
                id: "browser:toggle",
                run: CommandRun::Shell(toggle_browser),
            },
            CommandContribution {
                id: "browser:close",
                run: CommandRun::Shell(close_browser),
            },
        ],
        bind_keys: None,
    },
};
