use super::*;

impl WebWorkspace {
    /// Shows a transient message in the workspace's bottom-right stack.
    /// The same message renews the one already up, as Desktop's notices do.
    pub(super) fn report(&mut self, message: impl Into<SharedString>, cx: &mut Context<Self>) {
        let id = self.feedback.notices.push(message.into(), None);
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(tft_app::notices::NOTICE_LIFETIME)
                .await;
            this.update(cx, |this, cx| {
                this.feedback.notices.expire(id);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }
}
