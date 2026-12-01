use super::*;

impl WebWorkspace {
    pub(super) fn activate_tab(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(group) = self.model.active() else {
            return;
        };
        if index >= group.tabs.len() || index == group.active_tab {
            return;
        }
        let group_id = self.model.active_group;
        self.stash_group_view_state(group_id, cx);
        self.model.activate_tab(group_id, index);
        let selected = self
            .model
            .active()
            .and_then(|group| group.active())
            .map(|tab| (tab.node, tab.path.clone(), tab.mode));
        if let Some((node, selected_path, mode)) = selected {
            if let (Some(node), Some(path)) = (node, selected_path.as_deref()) {
                if mode != ViewMode::Graph && !self.has_text(node) {
                    self.request_note_text(node, path, cx);
                }
            }
            if let Some(node) = node {
                match self.vault.node(node).map(|node| &node.kind) {
                    Some(NodeKind::File(meta))
                        if matches!(
                            meta.kind,
                            tft_formats::FileKind::Image
                                | tft_formats::FileKind::Audio
                                | tft_formats::FileKind::Video
                        ) =>
                    {
                        self.load_image_preview(node, cx);
                    }
                    Some(NodeKind::File(meta)) if meta.kind == tft_formats::FileKind::Pdf => {
                        self.load_pdf(node, cx);
                    }
                    Some(NodeKind::File(meta)) if meta.kind == tft_formats::FileKind::Canvas => {
                        self.load_canvas(node, cx);
                    }
                    _ => {}
                }
            }
            let path = selected_path.unwrap_or_default();
            let text = node.map_or_else(String::new, |node| document_text(&self.vault, node));
            self.active_editor().update(cx, |editor, cx| {
                editor.set_workspace_document(path, text, mode, cx)
            });
        }
        if self
            .model
            .active()
            .and_then(|group| group.active())
            .is_some_and(|tab| tab.mode == ViewMode::Reading)
        {
            self.refresh_reading(cx);
            let offset = self
                .model
                .active()
                .and_then(|group| group.active())
                .and_then(|tab| tab.history.get(tab.history_ix.saturating_sub(1)))
                .map_or(0, |entry| entry.offset);
            self.active_reading()
                .update(cx, |reader, cx| reader.scroll_to_offset(offset, cx));
        }
        if self
            .model
            .active()
            .and_then(|group| group.active())
            .is_some_and(|tab| tab.mode != ViewMode::Reading)
        {
            let offset = self
                .model
                .active()
                .and_then(|group| group.active())
                .and_then(|tab| tab.history.get(tab.history_ix.saturating_sub(1)))
                .map_or(0, |entry| entry.offset);
            self.active_editor()
                .update(cx, |editor, cx| editor.reveal_offset(offset, cx));
            self.focus_editor(window, cx);
        }
        cx.notify();
        self.publish_test_state();
        self.emit_workspace_state(cx);
    }

    pub(super) fn reorder_tab(
        &mut self,
        group_id: u64,
        source: usize,
        boundary: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.tab_drop_boundary = None;
        self.activate_group(group_id, cx);
        self.stash_group_view_state(group_id, cx);
        let Some(group) = self.model.active_mut() else {
            return;
        };
        let Some(active) = tft_app::workspace::move_tab_to_boundary(
            &mut group.tabs,
            &mut group.active_tab,
            source,
            boundary,
        ) else {
            return;
        };
        if let Some((path, contents, mode, offset)) = self
            .model
            .active()
            .and_then(|group| group.tabs.get(active))
            .map(|tab| {
                (
                    tab.path.clone().unwrap_or_default(),
                    tab.node
                        .map_or_else(String::new, |node| document_text(&self.vault, node)),
                    tab.mode,
                    tab.history
                        .get(tab.history_ix.saturating_sub(1))
                        .map_or(0, |entry| entry.offset),
                )
            })
        {
            self.active_editor().update(cx, |editor, cx| {
                editor.set_workspace_document(path, contents, mode, cx)
            });
            if mode == ViewMode::Reading {
                self.refresh_reading(cx);
                self.active_reading()
                    .update(cx, |reader, cx| reader.scroll_to_offset(offset, cx));
            } else {
                self.active_editor()
                    .update(cx, |editor, cx| editor.reveal_offset(offset, cx));
                self.focus_editor(window, cx);
            }
        }
        cx.notify();
        self.publish_test_state();
        self.emit_workspace_state(cx);
    }

