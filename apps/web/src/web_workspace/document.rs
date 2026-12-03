use super::*;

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
        // A graph document carries the view's settings; opening it applies
        // them before the pane paints.
        if is_graph {
            if let Some(text) = self.vault.text(node) {
                if let Ok(document) = tft_graph::GraphDocument::parse(&text) {
                    let scope = document.scope.trim().trim_matches('/').to_owned();
                    self.graph_config = document.config;
                    self.graph_scope = (!scope.is_empty()).then_some(scope);
                    self.rebuild_graph_data();
                }
            }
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
                } else if self
                    .model
                    .active()
                    .and_then(|group| group.active())
                    .is_some_and(|tab| tab.mode == ViewMode::Graph)
                    && !is_graph
                {
                    self.toggle_graph_view(self.model.active_group, window, cx);
                } else {
                    // Re-opening the already active note still changes the
                    // persisted recent-files ordering even though no tab moves.
                    self.emit_workspace_state(cx);
                }
                self.follow_local_graph_center(&path);
                self.emit_workspace_state(cx);
                return;
            }
        }
        let active_node = self
            .model
            .active()
            .and_then(|group| group.active())
            .and_then(|tab| tab.node);
        let active_tab = self.model.active().and_then(|group| group.active());
        let graph_previous_mode = active_tab.and_then(|tab| {
            (tab.mode == ViewMode::Graph)
                .then(|| self.graph_previous_modes.get(&self.model.active_group))
                .flatten()
                .filter(|(node, path, _)| *node == tab.node && path == &tab.path)
                .map(|(_, _, mode)| *mode)
        });
        let mode = if is_markdown {
            if new_tab {
                ViewMode::markdown_document_mode(None)
            } else {
                ViewMode::markdown_document_mode(
                    graph_previous_mode.or_else(|| active_tab.map(|tab| tab.mode)),
                )
            }
        } else if is_graph {
            ViewMode::Graph
        } else {
            ViewMode::Source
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
            self.follow_local_graph_center(&path);
            if is_markdown {
                let text = document_text(&self.vault, node);
                self.active_editor().update(cx, |editor, cx| {
                    editor.set_workspace_document(path, text, mode, cx)
                });
                if mode.is_editing() {
                    self.focus_editor(window, cx);
                } else {
                    self.refresh_reading(cx);
                    // Reading has no text caret but still owns the keyboard
                    // (Cmd/Ctrl shortcuts, link activation).
                    let focus = self.active_reading().read(cx).focus_handle(cx);
                    window.focus(&focus, cx);
                }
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
    /// Captures the position owned by the visible document view. Reading mode
    /// has no active caret, so its history position comes from the reader's
    /// top block; editing views use the start of the shared Editor selection,
    /// matching Desktop's history convention.
    pub(super) fn document_view_offset(&self, group_id: u64, mode: ViewMode, cx: &App) -> usize {
        let Some(views) = self.group_views.get(&group_id) else {
            return 0;
        };
        let mode_before_graph = self
            .graph_previous_modes
            .get(&group_id)
            .map(|(_, _, mode)| *mode);
        tft_app::document_history_state(
            mode,
            mode_before_graph,
            views.reading.read(cx).top_offset(),
            views.editor.read(cx).selection().start,
        )
        .1
    }
}
