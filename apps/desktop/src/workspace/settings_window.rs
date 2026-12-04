//! Workspace ownership and lifecycle for the Desktop Settings panel.

use super::{VaultState, Workspace};
use crate::settings::{PluginSetting, SettingsView};
use gpui::{Context, Entity, Window};
use std::sync::Arc;

/// Settings view entity.
pub(super) struct SettingsWindowState {
    view: Entity<SettingsView>,
}

impl SettingsWindowState {
    pub(super) fn new(view: Entity<SettingsView>) -> Self {
        Self { view }
    }

    pub(super) fn set_vault_state(&self, state: Arc<VaultState>, cx: &mut Context<Workspace>) {
        self.view
            .update(cx, |settings, cx| settings.set_state(state, cx));
    }

    pub(super) fn set_plugins(&self, plugins: Vec<PluginSetting>, cx: &mut Context<Workspace>) {
        self.view
            .update(cx, |settings, cx| settings.set_plugins(plugins, cx));
    }
}

impl Workspace {
    /// Opens a Settings dropdown's options, for `--menu`.
    pub fn open_settings_menu(&mut self, key: &str, cx: &mut Context<Self>) {
        self.settings_state
            .view
            .update(cx, |s, cx| s.open_menu(key, cx));
    }

    /// The former Settings button now opens the color scheme choices.
    pub fn open_settings_menu_from_button(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.open_theme_menu(cx);
    }
}
