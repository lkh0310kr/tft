use super::*;
use tft_app::PaneKind;

impl WebWorkspace {
    pub(super) fn activate_tab(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(group) = self.state.model.active() else {
            return;
        };
        if index >= group.tabs.len() || index == group.active_tab {
            return;
        }
        self.hide_file_preview(cx);
        let group_id = self.state.model.active_group;
        self.stash_group_view_state(group_id, cx);
        self.state.model.activate_tab(group_id, index);
        self.sync_group_document(group_id, cx);
        self.focus_active_tab(window, cx);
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
        let Some(group) = self.state.model.active_mut() else {
            return;
        };
        let Some(_active) = tft_app::workspace::move_tab_to_boundary(
            &mut group.tabs,
            &mut group.active_tab,
            source,
            boundary,
        ) else {
            return;
        };
        self.sync_group_document(group_id, cx);
        self.focus_active_tab(window, cx);
        cx.notify();
        self.publish_test_state();
        self.emit_workspace_state(cx);
    }

    pub(super) fn store_group_editor_text(&mut self, group_id: u64, cx: &App) {
        let Some((node, contents)) = self.state.model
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
        let Some((node, path, mode)) = self.state.model.group(group_id).and_then(|group| {
            group
                .active()
                .map(|tab| (tab.node, tab.path.clone(), tab.mode))
        }) else {
            return;
        };
        self.store_group_editor_text(group_id, cx);
        let offset = self.document_view_offset(group_id, cx);
        let view_state = self.group_views.get(&group_id).map(|views| {
            let editor = views.editor.read(cx);
            let mut state = editor.view_state();
            state["path"] = serde_json::Value::String(path.clone().unwrap_or_default());
            if let Some(record) = editor.fold_record() {
                if let Ok(value) = serde_json::to_value(record) {
                    state["folds"] = value;
                }
            }
            state
        });
        if let Some(tab) = self.state.model
            .group_mut(group_id)
            .and_then(|group| group.active_mut())
        {
            if let Some(state) = view_state {
                tab.view_state = Some(state);
            }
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

    pub(super) fn sync_group_document(&mut self, group_id: u64, cx: &mut Context<Self>) {
        let Some((node, path, _mode)) = self.state.model.group(group_id).and_then(|group| {
            group
                .active()
                .map(|tab| (tab.node, tab.path.clone(), tab.mode))
        }) else {
            return;
        };
        let path = path.unwrap_or_default();
        // A split or a restored history entry can expose a tab that was never
        // active, so its lazy body or media has not been requested yet.
        if let Some(node) = node {
            if let Some(NodeKind::File(meta)) = self.vault.node(node).map(|entry| &entry.kind) {
                match tft_app::file_actions::document_activation(meta.kind) {
                    tft_app::file_actions::DocumentActivation::Text => {
                        if !path.is_empty() && !self.has_text(node) {
                            self.request_note_text(node, &path, cx);
                        }
                    }
                    tft_app::file_actions::DocumentActivation::Media => {
                        self.load_image_preview(node, cx);
                    }
                    tft_app::file_actions::DocumentActivation::Pdf => self.load_pdf(node, cx),
                    _ => {}
                }
            }
        }
        let contents = node.map_or_else(String::new, |node| document_text(&self.vault, node));
        let view_state = self.state.model
            .group(group_id)
            .and_then(|group| group.active())
            .and_then(|tab| tab.view_state.clone());
        let Some(views) = self.group_views.get(&group_id) else {
            return;
        };
        views.editor.update(cx, |editor, cx| {
            editor.set_workspace_document(path.clone(), contents.clone(), cx);
            if let Some(state) = view_state.as_ref() {
                let same_document =
                    state.get("path").and_then(serde_json::Value::as_str) == Some(path.as_str());
                if same_document {
                    editor.restore_view_state(state, cx);
                    if let Some(record) = state
                        .get("folds")
                        .and_then(|value| serde_json::from_value(value.clone()).ok())
                    {
                        editor.set_fold_record(&record, cx);
                    }
                }
            }
        });
    }

    pub(super) fn tab_drag_over_group(
        &mut self,
        group_id: u64,
        bounds: Bounds<Pixels>,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let next = if bounds.contains(&position) {
            Some((
                group_id,
                tft_shared_ui::specific::workspace::WorkspaceDropZone::at(bounds, position),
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
            .unwrap_or(tft_shared_ui::specific::workspace::WorkspaceDropZone::Center);
        self.tab_drop_boundary = None;
        match zone.split() {
            None => {
                let boundary = self.state.model.group(target).map_or(0, |group| group.tabs.len());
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
        if !tft_app::workspace::workspace_can_split(self.state.model.groups.len()) {
            return;
        }
        let source = drag.source.group_id;
        self.stash_group_view_state(source, cx);
        self.stash_group_view_state(target, cx);
        let Some((new_group, tab)) =
            self.state.model
                .split_with_tab(source, drag.source.tab_index, target, direction, after)
        else {
            return;
        };
        if self.state.model.group(source).is_none() {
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
            self.state.model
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
        self.focus_active_tab(window, cx);
        cx.notify();
        self.publish_test_state();
        self.emit_workspace_state(cx);
    }

    pub(super) fn close_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let group_id = self.state.model.active_group;
        self.stash_group_view_state(group_id, cx);
        let Some(tab) = self.state.model
            .group(group_id)
            .and_then(|group| group.tabs.get(index))
        else {
            return;
        };
        let tool = plugins::spec(tab.mode).is_some_and(|spec| spec.tool);
        let facts = tft_app::tab_lifecycle::CloseTabFacts {
            group_count: self.state.model.groups.len(),
            popout: false,
            default_mode: PaneKind::EDITOR,
        };
        let outcome = {
            let state = &mut self.state;
            let Some(group) = state.model.group_mut(group_id) else {
                return;
            };
            tft_app::tab_lifecycle::close_tab(
                group,
                &mut state.closed_tabs,
                index,
                tft_app::tab_lifecycle::CloseTabRequest::Close,
                tool,
                facts,
            )
        };
        match outcome {
            tft_app::tab_lifecycle::CloseTabOutcome::Ignored => return,
            tft_app::tab_lifecycle::CloseTabOutcome::PinToggled { .. } => return,
            tft_app::tab_lifecycle::CloseTabOutcome::Closed { decision, .. } => {
                if decision == tft_app::tab_lifecycle::CloseTabDecision::CloseGroup {
                    self.close_group(group_id, false, window, cx);
                    return;
                }
            }
        }
        self.sync_group_document(group_id, cx);
        self.focus_active_tab(window, cx);
        cx.notify();
        self.publish_test_state();
        self.emit_workspace_state(cx);
    }

    pub(super) fn toggle_tab_pin(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.state.model
            .toggle_tab_pin(self.state.model.active_group, index)
            .is_some()
        {
            cx.notify();
            self.publish_test_state();
            self.emit_workspace_state(cx);
        }
    }

    pub(super) fn close_tabs(
        &mut self,
        action: tft_app::TabCloseAction,
        selected: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let group_id = self.state.model.active_group;
        self.stash_group_view_state(group_id, cx);
        let facts = tft_app::tab_lifecycle::CloseTabFacts {
            group_count: self.state.model.groups.len(),
            popout: false,
            default_mode: PaneKind::EDITOR,
        };
        let outcome = {
            let state = &mut self.state;
            let Some(group) = state.model.group_mut(group_id) else {
                return;
            };
            tft_app::tab_lifecycle::close_tabs(
                group,
                &mut state.closed_tabs,
                action,
                selected,
                |tab| plugins::spec(tab.mode).is_some_and(|spec| spec.tool),
                facts,
            )
        };
        if outcome.closed.is_empty() {
            return;
        }
        if outcome.decision == Some(tft_app::tab_lifecycle::CloseTabDecision::CloseGroup) {
            self.close_group(group_id, false, window, cx);
            return;
        }
        self.sync_group_document(group_id, cx);
        self.focus_active_tab(window, cx);
        cx.notify();
        self.publish_test_state();
        self.emit_workspace_state(cx);
    }

    pub(super) fn new_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let group_id = self.state.model.active_group;
        self.stash_group_view_state(group_id, cx);
        if self.state.model.new_tab(PaneKind::EDITOR).is_none() {
            return;
        }
        self.sync_group_document(group_id, cx);
        self.focus_active_tab(window, cx);
        cx.notify();
        self.publish_test_state();
        self.emit_workspace_state(cx);
    }

    /// "Open to the right": a fresh tab in a new split, with no history, as
    /// Desktop's `split_beside(Some(path))` leaves it.
    pub(super) fn open_to_right(
        &mut self,
        node: NodeId,
        path: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !tft_app::workspace::workspace_can_split(self.state.model.groups.len()) {
            return;
        }
        self.split_active_group(SplitDirection::Vertical, window, cx);
        let group_id = self.state.model.active_group;
        let is_markdown = self.is_markdown_node(Some(node));
        let mode =
            tft_app::workspace::plan_document_open(is_markdown, false, false, false, None, &path)
                .mode;
        let tab = tft_app::workspace::fresh_tab(path, mode, Some(node));
        let Some(group) = self.state.model.group_mut(group_id) else {
            return;
        };
        group.tabs = vec![tab];
        group.active_tab = 0;
        self.sync_group_document(group_id, cx);
        self.focus_active_tab(window, cx);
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
        let source = self.state.model.active_group;
        if !tft_app::workspace::workspace_can_split(self.state.model.groups.len()) {
            return;
        }
        let Some(_) = self.state.model.active().and_then(|group| group.active()) else {
            return;
        };
        self.stash_group_view_state(source, cx);
        let Some(group_id) = self.state.model.split_with_active_tab(source, direction, true) else {
            return;
        };
        // The copy carries the path but no node; resolve it against Web's
        // lazy vault so the split's editor sees the note body instead of an
        // empty placeholder.
        if let Some(path) = self
            .state
            .model
            .group(group_id)
            .and_then(|group| group.active())
            .and_then(|tab| tab.path.clone())
        {
            if let Ok(node) = self.vault.lookup(&path) {
                if let Some(active) = self
                    .state
                    .model
                    .group_mut(group_id)
                    .and_then(|group| group.active_mut())
                {
                    active.bind_node(node);
                }
            }
        }
        let Some(tab) = self.state.model
            .group(group_id)
            .and_then(|group| group.active())
            .cloned()
        else {
            return;
        };
        self.state.recent_groups.activate(group_id);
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
        let pdf = cx.new(PdfView::new);
        let path = tab.path.clone().unwrap_or_default();
        let text = tab
            .node
            .map_or_else(String::new, |node| document_text(&self.vault, node));
        editor.update(cx, |editor, cx| {
            editor.set_workspace_document(path.clone(), text.clone(), cx);
        });
        let settings =
            tft_app::editor_settings::EditorSettings::default_for(self.property_types.clone());
        tft_app::editor_settings::apply(&editor, &settings, cx);
        self.register_group_views(group_id, editor.clone(), pdf, window, cx);
        if let Some(node) = tab.node {
            if matches!(
                self.vault.node(node).map(|node| &node.kind),
                Some(NodeKind::File(meta)) if meta.kind == tft_formats::FileKind::Pdf
            ) {
                self.load_pdf(node, cx);
            }
        }
        self.sync_group_document(group_id, cx);
        self.focus_active_tab(window, cx);
        cx.notify();
        self.publish_test_state();
        self.emit_workspace_state(cx);
    }

    pub(super) fn activate_group(&mut self, group_id: u64, cx: &mut Context<Self>) {
        if self.state.model.active_group == group_id {
            return;
        }
        self.stash_group_view_state(self.state.model.active_group, cx);
        if !self.state.model.activate_group(group_id) {
            return;
        }
        self.state.recent_groups.activate(group_id);
        self.emit_workspace_state(cx);
        self.publish_test_state();
        cx.notify();
    }

    /// Applies a shared workspace intent after recording the active tab's
    /// view state, then runs the host effects it returned.
    pub(super) fn apply_workspace_intent(
        &mut self,
        intent: tft_app::workspace_session::WorkspaceIntent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.stash_group_view_state(self.state.model.active_group, cx);
        let effects = tft_app::workspace_session::apply(&mut self.state, intent);
        self.apply_workspace_effects(effects, window, cx);
    }

    pub(super) fn apply_workspace_effects(
        &mut self,
        effects: Vec<tft_app::workspace_session::WorkspaceEffect>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for effect in effects {
            match effect {
                tft_app::workspace_session::WorkspaceEffect::SyncGroup(group) => {
                    self.sync_group_document(group, cx)
                }
                tft_app::workspace_session::WorkspaceEffect::FocusActiveTab => {
                    self.focus_active_tab(window, cx)
                }
                tft_app::workspace_session::WorkspaceEffect::Notify => cx.notify(),
                tft_app::workspace_session::WorkspaceEffect::PublishState => {
                    self.publish_test_state()
                }
                tft_app::workspace_session::WorkspaceEffect::EmitState => {
                    self.emit_workspace_state(cx)
                }
            }
        }
    }

    pub(super) fn run_tab_command(
        &mut self,
        command: tft_app::workspace::TabCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use tft_app::workspace::TabCommand;
        match command {
            TabCommand::NewTab => self.apply_workspace_intent(
                tft_app::workspace_session::WorkspaceIntent::NewTab(PaneKind::EDITOR),
                window,
                cx,
            ),
            TabCommand::Close => {
                let index = self.state.model.active().map(|group| group.active_tab);
                if let Some(index) = index {
                    let pinned = self.state.model
                        .active()
                        .and_then(|group| group.tabs.get(index))
                        .is_some_and(|tab| tab.pinned);
                    if pinned {
                        self.toggle_tab_pin(index, cx);
                    } else {
                        self.close_tab(index, window, cx);
                    }
                }
            }
            TabCommand::CloseOthers => {
                let active_index = self.state.model.active().map(|group| group.active_tab);
                if let Some(selected) = active_index {
                    self.close_tabs(
                        tft_app::TabCloseAction::Others,
                        selected,
                        window,
                        cx,
                    );
                }
            }
            TabCommand::CloseGroup => self.close_active_group(window, cx),
            TabCommand::UndoClose => self.undo_close_tab(window, cx),
            TabCommand::TogglePin => {
                let index = self.state.model.active().map(|group| group.active_tab);
                if let Some(index) = index {
                    self.toggle_tab_pin(index, cx);
                }
            }
            TabCommand::Next => self.apply_workspace_intent(
                tft_app::workspace_session::WorkspaceIntent::NextTab,
                window,
                cx,
            ),
            TabCommand::Previous => self.apply_workspace_intent(
                tft_app::workspace_session::WorkspaceIntent::PreviousTab,
                window,
                cx,
            ),
            TabCommand::Goto(index) => self.apply_workspace_intent(
                tft_app::workspace_session::WorkspaceIntent::GotoTab(index),
                window,
                cx,
            ),
            TabCommand::SplitVertical => {
                self.split_active_group(SplitDirection::Vertical, window, cx)
            }
            TabCommand::SplitHorizontal => {
                self.split_active_group(SplitDirection::Horizontal, window, cx)
            }
        }
    }

    pub(super) fn close_active_group(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let group_id = self.state.model.active_group;
        self.close_group(group_id, true, window, cx);
    }

    pub(super) fn close_group(
        &mut self,
        group_id: u64,
        remember: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.stash_group_view_state(group_id, cx);
        let last_group = self.state.model.groups.len() <= 1;
        let was_active = self.state.model.active_group == group_id;
        let closed = if last_group {
            let Some(group) = self.state.model.group_mut(group_id) else {
                return;
            };
            group.drain_tabs()
        } else {
            let Some(closed) = self.state.model.take_group(group_id) else {
                return;
            };
            self.state.recent_groups.remove(group_id);
            self.group_views.remove(&group_id);
            self.group_subscriptions.remove(&group_id);
            closed
        };
        if remember {
            for tft_app::ClosedTab { index, tab } in closed.into_iter().rev() {
                let tool = plugins::spec(tab.mode).is_some_and(|spec| spec.tool);
                self.state.closed_tabs.remember_tab(index, tab, tool);
            }
        }
        if last_group {
            if let Some(group) = self.state.model.group_mut(group_id) {
                group.tabs.push(Tab::empty(PaneKind::EDITOR));
                group.active_tab = 0;
            }
        } else if was_active {
            // Desktop hands the keyboard to the most recently used surviving
            // group, not the first one the layout walks to.
            let next = tft_app::tab_lifecycle::next_active_group(
                &self.state.recent_groups,
                |id| self.state.model.group(id).is_some(),
            );
            if let Some(next) = next {
                self.state.model.activate_group(next);
                self.state.recent_groups.activate(next);
            }
        }
        let active_group = self.state.model.active_group;
        self.sync_group_document(active_group, cx);
        self.focus_active_tab(window, cx);
        cx.notify();
        self.publish_test_state();
        self.emit_workspace_state(cx);
    }

    /// `workspace:undo-close-pane`: the most recently closed tab, at its old
    /// index in the active group, as Desktop restores it.
    pub(super) fn undo_close_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let group_id = self.state.model.active_group;
        self.stash_group_view_state(group_id, cx);
        let restored = {
            let state = &mut self.state;
            let Some(group) = state.model.group_mut(group_id) else {
                return;
            };
            tft_app::tab_lifecycle::undo_close(group, &mut state.closed_tabs)
        };
        if restored.is_none() {
            return;
        }
        self.sync_group_document(group_id, cx);
        self.focus_active_tab(window, cx);
        cx.notify();
        self.publish_test_state();
        self.emit_workspace_state(cx);
    }
}
