use super::*;

impl WebWorkspace {
    /// Shows a transient message in the workspace's bottom-right stack.
    /// The same message renews the one already up, as Desktop's notices do.
    pub(super) fn report(&mut self, message: impl Into<SharedString>, cx: &mut Context<Self>) {
        let id = self.feedback.notices.push(message.into(), None);
        tft_app::notices::schedule_expiry(cx, move |this, _| {
            this.feedback.notices.expire(id);
        });
        cx.notify();
    }
}
