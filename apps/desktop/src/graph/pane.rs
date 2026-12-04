//! Desktop host for the Graph view. Workspace owns this boundary, while the
//! view entity, its focus handle, and its implementation events stay inside
//! the Graph module.

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    prelude::*, App, Context, Entity, EventEmitter, FocusHandle, Focusable, Render, Subscription,
    Task, Window,
};
use radial_tree_explorer::{RadialTree, RadialTreeEvent, TreeViewOptions};
use serde_json::Value;

use super::radial::{self, RadialState};
use super::source::GraphSource;
use super::view::{GraphEvent, GraphView};
use crate::pane::{
    PaneDocument, PaneEvent, PaneHeader, PaneHost, PaneHover, PaneInstance, PaneKind,
};
use crate::workspace::VaultState;

use tft_app::DocumentState;

pub struct GraphPane {
    view: Entity<GraphView>,
    source: Option<Arc<dyn GraphSource>>,
    vault: Option<Arc<VaultState>>,
    save_task: Option<Task<()>>,
    radial: RadialState,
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
        let Some(handle) = host.vault.and_then(|vault| {
            vault
                .as_any()
                .downcast_ref::<crate::workspace::VaultHandle>()
        }) else {
            return;
        };
        let state = handle.0.clone();
        // The pane owns its document: read it from the vault rather than
        // requiring every pane's host to carry a graph-specific string.
        let document =
            PaneDocument::path(self, cx).and_then(|path| state.vault().read_text(&path).ok());
        self.pane.update(cx, |pane, cx| {
            pane.set_state(state.clone(), state, document.as_deref(), cx)
        });
    }

    fn header_selected(&self, action: PaneHeader, cx: &App) -> bool {
        action == PaneHeader::GraphEngine && self.pane.read(cx).radial_active()
    }

    fn header_action(&mut self, action: PaneHeader, window: &mut Window, cx: &mut App) -> bool {
        if action != PaneHeader::GraphEngine {
            return false;
        }
        self.pane
            .update(cx, |pane, cx| pane.toggle_radial(window, cx));
        true
    }

    fn document(&mut self) -> Option<&mut dyn PaneDocument> {
        Some(self)
    }

    fn flush(&mut self, _host: &PaneHost<'_>, cx: &mut App) {
        self.pane.update(cx, |pane, cx| pane.flush_save(cx));
    }

    fn take_events(&mut self, _cx: &mut App) -> Vec<PaneEvent> {
        std::mem::take(&mut *self.events.borrow_mut())
    }
}

impl PaneDocument for GraphPaneInstance {
    fn path(&self, cx: &App) -> Option<String> {
        DocumentState::path(self.pane.read(cx), cx)
    }

    fn unchanged(&self, cx: &App, on_disk: &str) -> bool {
        DocumentState::unchanged(self.pane.read(cx), cx, on_disk)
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
        let subscription = cx.subscribe(&view, |this, _, event: &GraphEvent, cx| match event {
            GraphEvent::Open(path) => cx.emit(PaneEvent::OpenPath {
                path: path.clone(),
                offset: None,
                mode: crate::pane::OpenPathMode::CurrentTab,
            }),
            GraphEvent::Hover(Some(hover)) => cx.emit(PaneEvent::Hover {
                source: tft_app::page_preview::Source::Graph,
                hover: Some(PaneHover {
                    path: hover.path.clone(),
                    anchor: hover.anchor,
                    modifiers: hover.modifiers,
                }),
            }),
            GraphEvent::Hover(None) => cx.emit(PaneEvent::Hover {
                source: tft_app::page_preview::Source::Graph,
                hover: None,
            }),
            GraphEvent::Edited => this.schedule_save(cx),
        });
        Self {
            view,
            source: None,
            vault: None,
            save_task: None,
            radial: RadialState::default(),
            _subscription: subscription,
        }
    }

    pub fn set_state(
        &mut self,
        state: Arc<dyn GraphSource>,
        vault: Arc<VaultState>,
        document: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        self.source = Some(state.clone());
        self.vault = Some(vault);
        self.view
            .update(cx, |view, cx| view.set_state(state, document, cx));
    }

    /// Writes the graph document a beat after the last change, so a dragged
    /// slider is one write rather than one per pixel.
    fn schedule_save(&mut self, cx: &mut Context<Self>) {
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(300))
                .await;
            this.update(cx, |pane, cx| pane.flush_save(cx)).ok();
        });
        self.save_task = Some(task);
    }

    fn flush_save(&mut self, cx: &mut Context<Self>) {
        self.save_task = None;
        let Some(vault) = self.vault.clone() else {
            return;
        };
        let Some(path) = self.document_path(cx) else {
            return;
        };
        if !self.is_dirty(cx) {
            return;
        }
        let text = self.text_to_write(cx);
        let result = vault.vault().write_if_unchanged_by(
            &path,
            |on_disk| self.unchanged(cx, on_disk),
            text.as_bytes(),
        );
        match result {
            Ok(tft_vault::WriteStatus::Written) => DocumentState::mark_saved(self, cx, &text),
            Ok(tft_vault::WriteStatus::ChangedOnDisk) => cx.emit(PaneEvent::Report(format!(
                "{path} changed on disk; not overwritten, your graph settings are still here"
            ))),
            Ok(tft_vault::WriteStatus::Missing) => cx.emit(PaneEvent::Report(format!(
                "{path} is no longer on disk; your graph settings are kept but not saved"
            ))),
            Err(err) => cx.emit(PaneEvent::Report(format!("{path} not saved: {err}"))),
        }
    }

    /// Switches between the force graph and the radial folder tree, building
    /// the latter on first use from the vault the graph already reads.
    pub fn toggle_radial(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.radial.active {
            self.radial.active = false;
            cx.notify();
            return;
        }
        let Some(source) = self.source.clone() else {
            return;
        };
        radial::register_fonts(window);
        let (data, paths) = radial::folder_tree(source.as_ref());
        let focus = cx.focus_handle();
        let view =
            cx.new(|_| RadialTree::new(data, window, focus.clone(), TreeViewOptions::default()));
        self.radial.paths = paths;
        self.radial.focus = Some(focus);
        self.radial._subscription =
            Some(cx.subscribe(&view, |this, _, event: &RadialTreeEvent, cx| {
                if let Some(Some(path)) = this.radial.paths.get(event.0).cloned() {
                    cx.emit(PaneEvent::OpenPath {
                        path,
                        offset: None,
                        mode: crate::pane::OpenPathMode::CurrentTab,
                    });
                }
            }));
        self.radial.view = Some(view);
        self.radial.active = true;
        cx.notify();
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

    pub fn radial_active(&self) -> bool {
        self.radial.active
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
        if self.radial.active {
            if let Some(focus) = &self.radial.focus {
                return focus.clone();
            }
        }
        self.view.read(cx).focus_handle(cx)
    }
}

impl Render for GraphPane {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        match (self.radial.active, self.radial.view.clone()) {
            (true, Some(tree)) => tree.into_any_element(),
            _ => self.view.clone().into_any_element(),
        }
    }
}
