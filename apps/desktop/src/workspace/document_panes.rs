//! Registry instances for the document-backed panes. The host pools the
//! heavy view entities per group; these adapters give each tab the same
//! PaneInstance contract as a tool pane.

use crate::canvas::CanvasView;
use crate::editor::Editor;
use crate::pane::{PaneHost, PaneInstance, PaneKind, PaneScope};
use gpui::{App, Entity, FocusHandle, Focusable};
use serde_json::Value;
use tft_app::pdf::view::PdfView;

pub(super) struct EditorPaneInstance {
    pub(super) editor: Entity<Editor>,
}

impl PaneInstance for EditorPaneInstance {
    fn kind(&self) -> PaneKind {
        PaneKind::EDITOR
    }

    fn scope(&self) -> PaneScope {
        PaneScope::PerTab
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

    fn save_state(&self, cx: &App) -> Value {
        self.editor.read(cx).view_state()
    }

    fn restore_state(&mut self, state: &Value, cx: &mut App) {
        self.editor
            .update(cx, |editor, cx| editor.restore_view_state(state, cx));
    }
}

pub(super) struct CanvasPaneInstance {
    pub(super) canvas: Entity<CanvasView>,
}

impl PaneInstance for CanvasPaneInstance {
    fn kind(&self) -> PaneKind {
        PaneKind::CANVAS
    }

    fn scope(&self) -> PaneScope {
        PaneScope::PerTab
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

    fn save_state(&self, _cx: &App) -> Value {
        self.canvas.read(_cx).view_state_json()
    }
}

pub(super) struct PdfPaneInstance {
    pub(super) pdf: Entity<PdfView>,
}

impl PaneInstance for PdfPaneInstance {
    fn kind(&self) -> PaneKind {
        PaneKind::PDF
    }

    fn scope(&self) -> PaneScope {
        PaneScope::PerTab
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

    fn save_state(&self, _cx: &App) -> Value {
        self.pdf.read(_cx).view_state_json()
    }
}