    pub(super) fn store_group_editor_text(&mut self, group_id: u64, cx: &App) {
        let Some((node, contents)) = self
            .model
            .group(group_id)
            .and_then(|group| group.active())
            .and_then(|tab| {
                let node = tab.node?;
                let editor = &self.group_views.get(&group_id)?.editor;
                Some((node, editor.read(cx).file_contents()))
            })
        else {
            return;
        };
        // A lazily opened note has an empty editor until its body arrives.
        // Stashing that placeholder would overwrite the Vault text (and feed
        // search) with nothing.
        if !self.loaded_texts.contains(&node) {
            return;
        }
        self.vault.set_text(node, contents.clone());
        if let Some(path) = self.vault.path(node).map(str::to_owned) {
            self.upsert_search_document(node, path, contents);
        }
    }

    pub(super) fn stash_group_view_state(&mut self, group_id: u64, cx: &App) {
        let Some((node, path, mode)) = self.model.group(group_id).and_then(|group| {
            group
                .active()
                .map(|tab| (tab.node, tab.path.clone(), tab.mode))
        }) else {
            return;
        };
        self.store_group_editor_text(group_id, cx);
        let offset = self.document_view_offset(group_id, mode, cx);
        if let Some(tab) = self
            .model
            .group_mut(group_id)
            .and_then(|group| group.active_mut())
        {
            if let Some(path) = path.as_deref() {
                tft_app::workspace::update_history_entry_state(
                    &mut tab.history,
                    tab.history_ix,
                    path,
                    mode,
                    offset,
                );
            } else if let (Some(node), Some(path)) = (node, path) {
                tab.open_node(node, path, mode, offset);
            }
        }
    }

    pub(super) fn sync_group_folds(
        &mut self,
        group_id: u64,
        to_editor: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(views) = self.group_views.get(&group_id) else {
            return;
        };
        if to_editor {
            let (keys, properties) = {
                let reader = views.reading.read(cx);
                (reader.fold_keys(), reader.properties_folded())
            };
            views.editor.update(cx, |editor, cx| {
                editor.set_fold_keys(keys, cx);
                editor.set_properties_folded(properties, cx);
            });
        } else {
            let (keys, properties) = {
                let editor = views.editor.read(cx);
                (editor.fold_keys(), editor.properties_folded())
            };
            views.reading.update(cx, |reader, cx| {
                reader.set_fold_keys(keys, cx);
                reader.set_properties_folded(properties, cx);
            });
        }
    }

    pub(super) fn sync_group_document(&mut self, group_id: u64, cx: &mut Context<Self>) {
        let Some((node, path, mode)) = self.model.group(group_id).and_then(|group| {
            group
                .active()
                .map(|tab| (tab.node, tab.path.clone(), tab.mode))
        }) else {
            return;
        };
        let path = path.unwrap_or_default();
        // A split can expose a tab that was never active, so its lazy body
        // has not been requested yet. Only Markdown has a text body.
        if mode != ViewMode::Graph && !path.is_empty() {
            if let Some(node) = node {
                let is_markdown = matches!(
                    self.vault.node(node).map(|entry| &entry.kind),
                    Some(NodeKind::File(meta)) if meta.kind == tft_formats::FileKind::Markdown
                );
                if is_markdown && !self.has_text(node) {
                    self.request_note_text(node, &path, cx);
                }
            }
        }
        let contents = node.map_or_else(String::new, |node| document_text(&self.vault, node));
        let Some(views) = self.group_views.get(&group_id) else {
            return;
        };
        views.editor.update(cx, |editor, cx| {
            editor.set_workspace_document(path.clone(), contents.clone(), mode, cx)
        });
        if mode == ViewMode::Reading {
            if let Some(node) = node {
                let source = VaultEmbedSource::new(&self.vault);
                let model = reading::build_with(
                    &path,
                    &contents,
                    &source,
                    reading::BuildOptions::default(),
                );
                views
                    .reading
                    .update(cx, |reader, cx| reader.set_note(Some(path), model, cx));
                let _ = node;
            }
        }
    }

