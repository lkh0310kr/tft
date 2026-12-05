use super::*;
use tft_app::PaneKind;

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
        if mode != PaneKind::GRAPH {
            return;
        }
        if self.radial_tree_active.remove(&group_id) {
            cx.notify();
            return;
        }
        self.activate_group(group_id, cx);
        if !self.radial_trees.contains_key(&group_id) {
            RADIAL_TREE_FONTS_REGISTERED.get_or_init(|| {
                tft_radial_tree_plugin::register_fonts(window.text_system());
            });
            let folders = self.vault.folders();
            let files = self.vault.files();
            let (data, paths) = tft_file_tree::radial_tree_data(&self.vault_name, &folders, &files);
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
            editor.set_workspace_document(entry.path, text, cx);
            editor.reveal_offset(entry.offset, cx);
        });
        if mode.is_editing() {
            self.focus_editor(window, cx);
        } else {
            self.refresh_document_view(cx);
            self.active_document_view()
                .update(cx, |reader, cx| reader.scroll_to_offset(entry.offset, cx));
        }
        cx.notify();
        self.publish_test_state();
        self.emit_workspace_state(cx);
    }

    pub(super) fn refresh_document_view(&mut self, cx: &mut Context<Self>) {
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
        let model = document_render::build_with(
            &path,
            &contents,
            &source,
            document_render::BuildOptions::default(),
        );
        self.active_document_view()
            .update(cx, |reader, cx| reader.set_note(Some(path), model, cx));
        self.publish_test_state();
    }

    pub(super) fn toggle_task(
        &mut self,
        path: &str,
        marker: document_render::TaskMarker,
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
            self.refresh_document_view(cx);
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
            self.refresh_document_view(cx);
            cx.notify();
        }
    }
}
