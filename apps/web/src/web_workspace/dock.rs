use super::*;

impl WebWorkspace {
    pub(super) fn set_left_dock_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        self.model.dock.set_visible(visible);
        cx.notify();
        self.publish_test_state();
        self.emit_workspace_state(cx);
    }

    pub(super) fn toggle_left_dock(&mut self, cx: &mut Context<Self>) {
        self.model.dock.toggle();
        self.narrow_dock_open = self.model.dock.visible;
        cx.notify();
        self.publish_test_state();
        self.emit_workspace_state(cx);
    }

}
