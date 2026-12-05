use super::*;

impl WebWorkspace {
    pub(super) fn set_sidebar_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        self.model.sidebar.set_visible(visible);
        cx.notify();
        self.publish_test_state();
        self.emit_workspace_state(cx);
    }

    pub(super) fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.model.sidebar.toggle();
        self.narrow_sidebar_open = self.model.sidebar.visible;
        cx.notify();
        self.publish_test_state();
        self.emit_workspace_state(cx);
    }
}
