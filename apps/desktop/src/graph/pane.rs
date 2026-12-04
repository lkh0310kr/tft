//! Desktop host for the Graph view. Workspace owns this boundary, while the
//! view entity, its focus handle, and its implementation events stay inside
//! the Graph module.

use std::sync::Arc;

use gpui::{
    prelude::*, App, Context, Entity, EventEmitter, FocusHandle, Focusable, Render, Subscription,
    Window,
};
use serde_json::Value;

use super::source::GraphSource;
use super::view::{GraphEvent, GraphView};
use crate::pane::{
    PaneDocument, PaneEvent, PaneHost, PaneHover, PaneInstance, PaneKind, PaneScope,
};

use tft_app::DocumentState;

pub struct GraphPane {
    view: Entity<GraphView>,
    _subscription: Subscription,
}

impl EventEmitter<PaneEvent> for GraphPane {}

pub struct GraphPaneInstance {
    pane: Entity<GraphPane>,
    events: std::rc::Rc<std::cell::RefCell<Vec<PaneEvent>>>,
    _subscription: Subscription,
}

impl GraphPaneInstance {
    pub fn new(pane: Entity<GraphPane>, cx: &mut App) -> Self {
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

impl PaneInstance for GraphPaneInstance {
    fn kind(&self) -> PaneKind {
        PaneKind::GRAPH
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

    fn describe(&self, cx: &App, _limit: usize) -> Value {
        self.pane.read(cx).describe(cx)
    }

    fn refresh(&mut self, host: &PaneHost<'_>, cx: &mut App) {
        if let Some(state) = host.vault {
            self.pane.update(cx, |pane, cx| {
                pane.set_state(state.clone(), host.graph_document, cx)
            });
        }
    }

    fn document(&mut self) -> Option<&mut dyn PaneDocument> {
        Some(self)
    }

    fn take_events(&mut self, _cx: &mut App) -> Vec<PaneEvent> {
        std::mem::take(&mut *self.events.borrow_mut())
    }
}

impl PaneDocument for GraphPaneInstance {
    fn path(&self, cx: &App) -> Option<String> {
        DocumentState::path(self.pane.read(cx), cx)
    }

    fn is_dirty(&self, cx: &App) -> bool {
        DocumentState::is_dirty(self.pane.read(cx), cx)
    }

    fn text_to_write(&self, cx: &App) -> String {
        DocumentState::text_to_write(self.pane.read(cx), cx)
    }

    fn unchanged(&self, cx: &App, on_disk: &str) -> bool {
        DocumentState::unchanged(self.pane.read(cx), cx, on_disk)
    }

    fn mark_saved(&mut self, text: &str, cx: &mut App) {
        self.pane
            .update(cx, |pane, cx| DocumentState::mark_saved(pane, cx, text));
    }

    fn reload_document(&mut self, text: &str, cx: &mut App) {
        self.pane
            .update(cx, |pane, cx| pane.reload_document(text, cx));
    }

    fn rename_document(&mut self, from: &str, to: &str, cx: &mut App) {
        self.pane
            .update(cx, |pane, cx| pane.rename_document(from, to, cx));
    }

    fn open_document(&mut self, path: String, text: &str, cx: &mut App) {
        self.pane
            .update(cx, |pane, cx| pane.open_document(path, text, cx));
    }
}

impl GraphPane {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let view = cx.new(GraphView::new);
        let subscription = cx.subscribe(&view, |_, _, event: &GraphEvent, cx| match event {
            GraphEvent::Open(path) => cx.emit(PaneEvent::OpenPath {
                path: path.clone(),
                offset: None,
            }),
            GraphEvent::Hover(Some(hover)) => cx.emit(PaneEvent::Hover(Some(PaneHover {
                path: hover.path.clone(),
                anchor: hover.anchor,
                modifiers: hover.modifiers,
            }))),
            GraphEvent::Hover(None) => cx.emit(PaneEvent::Hover(None)),
            GraphEvent::Edited => cx.emit(PaneEvent::Edited),
        });
        Self {
            view,
            _subscription: subscription,
        }
    }

    pub fn set_state(
        &mut self,
        state: Arc<dyn GraphSource>,
        document: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        self.view
            .update(cx, |view, cx| view.set_state(state, document, cx));
    }

    pub fn open_document(&mut self, path: String, text: &str, cx: &mut Context<Self>) {
        self.view
            .update(cx, |view, cx| view.open_document(path, text, cx));
    }

    pub fn document_path(&self, cx: &App) -> Option<String> {
        self.view.read(cx).document_path().map(str::to_string)
    }

    pub fn reload_document(&mut self, text: &str, cx: &mut Context<Self>) {
        self.view
            .update(cx, |view, cx| view.reload_document(text, cx));
    }

    pub fn rename_document(&mut self, from: &str, to: &str, cx: &mut Context<Self>) {
        self.view
            .update(cx, |view, cx| view.rename_document(from, to, cx));
    }

    pub fn describe(&self, cx: &App) -> Value {
        self.view.read(cx).describe()
    }
}

impl DocumentState for GraphPane {
    fn path(&self, cx: &App) -> Option<String> {
        self.document_path(cx)
    }

    fn is_dirty(&self, cx: &App) -> bool {
        self.view.read(cx).is_dirty()
    }

    fn text_to_write(&self, cx: &App) -> String {
        self.view.read(cx).to_json()
    }

    fn unchanged(&self, cx: &App, on_disk: &str) -> bool {
        self.view.read(cx).matches_file(on_disk)
    }

    fn mark_saved(&mut self, cx: &mut App, on_disk: &str) {
        self.view
            .update(cx, |view, _| view.mark_saved(on_disk.to_string()));
    }
}

impl Focusable for GraphPane {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.view.read(cx).focus_handle(cx)
    }
}

impl Render for GraphPane {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        self.view.clone().into_any_element()
    }
}