    pub(super) fn tab_drag_over_group(
        &mut self,
        group_id: u64,
        bounds: gpui::Bounds<Pixels>,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let next = if bounds.contains(&position) {
            Some((
                group_id,
                tft_app::ui::WorkspaceDropZone::at(bounds, position),
            ))
        } else if self.tab_drop_zone.is_some_and(|(g, _)| g == group_id) {
            None
        } else {
            return;
        };
        if self.tab_drop_zone != next {
            self.tab_drop_zone = next;
            cx.notify();
        }
    }

    pub(super) fn drop_tab_on_group(
        &mut self,
        drag: &TabReorderDrag,
        target: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let zone = self
            .tab_drop_zone
            .take()
            .filter(|(group, _)| *group == target)
            .map(|(_, zone)| zone)
            .unwrap_or(tft_app::ui::WorkspaceDropZone::Center);
        self.tab_drop_boundary = None;
        match zone.split() {
            None => {
                let boundary = self.model.group(target).map_or(0, |group| group.tabs.len());
                self.transfer_tab_between_groups(
                    drag.source.group_id,
                    drag.source.tab_index,
                    target,
                    boundary,
                    window,
                    cx,
                );
            }
            Some((direction, after)) => {
                self.split_with_dragged_tab(drag, target, direction, after, window, cx)
            }
        }
    }

    pub(super) fn split_with_dragged_tab(
        &mut self,
        drag: &TabReorderDrag,
        target: u64,
        direction: SplitDirection,
        after: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let source = drag.source.group_id;
        self.stash_group_view_state(source, cx);
        self.stash_group_view_state(target, cx);
        let Some((new_group, tab)) =
            self.model
                .split_with_tab(source, drag.source.tab_index, target, direction, after)
        else {
            return;
        };
        if self.model.group(source).is_none() {
            self.group_views.remove(&source);
            self.group_subscriptions.remove(&source);
        } else {
            self.sync_group_document(source, cx);
        }
        self.create_split_group_views(new_group, tab, window, cx);
        self.sync_group_document(target, cx);
        cx.notify();
        self.publish_test_state();
        self.emit_workspace_state(cx);
    }

    pub(super) fn transfer_tab_between_groups(
        &mut self,
        source_group: u64,
        source_index: usize,
        target_group: u64,
        boundary: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.tab_drop_boundary = None;
        if source_group == target_group {
            return;
        }
        self.stash_group_view_state(source_group, cx);
        self.stash_group_view_state(target_group, cx);
        let Some(outcome) =
            self.model
                .transfer_tab(source_group, source_index, target_group, boundary)
        else {
            return;
        };
        if outcome.source_empty {
            self.group_views.remove(&source_group);
            self.group_subscriptions.remove(&source_group);
        } else {
            self.sync_group_document(source_group, cx);
        }
        self.sync_group_document(target_group, cx);
        if let Some(views) = self.group_views.get(&target_group) {
            let focus = views.editor.read(cx).focus_handle_ref().clone();
            window.focus(&focus, cx);
        }
        cx.notify();
        self.publish_test_state();
        self.emit_workspace_state(cx);
    }

