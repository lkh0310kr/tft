//! Compile-time feature plugins.
//!
//! A plugin owns the panes it installs and the command ids that reach it.
//! Enabling or disabling one therefore adds or removes the whole feature:
//! its views, its commands and any tabs showing it.

use std::collections::HashMap;

use gpui::App;
use tft_app::{PaneKind, Tab};
use tft_formats::FileKind;

use crate::pane::PaneRegistry;

/// One feature module. The panes and command ids are declared here so the
/// shell can answer "is this command available?" without naming the feature.
#[derive(Clone, Copy)]
pub struct Plugin {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub panes: &'static [PaneKind],
    /// Every command with this prefix belongs to the plugin.
    pub command_prefix: &'static str,
    /// Commands whose ids do not carry the prefix.
    pub commands: &'static [&'static str],
    pub install: fn(&mut PaneRegistry, &mut App),
}

impl Plugin {
    pub fn owns_command(&self, id: &str) -> bool {
        (!self.command_prefix.is_empty() && id.starts_with(self.command_prefix))
            || self.commands.contains(&id)
    }

    /// Whether a tab is showing this plugin.
    pub fn owns_tab(&self, tab: &Tab) -> bool {
        self.panes.contains(&tab.mode)
            || (self.panes.contains(&PaneKind::GRAPH)
                && tab
                    .path
                    .as_deref()
                    .is_some_and(|path| FileKind::from_path(path) == FileKind::Graph))
    }
}

/// The plugin set and which of them are on.
pub struct Plugins {
    all: Vec<Plugin>,
    enabled: HashMap<&'static str, bool>,
}

impl Plugins {
    pub fn new(all: Vec<Plugin>) -> Self {
        let enabled = all.iter().map(|plugin| (plugin.id, true)).collect();
        Self { all, enabled }
    }

    pub fn iter(&self) -> impl Iterator<Item = &Plugin> {
        self.all.iter()
    }

    pub fn get(&self, id: &str) -> Option<&Plugin> {
        self.all.iter().find(|plugin| plugin.id == id)
    }

    pub fn is_enabled(&self, id: &str) -> bool {
        self.enabled.get(id).copied().unwrap_or(false)
    }

    pub fn set_enabled(&mut self, id: &str, enabled: bool) {
        if let Some(key) = self.enabled.keys().find(|key| **key == id).copied() {
            self.enabled.insert(key, enabled);
        }
    }

    /// The plugin that owns `command`, if any.
    pub fn owning_command(&self, command: &str) -> Option<&Plugin> {
        self.all.iter().find(|plugin| plugin.owns_command(command))
    }

    /// Whether a command may run: commands outside every plugin are core.
    pub fn command_enabled(&self, command: &str) -> bool {
        self.owning_command(command)
            .is_none_or(|plugin| self.is_enabled(plugin.id))
    }

    pub fn install_enabled(&self, panes: &mut PaneRegistry, cx: &mut App) {
        for plugin in &self.all {
            if self.is_enabled(plugin.id) {
                (plugin.install)(panes, cx);
            }
        }
    }

    /// The persisted shape: one boolean per plugin.
    pub fn snapshot(&self) -> serde_json::Map<String, serde_json::Value> {
        self.all
            .iter()
            .map(|plugin| {
                (
                    plugin.id.to_string(),
                    serde_json::Value::Bool(self.is_enabled(plugin.id)),
                )
            })
            .collect()
    }

    #[cfg(test)]
    pub fn apply_snapshot(&mut self, value: &serde_json::Value) {
        let Some(map) = value.as_object() else {
            return;
        };
        let updates: Vec<(&'static str, bool)> = self
            .all
            .iter()
            .filter_map(|plugin| {
                map.get(plugin.id)
                    .and_then(serde_json::Value::as_bool)
                    .map(|enabled| (plugin.id, enabled))
            })
            .collect();
        for (id, enabled) in updates {
            self.set_enabled(id, enabled);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn install(_: &mut PaneRegistry, _: &mut App) {}

    fn plugin() -> Plugin {
        Plugin {
            id: "demo",
            name: "Demo",
            description: "A test plugin.",
            panes: &[PaneKind::SEARCH],
            command_prefix: "demo:",
            commands: &["demo-special"],
            install,
        }
    }

    #[test]
    fn a_plugin_owns_its_prefix_and_extra_commands() {
        let plugin = plugin();
        assert!(plugin.owns_command("demo:run"));
        assert!(plugin.owns_command("demo-special"));
        assert!(!plugin.owns_command("editor:save-file"));
    }

    #[test]
    fn a_disabled_plugin_hides_its_commands_but_core_commands_stay() {
        let mut plugins = Plugins::new(vec![plugin()]);
        assert!(plugins.command_enabled("demo:run"));
        assert!(plugins.command_enabled("editor:save-file"));
        plugins.set_enabled("demo", false);
        assert!(!plugins.command_enabled("demo:run"));
        assert!(plugins.command_enabled("editor:save-file"));
    }

    #[test]
    fn the_snapshot_round_trips_the_enabled_set() {
        let mut plugins = Plugins::new(vec![plugin()]);
        plugins.set_enabled("demo", false);
        let value = serde_json::Value::Object(plugins.snapshot());
        let mut restored = Plugins::new(vec![plugin()]);
        restored.apply_snapshot(&value);
        assert!(!restored.is_enabled("demo"));
    }

    #[test]
    fn a_plugin_owns_tabs_showing_its_panes() {
        let plugin = plugin();
        let mut tab = Tab::empty(PaneKind::SEARCH);
        assert!(plugin.owns_tab(&tab));
        tab.mode = PaneKind::EDITOR;
        assert!(!plugin.owns_tab(&tab));
    }
}
