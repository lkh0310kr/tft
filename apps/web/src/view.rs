use super::*;

impl WebWorkspace {
    pub(super) fn navigate_history(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.stash_group_view_state(self.state.model.active_group, cx);
        let entry = if forward {
            self.state.model.forward(self.state.model.active_group)
        } else {
            self.state.model.back(self.state.model.active_group)
        };
        let Some(entry) = entry else {
            return;
        };
        let Some(_node) = entry.node else {
            return;
        };
        let group_id = self.state.model.active_group;
        self.sync_group_document(group_id, cx);
        self.active_editor()
            .update(cx, |editor, cx| editor.reveal_offset(entry.offset, cx));
        self.focus_active_tab(window, cx);
        cx.notify();
        self.publish_test_state();
        self.emit_workspace_state(cx);
    }
}
