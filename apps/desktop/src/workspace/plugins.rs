//! Per-vault enablement for feature plugins: `.tft/plugins.json` can turn
//! a plugin off before its panes and commands are needed.

use std::sync::Arc;

use gpui::Context;

use super::{PaneKind, Tab, VaultState, Workspace};

/// One boolean per plugin, beside the vault's other settings.
const PLUGINS_FILE: &str = ".tft/plugins.json";

impl Workspace {
    pub(super) fn apply_plugin_enabled(&mut self, id: &str, enabled: bool, cx: &mut Context<Self>) {
        if self.plugins.is_enabled(id) == enabled {
            return;
        }
        if self.plugins.get(id).is_none() {
            return;
        }
        self.plugins.set_enabled(id, enabled);
        if enabled {
            self.plugins
                .install_one(id, &mut self.panes, &mut self.command_table, cx);
        } else {
            let active_changed = self.blank_plugin_tabs(id);
            let kinds = self.plugins.panes(id).to_vec();
            for kind in kinds {
                self.panes.remove_kind(kind);
            }
            if active_changed {
                self.load_tab(cx);
            }
        }
        cx.notify();
    }

    /// Replaces tabs showing the disabled plugin with empty tabs.
    fn blank_plugin_tabs(&mut self, id: &str) -> bool {
        let mut active_changed = false;
        for (ix, tab) in self.active_group_state.tabs.iter_mut().enumerate() {
            if self.plugins.owns_tab(id, tab) {
                let tab_id = tab.id;
                *tab = Tab::empty(PaneKind::EDITOR);
                tab.id = tab_id;
                if ix == self.active_group_state.active_tab {
                    active_changed = true;
                }
            }
        }
        for group in self.groups.iter_mut() {
            for tab in group.state.tabs.iter_mut() {
                if self.plugins.owns_tab(id, tab) {
                    let tab_id = tab.id;
                    *tab = Tab::empty(PaneKind::EDITOR);
                    tab.id = tab_id;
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
    }
}
