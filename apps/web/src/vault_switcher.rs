use super::*;

impl WebWorkspace {
    pub(super) fn render_vault_popover(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        if !self.vault_menu_open {
            return None;
        }
        let current = tft_shared_ui::component::controls::menu_item_with_enabled(
            "web-vault-current",
            0,
            None,
            self.vault_name.clone(),
            true,
            true,
            theme,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.vault_menu_open = false;
            cx.notify();
        }));
        let choose = tft_shared_ui::component::controls::menu_item(
            "web-vault-choose-folder",
            1,
            Some("folder-plus"),
            "Choose Drive folder…",
            false,
            theme,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.vault_menu_open = false;
            cx.emit(WebWorkspaceEvent::ChooseVaultRequested);
        }));
        Some(tft_shared_ui::specific::workspace::workspace_vault_popover(
            "web-vault-popover",
            theme,
            vec![
                current.into_any_element(),
                tft_shared_ui::component::controls::menu_separator(theme).into_any_element(),
                choose.into_any_element(),
            ],
        ))
    }
}
