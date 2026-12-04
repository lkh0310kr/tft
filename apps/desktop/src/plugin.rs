//! Compile-time feature plugins.
//!
//! The shell provides a [`PluginHost`]; a plugin registers the panes and
//! commands it wants through it. Nothing here knows what a plugin contains
//! until its `onload` runs, and the shell can ask the host what a plugin
//! contributed when it needs to disable it.

use std::collections::HashMap;

use gpui::{App, Context, Window};
use tft_app::{PaneKind, Tab};
use tft_formats::FileKind;

use crate::pane::{PaneFactory, PaneRegistry, PaneScope, PaneSpec};
use crate::workspace::Workspace;

/// A shell-level command a plugin contributes.
pub type ShellCommand = fn(&mut Workspace, &mut Window, &mut Context<Workspace>);

/// Where a registered command runs.
#[derive(Clone, Copy)]
pub enum CommandRoute {
    /// The shell host runs it.
    Shell(ShellCommand),
    /// The pane of this kind handles it.
    Pane(PaneKind),
}

#[derive(Clone, Copy)]
struct CommandEntry {
    plugin: &'static str,
    route: CommandRoute,
}

/// Commands contributed by plugins, and the plugin each belongs to.
#[derive(Default)]
pub struct CommandTable {
    entries: HashMap<&'static str, CommandEntry>,
}

impl CommandTable {
    pub fn get(&self, id: &str) -> Option<(&'static str, CommandRoute)> {
        self.entries
            .get(id)
            .map(|entry| (entry.plugin, entry.route))
    }

    fn insert(&mut self, id: &'static str, plugin: &'static str, route: CommandRoute) {
        self.entries.insert(id, CommandEntry { plugin, route });
    }
}

/// What a plugin registers while its `onload` runs.
pub struct PluginHost<'a> {
    plugin: &'static str,
    panes: &'a mut PaneRegistry,
    commands: &'a mut CommandTable,
    registered_panes: &'a mut Vec<PaneKind>,
    cx: &'a mut App,
}

impl PluginHost<'_> {
    pub fn add_pane(&mut self, kind: PaneKind, spec: PaneSpec, factory: Option<PaneFactory>) {
        match factory {
            Some(factory) => self.panes.register_factory(kind, spec, factory),
            None => self.panes.register(kind, spec),
        }
        if spec.scope == PaneScope::Singleton {
            self.panes.ensure_singleton(kind, self.cx);
        }
        self.registered_panes.push(kind);
    }

    /// The shell runs this command.
    pub fn add_command(&mut self, id: &'static str, run: ShellCommand) {
        self.commands
            .insert(id, self.plugin, CommandRoute::Shell(run));
    }

    /// The pane of `kind` handles this command.
    pub fn add_pane_command(&mut self, id: &'static str, kind: PaneKind) {
        self.commands
            .insert(id, self.plugin, CommandRoute::Pane(kind));
    }
}

/// One feature module. Its contents are whatever `onload` registers.
#[derive(Clone, Copy)]
pub struct Plugin {
    pub id: &'static str,
    pub onload: fn(&mut PluginHost<'_>),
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
        let mut registered = Vec::new();
        {
            let mut host = PluginHost {
                plugin: plugin.id,
                panes,
                commands,
                registered_panes: &mut registered,
                cx,
            };
            (plugin.onload)(&mut host);
        }
        self.panes.insert(plugin.id, registered);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn onload(_: &mut PluginHost<'_>) {}

    fn plugin() -> Plugin {
        Plugin { id: "demo", onload }
    }

    #[test]
    fn a_plugin_can_be_found_and_switched() {
        let mut plugins = Plugins::new(vec![plugin()]);
        assert!(plugins.get("demo").is_some());
        assert!(plugins.is_enabled("demo"));
        plugins.set_enabled("demo", false);
        assert!(!plugins.is_enabled("demo"));
    }
}
