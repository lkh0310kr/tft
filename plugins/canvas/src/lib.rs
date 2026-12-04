//! The canvas view: draws a `.canvas` file and edits it.
//!
//! `view` owns the element — viewport, painting of edges and card frames,
//! selection, dragging, resizing, drawing edges, saving through
//! `tft_formats::canvas` — over the model in the `canvas` crate.
//! `cards` builds what is drawn inside a card: a text card's Markdown, a file
//! card's note or image, a link card, a group's label. `minimap` is the
//! picture a canvas embedded in a note is drawn as.

mod cards;
mod menu;
use tft_app::canvas::minimap;
mod view;

use view::{CanvasEvent, CanvasView, FilePick};

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{AnyView, App, AppContext, FocusHandle, Focusable, Window};
use tft_app::vault_state::VaultState;
use tft_plugin_api::{
    CanvasExport, PaneContribution, PaneEvent, PaneFactory, PaneHost, PaneInstance, PaneKind,
    PaneLeaf, PaneScope, PaneSpec, Plugin, PluginManifest,
};

fn create_canvas_pane(
    cx: &mut App,
    context: &tft_plugin_api::PaneFactoryContext,
) -> Option<Box<dyn PaneInstance>> {
    let view = cx.new(CanvasView::new);
    Some(Box::new(CanvasPaneInstance::new(
        view,
        context.tab_id.unwrap_or(0),
        cx,
    )))
}

pub const PLUGIN: Plugin<PaneFactory> = Plugin {
    id: "canvas",
    manifest: PluginManifest {
        panes: &[PaneContribution {
            kind: PaneKind::CANVAS,
            spec: PaneSpec::new(PaneScope::PerTab)
                .leaf(PaneLeaf::Own)
                .missing("The canvas is loading"),
            factory: Some(create_canvas_pane),
        }],
        commands: &[],
        bind_keys: Some(view::bind_keys),
    },
};

/// The registry adapter over one tab's CanvasView.
struct CanvasPaneInstance {
    view: gpui::Entity<CanvasView>,
    events: Rc<RefCell<Vec<PaneEvent>>>,
    _subscription: gpui::Subscription,
}

impl CanvasPaneInstance {
    fn new(view: gpui::Entity<CanvasView>, tab: u64, cx: &mut App) -> Self {
        let events = Rc::new(RefCell::new(Vec::new()));
        let queued = events.clone();
        let subscription = cx.subscribe(&view, move |_, event: &CanvasEvent, _| {
            let event = match event {
                CanvasEvent::Edited => PaneEvent::Edited,
                CanvasEvent::OpenLink(target) => PaneEvent::FollowLink {
                    target: target.clone(),
                    new_tab: false,
                },
                CanvasEvent::OpenLinkInNewTab(target) => PaneEvent::FollowLink {
                    target: target.clone(),
                    new_tab: true,
                },
                CanvasEvent::Viewport(value) => PaneEvent::ViewState {
                    tab,
                    value: value.clone(),
                },
                CanvasEvent::PickFile(kind) => PaneEvent::PickFiles {
                    media: kind == &FilePick::Media,
                },
            };
            queued.borrow_mut().push(event);
        });
        Self {
            view,
            events,
            _subscription: subscription,
        }
    }

    fn vault<'a>(host: &'a PaneHost<'_>) -> Option<&'a Arc<VaultState>> {
        host.vault
    }

    fn emit(&self, event: PaneEvent) {
        self.events.borrow_mut().push(event);
    }
}

impl PaneInstance for CanvasPaneInstance {
    fn kind(&self) -> PaneKind {
        PaneKind::CANVAS
    }

    fn view(&self) -> AnyView {
        self.view.clone().into()
    }

    fn focus(&self, cx: &App) -> FocusHandle {
        self.view.read(cx).focus_handle(cx)
    }

    fn describe(&self, cx: &App, _limit: usize) -> serde_json::Value {
        self.view.read(cx).describe(cx)
    }

