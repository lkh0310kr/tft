//! The host-side contract for a tool pane.
//!
//! A pane names itself and its lifetime; the workspace renders and focuses it
//! through the registry instead of holding a branch for each concrete view.

use crate::workspace::VaultState;
use gpui::{AnyElement, AnyView, App, Bounds, FocusHandle, IntoElement, Modifiers, Pixels, Point};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;

/// A pointer over a pane's target, for the page preview.
#[derive(Clone)]
pub struct PaneHover {
    pub path: String,
    pub anchor: Bounds<Pixels>,
    pub modifiers: Modifiers,
}

/// Where an open-path request should land.
#[derive(Debug, Clone, Copy)]
pub enum OpenPathMode {
    /// Replace what the active tab shows.
    CurrentTab,
    /// Reuse the tab already showing the path, else open a new one.
    ExistingOrNewTab,
}

/// What a pane tells the shell, independent of the pane's implementation.
#[derive(Clone)]
pub enum PaneEvent {
    OpenPath {
        path: String,
        offset: Option<usize>,
        mode: OpenPathMode,
    },
    Hover {
        source: tft_app::page_preview::Source,
        hover: Option<PaneHover>,
    },
    ContextMenu {
        path: String,
        file_row: bool,
        position: Point<Pixels>,
    },
    /// "Copy search results": path and displayed name, in result order.
    CopyResults(Vec<(String, String)>),
    Dismiss,
    /// Something the user should see, in the shell's status surface.
    Report(String),
    /// A tab-owned view's persisted URL/title changed.
    TabState {
        tab: u64,
        url: String,
        title: String,
    },
    /// A page asked for another browser tab.
    OpenUrl {
        url: String,
        foreground: bool,
    },
    OpenExternal(String),
}

pub use tft_app::{PaneKind, PaneScope};

/// The read-only host data a pane can see while it is borrowed from the
/// registry. It deliberately contains no registry or whole-Workspace handle.
pub struct PaneHost<'a> {
    pub vault: Option<&'a Arc<VaultState>>,
    pub requests: Option<&'a mut Vec<PaneRequest>>,
}

/// A shell action a pane asks for while handling a command. The host applies
/// these after the pane borrow ends; a pane never calls the Workspace back.
pub enum PaneRequest {
    Open(PaneKind),
    Toggle(PaneKind),
    Close(PaneKind),
}

/// A pane's document lifecycle, when it owns a file-backed document.
pub trait PaneDocument {
    fn path(&self, cx: &App) -> Option<String>;
    fn unchanged(&self, cx: &App, on_disk: &str) -> bool;
    fn reload_document(&mut self, text: &str, cx: &mut App);
    fn rename_document(&mut self, from: &str, to: &str, cx: &mut App);
    fn open_document(&mut self, path: String, text: &str, cx: &mut App);
}

pub type PaneFactory = fn(&mut App) -> Option<Box<dyn PaneInstance>>;

/// The header controls a pane asks the shell to draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneHeader {
    None,
    /// The graph's radial-tree engine button.
    GraphEngine,
}

/// How `workspace.json` stores a tab that has no file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneLeaf {
    /// An `empty` leaf.
    Empty,
    /// A `graph` leaf with its fork icon.
    Graph,
    /// A `browser` leaf with URL/title state.
    Browser,
    /// A leaf named after the kind, with empty state.
    Own,
}

impl PaneLeaf {
    pub const fn type_name(self, kind: PaneKind) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::Graph => "graph",
            Self::Browser => "browser",
            Self::Own => kind.as_str(),
        }
    }
}

/// The host-only facts a pane declares when it registers. Shared tab facts
/// live on [`PaneKind::traits`]; this holds what only the Desktop shell needs.
#[derive(Clone, Copy)]
pub struct PaneSpec {
    pub scope: PaneScope,
    pub leaf: PaneLeaf,
    pub header: PaneHeader,
    /// What to say where the registered view is not up yet.
    pub missing: Option<&'static str>,
}

impl PaneSpec {
    pub const fn new(scope: PaneScope) -> Self {
        Self {
            scope,
            leaf: PaneLeaf::Own,
            header: PaneHeader::None,
            missing: None,
        }
    }

