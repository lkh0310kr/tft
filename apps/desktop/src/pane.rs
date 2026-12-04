//! The host-side contract for a tool pane.
//!
//! A pane names itself and its lifetime; the workspace renders and focuses it
//! through the registry instead of holding a branch for each concrete view.

use gpui::{
    AnyElement, AnyView, App, Bounds, Entity, FocusHandle, Focusable, IntoElement, Modifiers,
    Pixels, Point, Render, Window,
};
use serde_json::Value;
use std::collections::HashMap;

/// A pointer over a pane's target, for the page preview.
pub struct PaneHover {
    pub path: String,
    pub anchor: Bounds<Pixels>,
    pub modifiers: Modifiers,
}

/// What a pane tells the shell, independent of the pane's implementation.
pub enum PaneEvent {
    OpenPath {
        path: String,
        offset: Option<usize>,
    },
    Hover(Option<PaneHover>),
    ContextMenu {
        path: String,
        file_row: bool,
        position: Point<Pixels>,
    },
    /// "Copy search results": path and displayed name, in result order.
    CopyResults(Vec<(String, String)>),
    Dismiss,
    /// The pane's serializable state changed.
    StateChanged,
    /// The pane's document changed and its host should save it.
    Edited,
}

pub use tft_app::PaneKind;

/// How many instances a pane has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneScope {
    /// One view shared by every tab, painted in one group at a time.
    Singleton,
    /// One view per tab.
    PerTab,
}

/// The part of a pane the workspace needs before it can render or focus it.
pub trait PaneController: Render + Focusable + 'static {
    fn kind(&self) -> PaneKind;
    fn scope(&self) -> PaneScope;
    /// The control socket's view of the pane, with its list cap.
    fn describe(&self, _cx: &App, _limit: usize) -> Value {
        Value::Null
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum PaneKey {
    Singleton(PaneKind),
    Tab(PaneKind, u64),
}

impl PaneKey {
    fn kind(self) -> PaneKind {
        match self {
            PaneKey::Singleton(kind) | PaneKey::Tab(kind, _) => kind,
        }
    }
}

type Describe = Box<dyn Fn(&App, usize) -> Value>;

struct PaneEntry {
    view: AnyView,
    focus: FocusHandle,
    describe: Describe,
}

/// The panes the workspace can paint without naming their concrete view.
#[derive(Default)]
pub struct PaneRegistry {
    entries: HashMap<PaneKey, PaneEntry>,
    registrations: HashMap<PaneKind, PaneScope>,
}

impl PaneRegistry {
    /// Declares a pane kind before an instance exists.
    pub fn register(&mut self, kind: PaneKind, scope: PaneScope) {
        self.registrations.insert(kind, scope);
    }

    /// Registers a singleton pane. Per-tab panes use [`Self::insert_tab`].
    pub fn insert<T: PaneController>(&mut self, entity: &Entity<T>, cx: &App) {
        let kind = entity.read(cx).kind();
        let scope = entity.read(cx).scope();
        if scope != PaneScope::Singleton
            || self
                .registrations
                .get(&kind)
                .is_some_and(|registered| *registered != scope)
        {
            return;
        }
        let key = PaneKey::Singleton(kind);
        self.entries.insert(key, Self::entry(entity, cx));
    }

    /// Registers one tab's pane view under the tab's stable instance id.
    pub fn insert_tab<T: PaneController>(&mut self, id: u64, entity: &Entity<T>, cx: &App) {
        let kind = entity.read(cx).kind();
        let scope = entity.read(cx).scope();
        if scope != PaneScope::PerTab
            || self
                .registrations
                .get(&kind)
                .is_some_and(|registered| *registered != scope)
        {
            return;
        }
        let key = PaneKey::Tab(kind, id);
        self.entries.insert(key, Self::entry(entity, cx));
    }

    fn entry<T: PaneController>(entity: &Entity<T>, cx: &App) -> PaneEntry {
        let described = entity.clone();
        PaneEntry {
            view: entity.clone().into(),
            focus: entity.read(cx).focus_handle(cx),
            describe: Box::new(move |cx, limit| described.read(cx).describe(cx, limit)),
        }
    }

    pub fn remove_tab(&mut self, kind: PaneKind, id: u64) {
        self.entries.remove(&PaneKey::Tab(kind, id));
    }

    /// Drops every tab instance of `kind`, as a vault switch does.
    pub fn clear_tabs(&mut self, kind: PaneKind) {
        self.entries
            .retain(|key, _| key.kind() != kind || matches!(key, PaneKey::Singleton(_)));
    }

    /// The concrete view behind a singleton, for its lifecycle calls.
    pub fn entity<T: 'static>(&self, kind: PaneKind) -> Option<Entity<T>> {
        self.entries
            .get(&PaneKey::Singleton(kind))?
            .view
            .clone()
            .downcast::<T>()
            .ok()
    }

    pub fn render(&self, kind: PaneKind) -> Option<AnyElement> {
        self.render_key(PaneKey::Singleton(kind))
    }

    pub fn render_tab(&self, kind: PaneKind, id: u64) -> Option<AnyElement> {
        self.render_key(PaneKey::Tab(kind, id))
    }

    fn render_key(&self, key: PaneKey) -> Option<AnyElement> {
        self.entries
            .get(&key)
            .map(|entry| entry.view.clone().into_any_element())
    }

    pub fn focus(&self, kind: PaneKind) -> Option<FocusHandle> {
        self.focus_key(PaneKey::Singleton(kind))
    }

    pub fn focus_tab(&self, kind: PaneKind, id: u64) -> Option<FocusHandle> {
        self.focus_key(PaneKey::Tab(kind, id))
    }

    fn focus_key(&self, key: PaneKey) -> Option<FocusHandle> {
        self.entries.get(&key).map(|entry| entry.focus.clone())
    }

    /// A pane whose focus handle changes with its content updates it here.
    pub fn set_focus(&mut self, kind: PaneKind, focus: FocusHandle) {
        self.set_key_focus(PaneKey::Singleton(kind), focus);
    }

    fn set_key_focus(&mut self, key: PaneKey, focus: FocusHandle) {
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.focus = focus;
        }
    }

    pub fn describe(&self, kind: PaneKind, cx: &App, limit: usize) -> Option<Value> {
        self.entries
            .get(&PaneKey::Singleton(kind))
            .map(|entry| (entry.describe)(cx, limit))
    }

    /// Whether any tab instance of `kind` holds the keyboard.
    pub fn any_tab_focus(&self, kind: PaneKind, window: &Window) -> bool {
        self.entries.iter().any(|(key, entry)| {
            key.kind() == kind && matches!(key, PaneKey::Tab(..)) && entry.focus.is_focused(window)
        })
    }
}
