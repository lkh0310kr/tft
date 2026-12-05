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

    pub(super) fn settings_rows(&self) -> Vec<tft_shared_ui::component::settings::SettingsRow> {
        use tft_shared_ui::component::settings::{
            SettingsChoice, SettingsRow, SettingsToggle,
        };
        let mut rows = vec![SettingsRow::Heading("Appearance".into())];
        rows.extend(
            tft_app::settings::rows(
                &self.appearance,
                &self.app_config,
                &self.page_preview_config,
            )
            .into_iter()
            .map(|row| match row {
                tft_app::settings::SettingRow::Choice { choice, selected } => {
                    SettingsRow::Choice(SettingsChoice {
                        key: choice.key,
                        name: choice.name.into(),
                        desc: choice.desc.into(),
                        options: choice
                            .options
                            .iter()
                            .map(|(label, _)| SharedString::from(*label))
                            .collect(),
                        selected,
                        open: self.settings_menu == Some(choice.key),
                    })
                }
                tft_app::settings::SettingRow::Toggle { toggle, on } => {
                    SettingsRow::Toggle(SettingsToggle {
                        key: toggle.key,
                        name: toggle.name.into(),
                        desc: toggle.desc.into(),
                        on,
                    })
                }
            }),
        );
        rows
    }

    pub(super) fn handle_settings_event(
        &mut self,
        event: tft_shared_ui::component::settings::SettingsEvent,
        _window: &Window,
        cx: &mut Context<Self>,
    ) {
        use tft_shared_ui::component::settings::SettingsEvent;
        match event {
            SettingsEvent::OpenChoice(key) => {
                // A click with a dropdown open is spent closing it.
                if self.settings_menu.take().is_some() {
                    cx.notify();
                    return;
                }
                self.settings_menu = Some(key);
            }
            SettingsEvent::PickChoice(key, option) => {
                self.settings_menu = None;
                if key == tft_app::settings::BASE_COLOR_SCHEME.key {
                    let mut appearance = self.appearance.clone();
                    let value = tft_app::settings::BASE_COLOR_SCHEME.value(option);
                    appearance.theme = if value == "system" {
                        None
                    } else {
                        Some(value.to_owned())
                    };
                    self.set_appearance(appearance, cx);
                }
            }
            SettingsEvent::Toggle(key, on) => {
                if self.settings_menu.take().is_some() {
                    cx.notify();
                    return;
                }
                if key == tft_app::settings::ALWAYS_UPDATE_LINKS.key {
                    self.set_always_update_links(on, cx);
                } else if let Some(toggle) = tft_app::settings::PAGE_PREVIEW_TOGGLES
                    .iter()
                    .find(|toggle| toggle.key == key)
                    .copied()
                {
                    toggle.set_preview(&mut self.page_preview_config, on);
                    cx.emit(WebWorkspaceEvent::PagePreviewConfigChanged(
                        self.page_preview_config.clone(),
                    ));
                }
            }
        }
        cx.notify();
    }

    pub(super) fn set_always_update_links(&mut self, always: bool, cx: &mut Context<Self>) {
        self.app_config.always_update_links = Some(always);
        cx.emit(WebWorkspaceEvent::AppConfigChanged(self.app_config.clone()));
        cx.notify();
    }
}