    pub const fn leaf(mut self, leaf: PaneLeaf) -> Self {
        self.leaf = leaf;
        self
    }

    pub const fn header(mut self, header: PaneHeader) -> Self {
        self.header = header;
        self
    }

    pub const fn missing(mut self, text: &'static str) -> Self {
        self.missing = Some(text);
        self
    }
}

#[derive(Clone, Copy)]
struct PaneRegistration {
    spec: PaneSpec,
    factory: Option<PaneFactory>,
}

/// One live pane instance, erased so the workspace never names its view type.
pub trait PaneInstance: 'static {
    fn kind(&self) -> PaneKind;
    fn view(&self) -> AnyView;
    fn focus(&self, cx: &App) -> FocusHandle;
    /// The name this pane answers to while it holds the keyboard.
    fn focus_name(&self) -> &'static str {
        self.kind().as_str()
    }
    fn describe(&self, cx: &App, limit: usize) -> Value {
        let _ = (cx, limit);
        Value::Null
    }

    fn refresh(&mut self, host: &PaneHost<'_>, cx: &mut App);
    fn open_path(&mut self, _path: &str, _host: &PaneHost<'_>, _cx: &mut App) {}
    /// Handles a command id this pane owns, asking for shell actions through
    /// the host's request queue. `false` lets the next pane or the shell try.
    fn command(
        &mut self,
        _id: &str,
        _host: &mut PaneHost<'_>,
        _window: &mut gpui::Window,
        _cx: &mut App,
    ) -> bool {
        false
    }
    /// Whether this pane's header control for `action` is selected.
    fn header_selected(&self, _action: PaneHeader, _cx: &App) -> bool {
        false
    }
    /// Runs a header control. The pane owns what the control does.
    fn header_action(
        &mut self,
        _action: PaneHeader,
        _window: &mut gpui::Window,
        _cx: &mut App,
    ) -> bool {
        false
    }
    fn take_events(&mut self, _cx: &mut App) -> Vec<PaneEvent> {
        Vec::new()
    }
    fn rerun(&mut self, _cx: &mut App) {}
    /// Writes any dirty document now. The host calls this when a save is due.
    fn flush(&mut self, _host: &PaneHost<'_>, _cx: &mut App) {}
    /// Makes the pane show `tab` (or hide when it has none for this pane).
    fn sync_tab(&mut self, _tab: Option<&tft_app::Tab>, _host: &PaneHost<'_>, _cx: &mut App) {}
    /// Drops the view state belonging to a closed workspace tab.
    fn close_tab(&mut self, _tab_id: u64, _cx: &mut App) {}
    /// Drops every per-tab view not named in `keep`.
    fn prune_tabs(&mut self, _keep: &std::collections::HashSet<u64>, _cx: &mut App) {}
    /// Whether a per-tab pane is still running (a terminal's shell, say).
    fn alive(&self, _cx: &App) -> bool {
        true
    }
    /// Sends typed text to the pane's own input.
    fn type_input(&mut self, _text: &str, _window: &mut gpui::Window, _cx: &mut App) -> bool {
        false
    }
    /// Re-reads the global theme.
    fn theme_changed(&mut self, _cx: &mut App) {}
    fn query(&self, _cx: &App) -> String {
        String::new()
    }
    fn set_query(&mut self, _query: &str, _cx: &mut App) {}
    fn document(&mut self) -> Option<&mut dyn PaneDocument> {
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum PaneKey {
    Singleton(PaneKind),
    Tab(PaneKind, u64),
}

impl PaneKey {
    fn kind(self) -> PaneKind {
        match self {
            PaneKey::Singleton(kind) | PaneKey::Tab(kind, _) => kind,
        }
    }

    fn order(self) -> (&'static str, Option<u64>) {
        match self {
            PaneKey::Singleton(kind) => (kind.as_str(), None),
            PaneKey::Tab(kind, id) => (kind.as_str(), Some(id)),
        }
    }
}

/// The panes the workspace can paint and drive without naming their views.
#[derive(Default)]
pub struct PaneRegistry {
    entries: HashMap<PaneKey, Box<dyn PaneInstance>>,
    registrations: HashMap<PaneKind, PaneRegistration>,
}

impl PaneRegistry {
    pub fn register(&mut self, kind: PaneKind, spec: PaneSpec) {
        self.registrations.entry(kind).or_insert(PaneRegistration {
            spec,
            factory: None,
        });
    }

    pub fn register_factory(&mut self, kind: PaneKind, spec: PaneSpec, factory: PaneFactory) {
        self.registrations.insert(
            kind,
            PaneRegistration {
                spec,
                factory: Some(factory),
            },
        );
    }

    /// The spec a kind registered, if it did.
    pub fn spec(&self, kind: PaneKind) -> Option<PaneSpec> {
        self.registrations
            .get(&kind)
            .map(|registration| registration.spec)
    }

    /// Creates a singleton from its registered factory when it is absent.
    pub fn ensure_singleton(&mut self, kind: PaneKind, cx: &mut App) {
        if self.singleton(kind).is_some() {
            return;
        }
        if let Some(instance) = self
            .registrations
            .get(&kind)
            .and_then(|registration| registration.factory)
            .and_then(|factory| factory(cx))
        {
            self.insert(instance);
        }
    }

    /// Creates a per-tab pane from its registered factory when it is absent.
    pub fn ensure_tab(&mut self, kind: PaneKind, id: u64, cx: &mut App) {
        if self.has_tab(kind, id) {
            return;
        }
        if let Some(instance) = self
            .registrations
            .get(&kind)
            .and_then(|registration| registration.factory)
            .and_then(|factory| factory(cx))
        {
            self.insert_tab(id, instance);
        }
    }

    pub fn insert(&mut self, instance: Box<dyn PaneInstance>) {
        let kind = instance.kind();
        if self.scope(kind) != Some(PaneScope::Singleton) {
            return;
        }
        self.entries.insert(PaneKey::Singleton(kind), instance);
    }

    pub fn insert_tab(&mut self, id: u64, instance: Box<dyn PaneInstance>) {
        let kind = instance.kind();
        if self.scope(kind) != Some(PaneScope::PerTab) {
            return;
        }
        self.entries.insert(PaneKey::Tab(kind, id), instance);
    }

    pub fn has_tab(&self, kind: PaneKind, id: u64) -> bool {
        self.entries.contains_key(&PaneKey::Tab(kind, id))
    }

    pub fn remove_tab(&mut self, kind: PaneKind, id: u64) {
        self.entries.remove(&PaneKey::Tab(kind, id));
    }

    /// Removes a kind entirely: its views and its registration.
    pub fn remove_kind(&mut self, kind: PaneKind) {
        self.entries.retain(|key, _| key.kind() != kind);
        self.registrations.remove(&kind);
    }

    pub fn clear_tabs(&mut self, kind: PaneKind) {
        self.entries
            .retain(|key, _| key.kind() != kind || matches!(key, PaneKey::Singleton(_)));
    }

    pub fn render(&self, kind: PaneKind) -> Option<AnyElement> {
        self.singleton(kind)
            .map(|pane| pane.view().into_any_element())
    }

    pub fn render_tab(&self, kind: PaneKind, id: u64) -> Option<AnyElement> {
        self.tab(kind, id)
            .map(|pane| pane.view().into_any_element())
    }

    pub fn focus(&self, kind: PaneKind, cx: &App) -> Option<FocusHandle> {
        self.singleton(kind).map(|pane| pane.focus(cx))
    }

    pub fn focus_tab(&self, kind: PaneKind, id: u64, cx: &App) -> Option<FocusHandle> {
        self.tab(kind, id).map(|pane| pane.focus(cx))
    }

    /// The focus handle of `kind` for the given tab, by how it is registered.
    pub fn focus_active(
        &self,
        kind: PaneKind,
        tab_id: Option<u64>,
        cx: &App,
    ) -> Option<FocusHandle> {
        match self.scope(kind)? {
            PaneScope::Singleton => self.focus(kind, cx),
            PaneScope::PerTab => self.focus_tab(kind, tab_id?, cx),
        }
    }

    /// The view of `kind` for the given tab, by how it is registered.
    pub fn render_active(&self, kind: PaneKind, tab_id: Option<u64>) -> Option<AnyElement> {
        match self.scope(kind)? {
            PaneScope::Singleton => self.render(kind),
            PaneScope::PerTab => self.render_tab(kind, tab_id?),
        }
    }

    /// Whether a singleton pane's header action is selected.
    pub fn header_selected(&self, kind: PaneKind, action: PaneHeader, cx: &App) -> bool {
        self.singleton(kind)
            .is_some_and(|pane| pane.header_selected(action, cx))
    }

    /// Offers `id` to every registered pane in key order. `Some` carries the
    /// shell actions the handler asked for; `None` means no pane owns it.
    pub fn command(
        &mut self,
        id: &str,
        window: &mut gpui::Window,
        cx: &mut App,
    ) -> Option<Vec<PaneRequest>> {
        self.command_matching(None, id, window, cx)
    }

    /// Offers `id` only to panes of `kind`.
    pub fn command_for(
        &mut self,
        kind: PaneKind,
        id: &str,
        window: &mut gpui::Window,
        cx: &mut App,
    ) -> Option<Vec<PaneRequest>> {
        self.command_matching(Some(kind), id, window, cx)
    }

    fn command_matching(
        &mut self,
        kind: Option<PaneKind>,
        id: &str,
        window: &mut gpui::Window,
        cx: &mut App,
    ) -> Option<Vec<PaneRequest>> {
        let mut requests = Vec::new();
        let mut host = PaneHost {
            vault: None,
            requests: Some(&mut requests),
        };
        let mut keys: Vec<PaneKey> = self
            .entries
            .keys()
            .copied()
            .filter(|key| kind.is_none_or(|kind| key.kind() == kind))
            .collect();
        keys.sort_by_key(|key| key.order());
        for key in keys {
            let Some(pane) = self.entries.get_mut(&key) else {
                continue;
            };
            if pane.command(id, &mut host, window, cx) {
                return Some(requests);
            }
        }
        None
    }

    /// Runs a singleton pane's header action, if it has one.
    pub fn header_action(
        &mut self,
        kind: PaneKind,
        action: PaneHeader,
        window: &mut gpui::Window,
        cx: &mut App,
    ) -> bool {
        self.singleton_mut(kind)
            .is_some_and(|pane| pane.header_action(action, window, cx))
    }

    /// The name of the pane holding focus, if one registered pane does.
    pub fn focus_name(&self, window: &gpui::Window, cx: &App) -> Option<&'static str> {
        let mut keys: Vec<PaneKey> = self.entries.keys().copied().collect();
        keys.sort_by_key(|key| key.order());
        keys.into_iter().find_map(|key| {
            let pane = self.entries.get(&key)?;
            pane.focus(cx).is_focused(window).then(|| pane.focus_name())
        })
    }

    /// Whether a pane other than `painted` holds the keyboard. Such a handle is
    /// in no frame's dispatch tree, so every key would reach nothing.
    pub fn has_unpainted_focus(&self, painted: PaneKind, window: &gpui::Window, cx: &App) -> bool {
        self.entries
            .iter()
            .any(|(key, pane)| key.kind() != painted && pane.focus(cx).is_focused(window))
    }

    pub fn describe(&self, kind: PaneKind, cx: &App, limit: usize) -> Option<Value> {
        self.singleton(kind).map(|pane| pane.describe(cx, limit))
    }

    pub fn query(&self, kind: PaneKind, cx: &App) -> Option<String> {
        self.singleton(kind).map(|pane| pane.query(cx))
    }

    pub fn rerun(&mut self, kind: PaneKind, cx: &mut App) {
        if let Some(pane) = self.singleton_mut(kind) {
            pane.rerun(cx);
        }
    }

    pub fn set_query(&mut self, kind: PaneKind, query: &str, cx: &mut App) {
        if let Some(pane) = self.singleton_mut(kind) {
            pane.set_query(query, cx);
        }
    }

    pub fn open_tab_path(
        &mut self,
        kind: PaneKind,
        id: u64,
        path: &str,
        host: &PaneHost<'_>,
        cx: &mut App,
    ) {
        if let Some(pane) = self.entries.get_mut(&PaneKey::Tab(kind, id)) {
            pane.open_path(path, host, cx);
        }
    }

    pub fn refresh(&mut self, host: &PaneHost<'_>, cx: &mut App) {
        for pane in self.entries.values_mut() {
            pane.refresh(host, cx);
        }
    }

    /// Points a singleton pane at the tab it shows, or hides it.
    pub fn sync_tab(
        &mut self,
        kind: PaneKind,
        tab: Option<&tft_app::Tab>,
        host: &PaneHost<'_>,
        cx: &mut App,
    ) {
        if let Some(pane) = self.singleton_mut(kind) {
            pane.sync_tab(tab, host, cx);
        }
    }

    pub fn is_alive(&self, kind: PaneKind, tab_id: u64, cx: &App) -> bool {
        self.tab(kind, tab_id).is_some_and(|pane| pane.alive(cx))
    }

    pub fn type_input(
        &mut self,
        kind: PaneKind,
        tab_id: u64,
        text: &str,
        window: &mut gpui::Window,
        cx: &mut App,
    ) -> bool {
        self.entries
            .get_mut(&PaneKey::Tab(kind, tab_id))
            .is_some_and(|pane| pane.type_input(text, window, cx))
    }

    pub fn theme_changed(&mut self, cx: &mut App) {
        for pane in self.entries.values_mut() {
            pane.theme_changed(cx);
        }
    }

    pub fn close_tab(&mut self, kind: PaneKind, tab_id: u64, cx: &mut App) {
        if let Some(pane) = self.singleton_mut(kind) {
            pane.close_tab(tab_id, cx);
        }
    }

    pub fn prune_tabs(
        &mut self,
        kind: PaneKind,
        keep: &std::collections::HashSet<u64>,
        cx: &mut App,
    ) {
        if let Some(pane) = self.singleton_mut(kind) {
            pane.prune_tabs(keep, cx);
        }
    }

    pub fn flush(&mut self, host: &PaneHost<'_>, cx: &mut App) {
        for pane in self.entries.values_mut() {
            pane.flush(host, cx);
        }
    }

    pub fn take_events(&mut self, cx: &mut App) -> Vec<(PaneKind, PaneEvent)> {
        let mut out = Vec::new();
        for (key, pane) in &mut self.entries {
            let kind = key.kind();
            out.extend(pane.take_events(cx).into_iter().map(|event| (kind, event)));
        }
        out
    }

    pub fn document(&mut self, kind: PaneKind) -> Option<&mut dyn PaneDocument> {
        self.singleton_mut(kind)?.document()
    }

    fn scope(&self, kind: PaneKind) -> Option<PaneScope> {
        self.registrations
            .get(&kind)
            .map(|registration| registration.spec.scope)
    }

    fn singleton(&self, kind: PaneKind) -> Option<&dyn PaneInstance> {
        self.entries
            .get(&PaneKey::Singleton(kind))
            .map(|pane| pane.as_ref())
    }

    fn singleton_mut(&mut self, kind: PaneKind) -> Option<&mut Box<dyn PaneInstance>> {
        self.entries.get_mut(&PaneKey::Singleton(kind))
    }

    fn tab(&self, kind: PaneKind, id: u64) -> Option<&dyn PaneInstance> {
        self.entries
            .get(&PaneKey::Tab(kind, id))
            .map(|pane| pane.as_ref())
    }
}

#[cfg(test)]
mod tests {
    use super::{PaneHeader, PaneKind, PaneScope, PaneSpec};

    #[test]
    fn pane_spec_defaults_to_own_leaf_without_header_controls() {
        let spec = PaneSpec::new(PaneScope::Singleton);
        assert_eq!(spec.scope, PaneScope::Singleton);
        assert_eq!(spec.header, PaneHeader::None);
        assert!(spec.missing.is_none());

        let graph = PaneSpec::new(PaneScope::Singleton)
            .header(PaneHeader::GraphEngine)
            .missing("waiting");
        assert_eq!(graph.header, PaneHeader::GraphEngine);
        assert_eq!(graph.missing, Some("waiting"));
    }

    #[test]
    fn pane_traits_stay_on_the_shared_kind() {
        assert!(PaneKind::SEARCH.traits().tool);
        assert!(!PaneKind::EDITOR.traits().tool);
    }
}
