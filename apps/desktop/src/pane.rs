//! The host-side pane registry. The pane contract itself lives in
//! `tft-plugin-api`; this module stores registrations and live instances.

use gpui::{AnyElement, App, FocusHandle, IntoElement};
use serde_json::Value;
use std::collections::HashMap;

pub use tft_app::{PaneKind, PaneScope};
pub use tft_plugin_api::{
    CanvasExport, OpenPathMode, PaneDocument, PaneEvent, PaneFactory, PaneFactoryContext,
    PaneHeader, PaneHost, PaneInstance, PaneLeaf, PaneRequest, PaneSpec,
};

#[derive(Clone, Copy)]
struct PaneRegistration {
    spec: PaneSpec,
    factory: Option<PaneFactory>,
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
    pub fn ensure_singleton(&mut self, kind: PaneKind, context: &PaneFactoryContext, cx: &mut App) {
        if self.singleton(kind).is_some() {
            return;
        }
        if let Some(instance) = self
            .registrations
            .get(&kind)
            .and_then(|registration| registration.factory)
            .and_then(|factory| factory(cx, context))
        {
            self.insert(instance);
        }
    }

    /// Creates a per-tab pane from its registered factory when it is absent.
    pub fn ensure_tab(
        &mut self,
        kind: PaneKind,
        id: u64,
        context: &PaneFactoryContext,
        cx: &mut App,
    ) {
        if self.has_tab(kind, id) {
            return;
        }
        if let Some(instance) = self
            .registrations
            .get(&kind)
            .and_then(|registration| registration.factory)
            .and_then(|factory| factory(cx, context))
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
        keys.into_iter()
            .find_map(|key| self.entries.get(&key)?.focused_name(window, cx))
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

    pub fn has_document(&self, kind: PaneKind, id: u64, cx: &App) -> bool {
        self.tab(kind, id).is_some_and(|pane| pane.has_document(cx))
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "the arguments are the document the pane is asked to load"
    )]
    pub fn load_document(
        &mut self,
        kind: PaneKind,
        id: u64,
        path: &str,
        text: &str,
        view_state: Option<&Value>,
        host: &PaneHost<'_>,
        cx: &mut App,
    ) {
        if let Some(pane) = self.entries.get_mut(&PaneKey::Tab(kind, id)) {
            pane.load_document(path, text, view_state, host, cx);
        }
    }

    pub fn release_document(&mut self, kind: PaneKind, id: u64, cx: &mut App) {
        if let Some(pane) = self.entries.get_mut(&PaneKey::Tab(kind, id)) {
            pane.release_document(cx);
        }
    }

    pub fn document_view_state(&self, kind: PaneKind, id: u64, cx: &App) -> Option<Value> {
        self.tab(kind, id)?.document_view_state(cx)
    }

    pub fn pick_file(&mut self, kind: PaneKind, id: u64, path: &str, media: bool, cx: &mut App) {
        if let Some(pane) = self.entries.get_mut(&PaneKey::Tab(kind, id)) {
            pane.pick_file(path, media, cx);
        }
    }

    pub fn canvas_export(&self, kind: PaneKind, id: u64, cx: &App) -> Option<CanvasExport> {
        self.tab(kind, id)?.canvas_export(cx)
    }

    /// Rebuilds every document showing a changed vault file.
    pub fn invalidate_document(&mut self, path: &str, cx: &mut App) {
        for pane in self.entries.values_mut() {
            pane.invalidate_document(path, cx);
        }
    }

    /// Lets every document follow a vault rename.
    pub fn rename_document(&mut self, from: &str, to: &str, cx: &mut App) {
        for pane in self.entries.values_mut() {
            pane.rename_document(from, to, cx);
        }
    }

    pub fn describe_tab(&self, kind: PaneKind, id: u64, cx: &App, limit: usize) -> Option<Value> {
        self.tab(kind, id).map(|pane| pane.describe(cx, limit))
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
            pane.flush_document(host, cx);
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
