//! Compile-time feature plugins.
//!
//! A plugin returns one manifest: the panes it contributes and the commands
//! it owns. The shell installs the manifest atomically, so there is no
//! procedural registration order to depend on.

use std::collections::HashMap;

use gpui::App;
use tft_app::Tab;
use tft_formats::FileKind;
use tft_plugin_api::PaneKind;

use crate::pane::{PaneFactory, PaneRegistry, PaneScope};

/// The host's concrete plugin types.
pub type Plugin = tft_plugin_api::Plugin<PaneFactory>;
pub type PluginManifest = tft_plugin_api::PluginManifest<PaneFactory>;
pub type CommandRun = tft_plugin_api::CommandRun;

#[derive(Clone, Copy)]
struct CommandEntry {
    plugin: &'static str,
    run: CommandRun,
}

/// Commands contributed by plugins, and the plugin each belongs to.
#[derive(Default)]
pub struct CommandTable {
    entries: HashMap<&'static str, CommandEntry>,
}

impl CommandTable {
    pub fn get(&self, id: &str) -> Option<(&'static str, CommandRun)> {
        self.entries.get(&id).map(|entry| (entry.plugin, entry.run))
    }

    fn insert(&mut self, id: &'static str, plugin: &'static str, run: CommandRun) {
        self.entries.insert(id, CommandEntry { plugin, run });
    }
}

/// The plugin set, its enabled flags and the panes each one registered.
pub struct Plugins {
    all: Vec<Plugin>,
    enabled: HashMap<&'static str, bool>,
    panes: HashMap<&'static str, Vec<PaneKind>>,
}

impl Plugins {
    pub fn new(all: Vec<Plugin>) -> Self {
        let enabled = all.iter().map(|plugin| (plugin.id, true)).collect();
        Self {
            all,
            enabled,
            panes: HashMap::new(),
        }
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

    /// The panes a plugin registered on its last load.
    pub fn panes(&self, id: &str) -> &[PaneKind] {
        self.panes.get(id).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Whether a tab is showing one of the plugin's panes.
    pub fn owns_tab(&self, id: &str, tab: &Tab) -> bool {
        let kinds = self.panes(id);
        kinds.contains(&tab.mode)
            || (kinds.contains(&PaneKind::GRAPH)
                && tab
                    .path
                    .as_deref()
                    .is_some_and(|path| FileKind::from_path(path) == FileKind::Graph))
            || (kinds.contains(&PaneKind::RADIAL_TREE)
                && tab
                    .path
                    .as_deref()
                    .is_some_and(|path| FileKind::from_path(path) == FileKind::RadialTree))
    }

    pub fn install_all(
        &mut self,
        panes: &mut PaneRegistry,
        commands: &mut CommandTable,
        cx: &mut App,
    ) {
        for ix in 0..self.all.len() {
            if self.is_enabled(self.all[ix].id) {
                self.install_at(ix, panes, commands, cx);
            }
        }
    }

    pub fn install_one(
        &mut self,
        id: &str,
        panes: &mut PaneRegistry,
        commands: &mut CommandTable,
        cx: &mut App,
    ) -> bool {
        let Some(ix) = self.all.iter().position(|plugin| plugin.id == id) else {
            return false;
        };
        self.install_at(ix, panes, commands, cx);
        true
    }

    fn install_at(
        &mut self,
        ix: usize,
        panes: &mut PaneRegistry,
        commands: &mut CommandTable,
        cx: &mut App,
    ) {
        let plugin = self.all[ix];
        let manifest: PluginManifest = plugin.manifest;
        for contribution in manifest.panes {
            match contribution.factory {
                Some(factory) => {
                    panes.register_factory(contribution.kind, contribution.spec, factory)
                }
                None => panes.register(contribution.kind, contribution.spec),
            }
            if contribution.spec.scope == PaneScope::Singleton {
                panes.ensure_singleton(
                    contribution.kind,
                    &tft_plugin_api::PaneFactoryContext::default(),
                    cx,
                );
            }
        }
        for command in manifest.commands {
            commands.insert(command.id, plugin.id, command.run);
        }
        let kinds = manifest
            .panes
            .iter()
            .map(|contribution| contribution.kind)
            .collect();
        self.panes.insert(plugin.id, kinds);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EMPTY: PluginManifest = PluginManifest {
        panes: &[],
        commands: &[],
        bind_keys: None,
    };

    const DEMO: Plugin = Plugin {
        id: "demo",
        manifest: EMPTY,
    };

    #[test]
    fn a_plugin_can_be_found_and_switched() {
        let mut plugins = Plugins::new(vec![DEMO]);
        assert!(plugins.get("demo").is_some());
        assert!(plugins.is_enabled("demo"));
        plugins.set_enabled("demo", false);
        assert!(!plugins.is_enabled("demo"));
    }
}
