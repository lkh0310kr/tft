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
use crate::pane::{PaneController, PaneEvent, PaneHover, PaneKind, PaneScope};

use tft_app::DocumentState;

pub struct GraphPane {
    view: Entity<GraphView>,
    _subscription: Subscription,
}

impl EventEmitter<PaneEvent> for GraphPane {}

impl PaneController for GraphPane {
    fn kind(&self) -> PaneKind {
        PaneKind::GRAPH
    }

    fn scope(&self) -> PaneScope {
        PaneScope::Singleton
    }

    fn describe(&self, cx: &App, _limit: usize) -> Value {
        GraphPane::describe(self, cx)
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

    pub fn matches_file(&self, text: &str, cx: &App) -> bool {
        self.view.read(cx).matches_file(text)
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
