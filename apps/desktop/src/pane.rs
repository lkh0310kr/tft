//! The host-side contract for a tool pane.
//!
//! A pane names itself and its lifetime; the workspace renders and focuses it
//! through the registry instead of holding a branch for each concrete view.

use gpui::{
    AnyElement, AnyView, App, Bounds, Entity, FocusHandle, Focusable, IntoElement, Modifiers,
    Pixels, Point, Render,
};
use serde_json::Value;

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
    /// The control socket's view of the pane.
    fn describe(&self, _cx: &App) -> Value {
        Value::Null
    }
}

struct PaneEntry {
    kind: PaneKind,
    view: AnyView,
    focus: FocusHandle,
    describe: Box<dyn Fn(&App) -> Value>,
}

/// The singleton panes the workspace can paint without naming their type.
#[derive(Default)]
pub struct PaneRegistry {
    entries: Vec<PaneEntry>,
}

impl PaneRegistry {
    pub fn insert<T: PaneController>(&mut self, entity: &Entity<T>, cx: &App) {
        let kind = entity.read(cx).kind();
        let scope = entity.read(cx).scope();
        if scope == PaneScope::Singleton && self.entries.iter().any(|e| e.kind == kind) {
            return;
        }
        let described = entity.clone();
        self.entries.push(PaneEntry {
            kind,
            view: entity.clone().into(),
            focus: entity.read(cx).focus_handle(cx),
            describe: Box::new(move |cx| described.read(cx).describe(cx)),
        });
    }

    pub fn render(&self, kind: PaneKind) -> Option<AnyElement> {
        self.entry(kind)
            .map(|entry| entry.view.clone().into_any_element())
    }

    pub fn focus(&self, kind: PaneKind) -> Option<FocusHandle> {
        self.entry(kind).map(|entry| entry.focus.clone())
    }

    /// A pane whose focus handle changes with its content updates it here.
    pub fn set_focus(&mut self, kind: PaneKind, focus: FocusHandle) {
        if let Some(entry) = self.entries.iter_mut().find(|entry| entry.kind == kind) {
            entry.focus = focus;
        }
    }

    pub fn describe(&self, kind: PaneKind, cx: &App) -> Option<Value> {
        self.entry(kind).map(|entry| (entry.describe)(cx))
    }

    fn entry(&self, kind: PaneKind) -> Option<&PaneEntry> {
        self.entries.iter().find(|entry| entry.kind == kind)
    }
}
