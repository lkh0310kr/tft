use super::*;
use tft_app::PaneKind;

impl WebWorkspace {
    pub(super) fn open(
        &mut self,
        node: NodeId,
        path: String,
        new_tab: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // On a phone the dock is a drawer over the editor; opening a file is
        // the end of that visit, so reveal the document it just opened.
        if self.narrow_viewport {
            self.narrow_sidebar_open = false;
            self.set_sidebar_visible(false, cx);
        }
        self.radial_tree_active.remove(&self.model.active_group);
        self.recent_files.retain(|recent| recent != &path);
        self.recent_files.insert(0, path.clone());
        self.recent_files.truncate(50);
        let is_markdown = matches!(
            self.vault.node(node).map(|node| &node.kind),
            Some(NodeKind::File(meta)) if meta.kind == tft_formats::FileKind::Markdown
        );
        let is_graph = matches!(
            self.vault.node(node).map(|node| &node.kind),
            Some(NodeKind::File(meta)) if meta.kind == tft_formats::FileKind::Graph
        );
        if is_markdown && !self.has_text(node) {
            self.request_note_text(node, &path, cx);
        }
        if !is_markdown
            && matches!(
                self.vault.node(node).map(|node| &node.kind),
                Some(NodeKind::File(meta))
                    if matches!(meta.kind, tft_formats::FileKind::Image | tft_formats::FileKind::Audio | tft_formats::FileKind::Video)
            )
        {
            self.load_image_preview(node, cx);
        }
        if !is_markdown
            && matches!(
                self.vault.node(node).map(|node| &node.kind),
                Some(NodeKind::File(meta)) if meta.kind == tft_formats::FileKind::Pdf
            )
        {
            self.load_pdf(node, cx);
        }
        if !is_markdown
            && matches!(
                self.vault.node(node).map(|node| &node.kind),
                Some(NodeKind::File(meta)) if meta.kind == tft_formats::FileKind::Canvas
            )
        {
            self.load_canvas(node, cx);
        }
        if !new_tab {
            let existing = self
                .model
                .active()
                .and_then(|group| group.tabs.iter().position(|tab| tab.node == Some(node)));
            if let Some(index) = existing {
                let active_index = self.model.active().map(|group| group.active_tab);
                if active_index != Some(index) {
                    self.activate_tab(index, window, cx);
                }
                // Re-opening a note still changes the persisted recent-files
                // ordering even when no tab moves.
                self.emit_workspace_state(cx);
                return;
            }
        }
        let active_node = self
            .model
            .active()
            .and_then(|group| group.active())
            .and_then(|tab| tab.node);
        let mode = if is_markdown {
            // A note opened over a graph document starts in the editor:
            // the graph is its own file, not a mode a note can wear.
            PaneKind::EDITOR
        } else if is_graph {
            PaneKind::GRAPH
        } else {
            PaneKind::EDITOR
        };
        if new_tab || active_node != Some(node) {
            self.stash_group_view_state(self.model.active_group, cx);
            if new_tab {
                self.model
                    .open_node_in_new_tab(self.model.active_group, node, path.clone(), mode);
            } else {
                // A plain tree click is navigation in the current tab, as in
                // Desktop; Cmd/Ctrl-click is the one that opens another tab.
                self.model
                    .navigate_node(self.model.active_group, node, path.clone(), mode);
            }
            if is_markdown {
                let text = document_text(&self.vault, node);
                self.active_editor().update(cx, |editor, cx| {
                    editor.set_workspace_document(path, text, cx)
                });
                if mode.is_editing() {
                    self.focus_editor(window, cx);
                } else {
                    self.refresh_document_view(cx);
                    // Reading has no text caret but still owns the keyboard
                    // (Cmd/Ctrl shortcuts, link activation).
                    let focus = self.active_document_view().read(cx).focus_handle(cx);
                    window.focus(&focus, cx);
                }
            }
            if is_graph {
                self.sync_graph_view(self.model.active_group, cx);
            }
            cx.notify();
            self.publish_test_state();
            self.emit_workspace_state(cx);
        }
    }

    pub(super) fn store_editor_text(&mut self, node: Option<NodeId>, cx: &App) {
        if let Some(node) = node {
            if !self.loaded_texts.contains(&node) {
                return;
            }
            let contents = self.active_editor().read(cx).file_contents();
            self.vault.set_text(node, contents.clone());
            if let Some(path) = self.vault.path(node).map(str::to_owned) {
                self.upsert_search_document(node, path, contents);
            }
        }
    }
}

impl WebWorkspace {
    /// Captures the position owned by the visible document view: the start
    /// of the shared Editor selection, matching Desktop's history convention.
    pub(super) fn document_view_offset(&self, group_id: u64, cx: &App) -> usize {
        let Some(views) = self.group_views.get(&group_id) else {
            return 0;
        };
        views.editor.read(cx).selection().start
    }
}
