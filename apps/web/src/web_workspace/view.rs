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
        let text = document_text(&self.vault, node);
        self.active_editor().update(cx, |editor, cx| {
            editor.set_workspace_document(entry.path, text, cx);
            editor.reveal_offset(entry.offset, cx);
        });
        self.focus_editor(window, cx);
        cx.notify();
        self.publish_test_state();
        self.emit_workspace_state(cx);
    }
}