    pub(super) fn close_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let group_id = self.model.active_group;
        self.stash_group_view_state(group_id, cx);
        let Some(closed) = self
            .model
            .group(group_id)
            .and_then(|group| group.tabs.get(index))
            .cloned()
        else {
            return;
        };
        let restorable = closed.path.is_some()
            || matches!(
                closed.mode,
                ViewMode::Graph | ViewMode::Search | ViewMode::Terminal
            );
        // The tab's close button is a split pane's only close button: closing
        // its last tab closes the pane, as Desktop's does. The main area's sole
        // group keeps itself with an empty tab.
        let last_tab_in_split = self.model.groups.len() > 1
            && self
                .model
                .group(group_id)
                .is_some_and(|group| group.tabs.len() == 1);
        if last_tab_in_split {
            self.closed_tab_history.remember(index, closed, restorable);
            self.close_group(group_id, window, cx);
            return;
        }
        if !self.model.close(group_id, index) {
            return;
        }
        self.closed_tab_history.remember(index, closed, restorable);
        if let Some(tab) = self.model.active().and_then(|group| group.active()) {
            let path = tab.path.clone().unwrap_or_default();
            let text = tab
                .node
                .map_or_else(String::new, |node| document_text(&self.vault, node));
            self.active_editor().update(cx, |editor, cx| {
                editor.set_workspace_document(path, text, tab.mode, cx)
            });
            if tab.mode == ViewMode::Reading {
                self.refresh_reading(cx);
            } else {
                self.focus_editor(window, cx);
            }
        }
        cx.notify();
        self.publish_test_state();
        self.emit_workspace_state(cx);
    }

    pub(super) fn duplicate_tab(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let group_id = self.model.active_group;
        let active_node = self
            .model
            .active()
            .and_then(|group| group.active())
            .and_then(|tab| tab.node);
        self.store_editor_text(active_node, cx);
        let Some(group) = self.model.group_mut(group_id) else {
            return;
        };
        let Some(tab) = group.tabs.get(index).cloned() else {
            return;
        };
        let duplicate_index = index + 1;
        group.tabs.insert(duplicate_index, tab);
        group.active_tab = duplicate_index;
        self.sync_group_document(group_id, cx);
        if self
            .model
            .group(group_id)
            .and_then(|group| group.active())
            .is_some_and(|tab| tab.mode.is_editing())
        {
            if let Some(views) = self.group_views.get(&group_id) {
                let focus = views.editor.read(cx).focus_handle_ref().clone();
                window.focus(&focus, cx);
            }
        }
        cx.notify();
        self.publish_test_state();
        self.emit_workspace_state(cx);
    }

    pub(super) fn toggle_tab_pin(&mut self, index: usize, cx: &mut Context<Self>) {
        if self
            .model
            .toggle_tab_pin(self.model.active_group, index)
            .is_some()
        {
            cx.notify();
            self.publish_test_state();
            self.emit_workspace_state(cx);
        }
    }

    pub(super) fn close_tabs_except(
        &mut self,
        keep: impl Fn(usize, &tft_app::Tab) -> bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let group_id = self.model.active_group;
        let remove = self
            .model
            .active()
            .map(|group| {
                group
                    .tabs
                    .iter()
                    .enumerate()
                    .filter_map(|(index, tab)| (!keep(index, tab)).then_some(index))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if remove.is_empty() {
            return;
        }
        self.stash_group_view_state(group_id, cx);
        let closed = self
            .model
            .group(group_id)
            .map(|group| {
                remove
                    .iter()
                    .filter_map(|&index| group.tabs.get(index).cloned().map(|tab| (index, tab)))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        for (index, tab) in closed.into_iter().rev() {
            let restorable = tab.path.is_some()
                || matches!(
                    tab.mode,
                    ViewMode::Graph | ViewMode::Search | ViewMode::Terminal
                );
            self.closed_tab_history.remember(index, tab, restorable);
        }
        for index in remove.into_iter().rev() {
            self.model.close(group_id, index);
        }
        if let Some(tab) = self.model.active().and_then(|group| group.active()) {
            let path = tab.path.clone().unwrap_or_default();
            let text = tab
                .node
                .map_or_else(String::new, |node| document_text(&self.vault, node));
            self.active_editor().update(cx, |editor, cx| {
                editor.set_workspace_document(path, text, tab.mode, cx)
            });
            if tab.mode == ViewMode::Reading {
                self.refresh_reading(cx);
            } else {
                self.focus_editor(window, cx);
            }
        }
        cx.notify();
        self.publish_test_state();
        self.emit_workspace_state(cx);
    }

    pub(super) fn undo_close_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((index, tab)) = self.closed_tab_history.take_last() else {
            return;
        };
        let group_id = self.model.active_group;
        self.stash_group_view_state(group_id, cx);
        let Some(group) = self.model.group_mut(group_id) else {
            return;
        };
        let index = index.min(group.tabs.len());
        group.tabs.insert(index, tab);
        group.active_tab = index;
        self.sync_group_document(group_id, cx);
        let (mode, offset) = self
            .model
            .group(group_id)
            .and_then(|group| group.active())
            .map(|tab| {
                let offset = tab
                    .history
                    .get(tab.history_ix.saturating_sub(1))
                    .map_or(0, |entry| entry.offset);
                (tab.mode, offset)
            })
            .unwrap_or((ViewMode::default_editing(), 0));
        if mode.is_editing() {
            self.active_editor()
                .update(cx, |editor, cx| editor.reveal_offset(offset, cx));
            self.focus_editor(window, cx);
        } else if mode == ViewMode::Reading {
            self.active_reading()
                .update(cx, |reader, cx| reader.scroll_to_offset(offset, cx));
        }
        cx.notify();
        self.publish_test_state();
        self.emit_workspace_state(cx);
    }

    pub(super) fn new_tab(&mut self, cx: &mut Context<Self>) {
        self.stash_group_view_state(self.model.active_group, cx);
        if self.model.new_tab(ViewMode::default_editing()).is_none() {
            return;
        }
        self.active_editor()
            .update(cx, |editor, cx| editor.set_text("", String::new(), cx));
        cx.notify();
        self.publish_test_state();
        self.emit_workspace_state(cx);
    }

    pub(super) fn split_active_group(
        &mut self,
        direction: SplitDirection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let source = self.model.active_group;
        let Some(_) = self.model.active().and_then(|group| group.active()) else {
            return;
        };
        self.stash_group_view_state(source, cx);
        let Some(group_id) = self.model.split_with_active_tab(source, direction, true) else {
            return;
        };
        let Some(tab) = self
            .model
            .group(group_id)
            .and_then(|group| group.active())
            .cloned()
        else {
            return;
        };
        self.create_split_group_views(group_id, tab, window, cx);
    }

    pub(super) fn create_split_group_views(
        &mut self,
        group_id: u64,
        tab: Tab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let editor = cx.new(|cx| Editor::new(window, cx));
        self.install_embed_source(&editor, cx);
        let reading = cx.new(ReadingView::new);
        let pdf = cx.new(PdfView::new);
        let path = tab.path.clone().unwrap_or_default();
        let text = tab
            .node
            .map_or_else(String::new, |node| document_text(&self.vault, node));
        editor.update(cx, |editor, cx| {
            editor.set_workspace_document(path.clone(), text.clone(), tab.mode, cx)
        });
        if tab.mode == ViewMode::Reading {
            if tab.node.is_some() {
                let source = VaultEmbedSource::new(&self.vault);
                let model =
                    reading::build_with(&path, &text, &source, reading::BuildOptions::default());
                reading.update(cx, |reader, cx| reader.set_note(Some(path), model, cx));
            }
        }
        self.register_group_views(group_id, editor.clone(), reading, pdf, cx);
        if let Some(node) = tab.node {
            if matches!(
                self.vault.node(node).map(|node| &node.kind),
                Some(NodeKind::File(meta)) if meta.kind == tft_formats::FileKind::Pdf
            ) {
                self.load_pdf(node, cx);
            }
        }
        if tab.mode.is_editing() {
            let focus = editor.read(cx).focus_handle_ref().clone();
            window.focus(&focus, cx);
        }
        cx.notify();
        self.publish_test_state();
        self.emit_workspace_state(cx);
    }

    pub(super) fn activate_group(&mut self, group_id: u64, cx: &mut Context<Self>) {
        if self.model.active_group == group_id {
            return;
        }
        self.stash_group_view_state(self.model.active_group, cx);
        if !self.model.activate_group(group_id) {
            return;
        }
        self.recent_group_order.retain(|group| *group != group_id);
        self.recent_group_order.insert(0, group_id);
        self.emit_workspace_state(cx);
        self.publish_test_state();
        cx.notify();
    }

    pub(super) fn close_active_group(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let group_id = self.model.active_group;
        self.close_group(group_id, window, cx);
    }

    pub(super) fn close_group(
        &mut self,
        group_id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.model.close_group(group_id) {
            return;
        }
        self.group_views.remove(&group_id);
        self.group_subscriptions.remove(&group_id);
        let focus = self.active_editor().read(cx).focus_handle_ref().clone();
        window.focus(&focus, cx);
        cx.notify();
        self.publish_test_state();
        self.emit_workspace_state(cx);
    }
}
