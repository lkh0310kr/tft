//! Registry instances for the document-backed panes. The host pools the
//! heavy view entities per group; these adapters give each tab the same
//! PaneInstance contract as a tool pane.

use crate::editor::Editor;
use crate::pane::{PaneHost, PaneInstance, PaneKind, PaneRegistry, PaneScope, PaneSpec};
use gpui::{App, Entity, FocusHandle, Focusable};
use serde_json::Value;

/// Registers the document views the host still owns. Plugin documents
/// register their own factory.
pub(super) fn install(panes: &mut PaneRegistry) {
    panes.register(
        PaneKind::EDITOR,
        PaneSpec::new(PaneScope::PerTab).leaf(crate::pane::PaneLeaf::Empty),
    );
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
