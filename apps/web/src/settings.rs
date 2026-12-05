use super::*;

impl WebWorkspace {
    pub(super) fn set_appearance(
        &mut self,
        appearance: tft_formats::config::AppearanceConfig,
        cx: &mut Context<Self>,
    ) {
        self.appearance = appearance.clone();
        cx.set_global(tft_app::appearance::theme_from_config(
            &appearance,
            tft_drive_web::system_is_dark(),
        ));
        cx.emit(WebWorkspaceEvent::AppearanceConfigChanged(appearance));
        cx.notify();
    }

    pub(super) fn set_always_update_links(&mut self, always: bool, cx: &mut Context<Self>) {
        self.app_config.always_update_links = Some(always);
        cx.emit(WebWorkspaceEvent::AppConfigChanged(self.app_config.clone()));
        cx.notify();
    }
}
