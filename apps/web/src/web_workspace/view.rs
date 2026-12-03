use super::*;

impl WebWorkspace {
    pub(super) fn show_radial_tree(
        &mut self,
        group_id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mode) = self
            .model
            .group(group_id)
            .and_then(|group| group.active())
            .map(|tab| tab.mode)
        else {
            return;
        };
        if mode == ViewMode::Terminal {
            return;
        }
        if mode == ViewMode::Graph && self.radial_tree_active.remove(&group_id) {
            cx.notify();
            return;
        }
        if mode != ViewMode::Graph {
            self.toggle_graph_view(group_id, window, cx);
        } else {
            self.activate_group(group_id, cx);
        }
        if !self.radial_trees.contains_key(&group_id) {
            RADIAL_TREE_FONTS_REGISTERED.get_or_init(|| {
                radial_tree_explorer::register_fonts(&window.text_system());
            });
            let folders = self.vault.folders();
            let files = self.vault.files();
            let (data, paths) =
                tft_app::file_tree::radial_tree_data(&self.vault_name, &folders, &files);
            let focus = cx.focus_handle();
            let tree = cx
                .new(|_| RadialTree::new(data, window, focus.clone(), TreeViewOptions::default()));
            let event_paths = paths.clone();
            let subscription = cx.subscribe(&tree, move |this, _, event: &RadialTreeEvent, cx| {
                if let Some(Some(path)) = event_paths.get(event.0).cloned() {
                    this.radial_tree_active.remove(&group_id);
                    this.pending_radial_open = Some((group_id, path));
                    cx.notify();
                }
            });
            self.radial_trees.insert(
                group_id,
                WebRadialTree {
                    view: tree,
                    _subscription: subscription,
                },
            );
        }
        self.radial_tree_active.insert(group_id);
        if let Some(tree) = self.radial_trees.get(&group_id) {
            let focus = tree.view.read(cx).focus_handle();
            window.focus(&focus, cx);
        }
        cx.notify();
        self.publish_test_state();
        self.emit_workspace_state(cx);
    }

    pub(super) fn toggle_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((node, mode)) = self
            .model
            .active()
            .and_then(|group| group.active())
            .map(|tab| (tab.node, tab.mode))
        else {
            return;
        };
        // Terminal is a pane type, not a document view mode; match Desktop's
        // guard so Cmd/Ctrl+E cannot replace a running terminal with Reading.
        if mode == ViewMode::Terminal {
            return;
        }
        let offset = self.document_view_offset(self.model.active_group, mode, cx);
        self.store_editor_text(node, cx);
        let next = mode.toggle_reading_editing(ViewMode::LivePreview);
        if mode.is_editing() != next.is_editing() {
            self.sync_group_folds(self.model.active_group, next.is_editing(), cx);
        }
        self.radial_tree_active.remove(&self.model.active_group);
        if let Some(tab) = self.model.active_mut().and_then(|group| group.active_mut()) {
            if let (Some(node), Some(path)) = (tab.node, tab.path.clone()) {
                tab.open_node(node, path, next, offset);
            } else {
                tab.mode = next;
            }
        }
        self.active_editor().update(cx, |editor, cx| {
            editor.set_live_preview(next == ViewMode::LivePreview, cx)
        });
        if next == ViewMode::Reading {
            self.refresh_reading(cx);
            // Reading has no text caret, but it owns the keyboard. Without
            // this the unmounted editor keeps the focus handle and every
            // workspace shortcut stops dispatching.
            if node.is_none_or(|node| self.has_text(node)) {
                let focus = self.active_reading().read(cx).focus_handle(cx);
                window.focus(&focus, cx);
            }
            if mode.is_editing() && node.is_some() {
                cx.emit(WebWorkspaceEvent::SaveRequested);
            }
        } else {
            self.focus_editor(window, cx);
        }
        cx.notify();
        self.publish_test_state();
        self.emit_workspace_state(cx);
    }

    pub(super) fn toggle_source_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((node, path, mode)) = self
            .model
            .active()
            .and_then(|group| group.active())
            .map(|tab| (tab.node, tab.path.clone(), tab.mode))
        else {
            return;
        };
        let Some(next) = mode.toggle_source_preview() else {
            return;
        };
        if !self.can_edit_active_markdown() {
            return;
        }

        let offset = self.document_view_offset(self.model.active_group, mode, cx);
        self.store_editor_text(node, cx);
        if let Some(tab) = self.model.active_mut().and_then(|group| group.active_mut()) {
            tab.mode = next;
            if tft_app::workspace::current_history_entry_mut(&mut tab.history, tab.history_ix)
                .is_some()
            {
                tft_app::workspace::update_history_entry_state(
                    &mut tab.history,
                    tab.history_ix,
                    path.as_deref().unwrap_or_default(),
                    next,
                    offset,
                );
            } else if let (Some(node), Some(path)) = (node, path) {
                tab.open_node(node, path, next, offset);
            }
        }
        self.active_editor().update(cx, |editor, cx| {
            editor.set_live_preview(next == ViewMode::LivePreview, cx)
        });
        self.focus_editor(window, cx);
        cx.notify();
        self.publish_test_state();
        self.emit_workspace_state(cx);
    }

    pub(super) fn navigate_history(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.stash_group_view_state(self.model.active_group, cx);
        let entry = if forward {
            self.model.forward(self.model.active_group)
        } else {
            self.model.back(self.model.active_group)
        };
        let Some(entry) = entry else {
            return;
        };
        let Some(node) = entry.node else {
            return;
        };
        let mode = entry.mode;
        let text = document_text(&self.vault, node);
        self.active_editor().update(cx, |editor, cx| {
            editor.set_workspace_document(entry.path, text, mode, cx);
            editor.reveal_offset(entry.offset, cx);
        });
        if mode.is_editing() {
            self.focus_editor(window, cx);
        } else {
            self.refresh_reading(cx);
            self.active_reading()
                .update(cx, |reader, cx| reader.scroll_to_offset(entry.offset, cx));
        }
        cx.notify();
        self.publish_test_state();
        self.emit_workspace_state(cx);
    }

    pub(super) fn refresh_reading(&mut self, cx: &mut Context<Self>) {
        let Some((node, path)) = self
            .model
            .active()
            .and_then(|group| group.active())
            .and_then(|tab| Some((tab.node?, tab.path.clone()?)))
        else {
            return;
        };
        if !self.loaded_texts.contains(&node) {
            return;
        }
        let contents = self.active_editor().read(cx).file_contents();
        self.vault.set_text(node, contents.clone());
        let source = VaultEmbedSource::new(&self.vault);
        let model =
            reading::build_with(&path, &contents, &source, reading::BuildOptions::default());
        self.active_reading()
            .update(cx, |reader, cx| reader.set_note(Some(path), model, cx));
        self.publish_test_state();
    }

    pub(super) fn toggle_task(
        &mut self,
        path: &str,
        marker: reading::TaskMarker,
        cx: &mut Context<Self>,
    ) {
        let active_path = self.current_path().map(str::to_owned);
        if active_path.as_deref() != Some(path) {
            return;
        }
        let changed = self.active_editor().update(cx, |editor, cx| {
            editor.toggle_task_at(marker.line, marker.col, None, cx)
        });
        if changed {
            self.refresh_reading(cx);
            cx.notify();
        }
    }

    pub(super) fn remove_property_item(
        &mut self,
        path: &str,
        key: &str,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        let active_path = self.current_path().map(str::to_owned);
        if active_path.as_deref() != Some(path) {
            return;
        }
        let changed = self.active_editor().update(cx, |editor, cx| {
            editor.remove_property_item(key, index, None, cx)
        });
        if changed {
            self.refresh_reading(cx);
            cx.notify();
        }
    }
}