    fn refresh(&mut self, _host: &PaneHost<'_>, _cx: &mut App) {}

    fn take_events(&mut self, _cx: &mut App) -> Vec<PaneEvent> {
        std::mem::take(&mut *self.events.borrow_mut())
    }

    fn load_document(
        &mut self,
        path: &str,
        text: &str,
        view_state: Option<&serde_json::Value>,
        host: &PaneHost<'_>,
        cx: &mut App,
    ) {
        let Some(state) = Self::vault(host).cloned() else {
            return;
        };
        let (same, matches, dirty) = {
            let view = self.view.read(cx);
            (
                view.path() == Some(path),
                view.matches_file(text),
                view.is_dirty(),
            )
        };
        if same && matches {
            return;
        }
        if same && dirty {
            self.emit(PaneEvent::Report(format!(
                "{path} changed on disk; unsaved edits kept"
            )));
            return;
        }
        if same {
            self.view.update(cx, |view, cx| view.reload(text, cx));
            return;
        }
        let viewport = CanvasView::viewport_from_json(view_state);
        self.view
            .update(cx, |view, cx| view.load(path, text, viewport, state, cx));
    }

    fn release_document(&mut self, cx: &mut App) {
        if self.view.read(cx).path().is_some() {
            self.view.update(cx, |view, cx| view.release(cx));
        }
    }

    fn has_document(&self, cx: &App) -> bool {
        self.view.read(cx).path().is_some()
    }

    fn document_view_state(&self, cx: &App) -> Option<serde_json::Value> {
        self.view
            .read(cx)
            .path()
            .is_some()
            .then(|| self.view.read(cx).view_state_json())
    }

    fn invalidate_document(&mut self, path: &str, cx: &mut App) {
        self.view.update(cx, |view, cx| view.invalidate(path, cx));
    }

    fn rename_document(&mut self, from: &str, to: &str, cx: &mut App) {
        self.view
            .update(cx, |view, cx| view.rename_document(from, to, cx));
    }

    fn flush_document(&mut self, host: &PaneHost<'_>, cx: &mut App) {
        let Some(state) = Self::vault(host).cloned() else {
            return;
        };
        let (path, dirty, text) = {
            let view = self.view.read(cx);
            (
                view.path().map(str::to_string),
                view.is_dirty(),
                view.to_json(),
            )
        };
        let Some(path) = path else {
            return;
        };
        if !dirty {
            return;
        }
        let result = state.vault().write_if_unchanged_by(
            &path,
            |on_disk| self.view.read(cx).matches_file(on_disk),
            text.as_bytes(),
        );
        match result {
            Ok(tft_vault::WriteStatus::Written) => {
                self.view
                    .update(cx, |view, _| view.mark_saved(text.clone()));
                self.emit(PaneEvent::Report(format!("{path} saved")));
            }
            Ok(tft_vault::WriteStatus::ChangedOnDisk) => {
                self.emit(PaneEvent::Report(format!(
                    "{path} changed on disk; not overwritten, your canvas edits are still here"
                )));
            }
            Ok(tft_vault::WriteStatus::Missing) => {
                self.emit(PaneEvent::Report(format!(
                    "{path} is no longer on disk; your canvas edits are kept but not saved"
                )));
            }
            Err(err) => self.emit(PaneEvent::Report(format!("{path} not saved: {err}"))),
        }
    }

    fn document_matches(&self, text: &str, cx: &App) -> bool {
        self.view.read(cx).matches_file(text)
    }

    fn pick_file(&mut self, path: &str, _media: bool, cx: &mut App) {
        self.view
            .update(cx, |view, cx| view.add_file_card_at_center(path, cx));
    }

    fn canvas_export(&self, cx: &App) -> Option<CanvasExport> {
        let view = self.view.read(cx);
        let text = view.to_json();
        let scene = serde_json::from_str(&text).ok()?;
        let (viewport, size) = view.view_area();
        Some(CanvasExport {
            scene,
            viewport: (viewport.x, viewport.y, viewport.zoom),
            size,
        })
    }

    fn focused_name(&self, window: &Window, cx: &App) -> Option<&'static str> {
        let view = self.view.read(cx);
        if view
            .card_editor()
            .is_some_and(|editor| editor.read(cx).focus_handle_ref().is_focused(window))
        {
            return Some("canvas-editor");
        }
        view.focus_handle(cx).is_focused(window).then_some("canvas")
    }

    fn type_input(&mut self, text: &str, window: &mut Window, cx: &mut App) -> bool {
        let Some(editor) = self.view.read(cx).card_editor().cloned() else {
            return false;
        };
        editor.update(cx, |editor, cx| editor.type_text(text, window, cx));
        true
    }
}
