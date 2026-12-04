//! Registry instances for the document-backed panes. The host pools the
//! heavy view entities per group; these adapters give each tab the same
//! PaneInstance contract as a tool pane.

use crate::editor::Editor;
use crate::pane::{PaneHost, PaneInstance, PaneKind, PaneRegistry, PaneScope, PaneSpec};
use gpui::{App, Entity, FocusHandle, Focusable};
use serde_json::Value;
use tft_app::pdf::view::PdfView;
use tft_canvas_plugin::CanvasView;

/// Registers the document views. The host owns their pooled entities and
/// inserts an adapter per tab; the registry only records the scope here.
pub(super) fn install(panes: &mut PaneRegistry) {
    panes.register(
        PaneKind::EDITOR,
        PaneSpec::new(PaneScope::PerTab).leaf(crate::pane::PaneLeaf::Empty),
    );
    for kind in [PaneKind::CANVAS, PaneKind::PDF] {
        panes.register(kind, PaneSpec::new(PaneScope::PerTab));
    }
}

pub(super) struct EditorPaneInstance {
    pub(super) editor: Entity<Editor>,
}

impl PaneInstance for EditorPaneInstance {
    fn kind(&self) -> PaneKind {
        PaneKind::EDITOR
    }

    fn view(&self) -> gpui::AnyView {
        self.editor.clone().into()
    }

    fn focus(&self, cx: &App) -> FocusHandle {
        self.editor.read(cx).focus_handle(cx)
    }

    fn describe(&self, cx: &App, _limit: usize) -> Value {
        self.editor.read(cx).describe(false, cx)
    }

    fn refresh(&mut self, _host: &PaneHost<'_>, _cx: &mut App) {}
}

pub(super) struct CanvasPaneInstance {
    pub(super) canvas: Entity<CanvasView>,
}

impl PaneInstance for CanvasPaneInstance {
    fn kind(&self) -> PaneKind {
        PaneKind::CANVAS
    }

    fn view(&self) -> gpui::AnyView {
        self.canvas.clone().into()
    }

    fn focus(&self, cx: &App) -> FocusHandle {
        self.canvas.read(cx).focus_handle(cx)
    }

    fn describe(&self, cx: &App, _limit: usize) -> Value {
        self.canvas.read(cx).describe(cx)
    }

    fn refresh(&mut self, _host: &PaneHost<'_>, _cx: &mut App) {}
}

pub(super) struct PdfPaneInstance {
    pub(super) pdf: Entity<PdfView>,
}

impl PaneInstance for PdfPaneInstance {
    fn kind(&self) -> PaneKind {
        PaneKind::PDF
    }

    fn view(&self) -> gpui::AnyView {
        self.pdf.clone().into()
    }

    fn focus(&self, cx: &App) -> FocusHandle {
        self.pdf.read(cx).focus_handle(cx)
    }

    fn describe(&self, cx: &App, _limit: usize) -> Value {
        self.pdf.read(cx).state_json(cx)
    }

    fn refresh(&mut self, _host: &PaneHost<'_>, _cx: &mut App) {}
}
