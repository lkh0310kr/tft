use super::*;

impl WebWorkspace {
    pub(super) fn focus_editor(&self, window: &mut Window, cx: &mut App) {
        let focus = self.active_editor().read(cx).focus_handle_ref().clone();
        window.focus(&focus, cx);
    }

    pub(super) fn tree_focus_index(&self) -> Option<usize> {
        let key = self.tree_focused_key.as_deref()?;
        self.tree.rows().position(|row| row.key == key)
    }

}
