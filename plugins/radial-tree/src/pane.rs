use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

use super::RadialTreeCapability;
use gpui::{
    div, prelude::*, App, AppContext, Context, Entity, EventEmitter, FocusHandle, Focusable,
    Render, Subscription, Window,
};
use radial_tree_explorer::{RadialTree, RadialTreeEvent, TreeViewOptions};
use tft_plugin_api::{OpenPathMode, PaneDocument, PaneEvent, PaneHost, PaneInstance, PaneKind};
use tft_shared_ui::foundation::theme::Theme;

static FONTS_REGISTERED: OnceLock<()> = OnceLock::new();

/// The radial tree view itself. The tree is built on the first paint, when the
/// host has a window to measure text with.
pub struct RadialTreePane {
    tree: Option<Entity<RadialTree>>,
    _subscription: Option<Subscription>,
    paths: Vec<Option<String>>,
    focus: FocusHandle,
    vault: Option<Arc<dyn RadialTreeCapability>>,
    path: Option<String>,
    text: String,
    building: bool,
}

impl RadialTreePane {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            tree: None,
            _subscription: None,
            paths: Vec::new(),
            focus: cx.focus_handle(),
            vault: None,
            path: None,
            text: String::new(),
            building: false,
        }
    }

    pub fn path(&self) -> Option<&str> {
        self.path.as_deref()
    }

    pub fn open_document(&mut self, path: String, text: &str, cx: &mut Context<Self>) {
        self.path = Some(path);
        self.text = text.to_string();
        cx.notify();
    }

    fn build(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.building = false;
        let Some(vault) = self.vault.clone() else {
            return;
        };
        FONTS_REGISTERED.get_or_init(|| {
            radial_tree_explorer::register_fonts(window.text_system());
        });
        let snapshot = vault.snapshot();
        let (data, paths) = tft_plugin_api::tft_file_tree::radial_tree_data(
            &snapshot.name,
            &snapshot.folders,
            &snapshot.files,
        );
        let tree = cx
            .new(|_| RadialTree::new(data, window, self.focus.clone(), TreeViewOptions::default()));
        let subscription = cx.subscribe(&tree, |this, _, event: &RadialTreeEvent, cx| {
            if let Some(Some(path)) = this.paths.get(event.0).cloned() {
                cx.emit(PaneEvent::OpenPath {
                    path,
                    offset: None,
                    mode: OpenPathMode::CurrentTab,
                });
            }
        });
        self.paths = paths;
        self.tree = Some(tree);
        self._subscription = Some(subscription);
        cx.notify();
    }

    fn invalidate(&mut self, cx: &mut Context<Self>) {
        self.tree = None;
        self._subscription = None;
        self.paths.clear();
        self.building = false;
        cx.notify();
    }

    fn describe(&self) -> serde_json::Value {
        serde_json::json!({
            "path": self.path,
            "tree": self.tree.is_some(),
        })
    }
}

impl EventEmitter<PaneEvent> for RadialTreePane {}

impl Focusable for RadialTreePane {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for RadialTreePane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.tree.is_none() && !self.building && self.vault.is_some() {
            self.building = true;
            cx.defer_in(window, |this, window, cx| this.build(window, cx));
        }
        match self.tree.clone() {
            Some(tree) => tree.into_any_element(),
            None => {
                let theme = cx.global::<Theme>();
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(theme.tokens.text_muted)
                    .child("The radial tree is loading")
                    .into_any_element()
            }
        }
    }
}

pub struct RadialTreePaneInstance {
    pane: Entity<RadialTreePane>,
    events: Rc<RefCell<Vec<PaneEvent>>>,
    _subscription: Subscription,
}

impl RadialTreePaneInstance {
    pub fn new(pane: Entity<RadialTreePane>, cx: &mut App) -> Self {
        let events = Rc::new(RefCell::new(Vec::new()));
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

impl PaneInstance for RadialTreePaneInstance {
    fn kind(&self) -> PaneKind {
        PaneKind::RADIAL_TREE
    }

    fn view(&self) -> gpui::AnyView {
        self.pane.clone().into()
    }

    fn focus(&self, cx: &App) -> FocusHandle {
        self.pane.read(cx).focus_handle(cx)
    }

    fn describe(&self, cx: &App, _limit: usize) -> serde_json::Value {
        self.pane.read(cx).describe()
    }

    fn refresh(&mut self, host: &PaneHost<'_>, cx: &mut App) {
        let Some(vault) = host
            .capability::<dyn RadialTreeCapability>()
            .map(|capability| capability.0.clone())
        else {
            return;
        };
        let changed = self
            .pane
            .read(cx)
            .vault
            .as_ref()
            .is_none_or(|old| !Arc::ptr_eq(old, &vault));
        self.pane.update(cx, |pane, cx| {
            pane.vault = Some(vault.clone());
            if changed {
                pane.invalidate(cx);
            }
        });
    }

    fn invalidate_document(&mut self, _path: &str, cx: &mut App) {
        self.pane.update(cx, |pane, cx| pane.invalidate(cx));
    }

    fn rename_document(&mut self, from: &str, to: &str, cx: &mut App) {
        self.pane.update(cx, |pane, _| {
            if pane.path.as_deref() == Some(from) {
                pane.path = Some(to.to_string());
            }
        });
    }

    fn take_events(&mut self, _cx: &mut App) -> Vec<PaneEvent> {
        std::mem::take(&mut *self.events.borrow_mut())
    }

    fn document(&mut self) -> Option<&mut dyn PaneDocument> {
        Some(self)
    }
}

impl PaneDocument for RadialTreePaneInstance {
    fn path(&self, cx: &App) -> Option<String> {
        self.pane.read(cx).path().map(str::to_string)
    }

    fn unchanged(&self, cx: &App, on_disk: &str) -> bool {
        self.pane.read(cx).text == on_disk
    }

    fn reload_document(&mut self, text: &str, cx: &mut App) {
        self.pane.update(cx, |pane, _| pane.text = text.to_string());
    }

    fn rename_document(&mut self, from: &str, to: &str, cx: &mut App) {
        self.pane.update(cx, |pane, _| {
            if pane.path.as_deref() == Some(from) {
                pane.path = Some(to.to_string());
            }
        });
    }

    fn open_document(&mut self, path: String, text: &str, cx: &mut App) {
        self.pane
            .update(cx, |pane, cx| pane.open_document(path, text, cx));
    }
}
