//! Runtime enable/disable for feature plugins.

use std::sync::Arc;

use gpui::Context;

use super::{PaneKind, Tab, VaultState, Workspace};
use crate::settings::PluginSetting;

/// One boolean per plugin, beside the vault's other settings.
const PLUGINS_FILE: &str = ".tft/plugins.json";

impl Workspace {
    /// Turns a plugin on or off and persists the choice when a vault is open.
    pub fn set_plugin_enabled(&mut self, id: &str, enabled: bool, cx: &mut Context<Self>) {
        self.apply_plugin_enabled(id, enabled, cx);
        self.save_plugin_settings(cx);
    }

    /// Pushes the current on/off set into the Settings list.
    pub(super) fn sync_plugin_settings(&self, cx: &mut Context<Self>) {
        let list: Vec<PluginSetting> = self
            .plugins
            .iter()
            .map(|plugin| PluginSetting {
                id: plugin.id,
                name: plugin.name.into(),
                description: plugin.description.into(),
                enabled: self.plugins.is_enabled(plugin.id),
            })
            .collect();
        self.settings_state.set_plugins(list, cx);
    }

    pub(super) fn apply_plugin_enabled(&mut self, id: &str, enabled: bool, cx: &mut Context<Self>) {
        if self.plugins.is_enabled(id) == enabled {
            return;
        }
        let Some(plugin) = self.plugins.get(id).copied() else {
            return;
        };
        self.plugins.set_enabled(id, enabled);
        if enabled {
            (plugin.install)(&mut self.panes, cx);
        } else {
            let active_changed = self.blank_plugin_tabs(plugin);
            for kind in plugin.panes {
                self.panes.remove_kind(*kind);
            }
            if active_changed {
                self.load_tab(cx);
            }
        }
        self.sync_plugin_settings(cx);
        cx.notify();
    }

    /// Replaces tabs showing the disabled plugin with empty tabs.
    fn blank_plugin_tabs(&mut self, plugin: crate::plugin::Plugin) -> bool {
        let mut active_changed = false;
        for (ix, tab) in self.active_group_state.tabs.iter_mut().enumerate() {
            if plugin.owns_tab(tab) {
                let id = tab.id;
                *tab = Tab::empty(PaneKind::EDITOR);
                tab.id = id;
                if ix == self.active_group_state.active_tab {
                    active_changed = true;
                }
            }
        }
        for group in self.groups.iter_mut() {
            for tab in group.state.tabs.iter_mut() {
                if plugin.owns_tab(tab) {
                    let id = tab.id;
                    *tab = Tab::empty(PaneKind::EDITOR);
                    tab.id = id;
                }
            }
        }
        active_changed
    }

    /// Reads `.tft/plugins.json` and applies every difference.
    pub(super) fn load_plugin_settings(&mut self, state: &Arc<VaultState>, cx: &mut Context<Self>) {
        let value = state
            .vault()
            .read_text(PLUGINS_FILE)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or(serde_json::Value::Null);
        let updates: Vec<(&'static str, bool)> = self
            .plugins
            .iter()
            .filter_map(|plugin| {
                value
                    .get(plugin.id)
                    .and_then(serde_json::Value::as_bool)
                    .map(|enabled| (plugin.id, enabled))
            })
            .collect();
        for (id, enabled) in updates {
            self.apply_plugin_enabled(id, enabled, cx);
        }
        self.sync_plugin_settings(cx);
    }

    /// Writes the current on/off set. A session without a vault keeps it
    /// in memory only.
    pub(super) fn save_plugin_settings(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.vault_session.state.clone() else {
            return;
        };
        let value = serde_json::Value::Object(self.plugins.snapshot());
        let text = match serde_json::to_string_pretty(&value) {
            Ok(text) => text,
            Err(err) => {
                self.report(format!("plugins.json could not be written: {err}"), cx);
                return;
            }
        };
        let result = {
            let vault = state.vault();
            vault.write_bytes(PLUGINS_FILE, text.as_bytes())
        };
        if let Err(err) = result {
            self.report(format!("plugins.json could not be written: {err}"), cx);
        }
    }
}
