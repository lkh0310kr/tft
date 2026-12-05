//! The host-side pane registry. The pane contract itself lives in
//! `tft-plugin-api`; this module stores registrations and live instances.

use gpui::{AnyElement, App, FocusHandle, IntoElement};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use tft_app::vault_state::VaultState;

pub use tft_app::{PaneKind, PaneScope};
use tft_canvas_plugin::CanvasCapability;
use tft_graph_plugin::{GraphCapability, GraphSnapshot};
use tft_media_plugin::MediaCapability;
use tft_pdf_plugin::PdfCapability;
pub use tft_plugin_api::{
    OpenPathMode, PaneDocument, PaneEvent, PaneFactory, PaneFactoryContext, PaneHost, PaneInstance,
    PaneRequest, PaneSpec, PaneTab,
};
use tft_radial_tree_plugin::{RadialTreeCapability, RadialTreeSnapshot};
use tft_search_plugin::{SearchCapability, SearchDocument, SearchSnapshot};

struct DesktopVaultCapabilities(Arc<VaultState>);

impl SearchCapability for DesktopVaultCapabilities {
    fn snapshot(&self) -> SearchSnapshot {
        let cache = self.0.cache();
        let vault = self.0.vault();
        let times = vault
            .files()
            .iter()
            .map(|file| (file.path.clone(), (file.mtime, file.ctime)))
            .collect::<HashMap<_, _>>();
        let excluded = self.0.excluded().clone();
        let documents = cache
            .files()
            .filter(|(path, _)| !excluded.is_excluded(path))
            .filter_map(|(path, metadata)| {
                Some(SearchDocument {
                    path: path.to_string(),
                    metadata: metadata.clone(),
                    text: self.0.text(path)?.as_ref().clone(),
                    mtime: times.get(path).map_or(0, |times| times.0),
                    ctime: times.get(path).map_or(0, |times| times.1),
                })
            })
            .collect();
        SearchSnapshot {
            documents,
            excluded,
        }
    }

    fn read_text(&self, path: &str) -> Option<String> {
        self.0.text(path).map(|text| text.as_ref().clone())
    }
}

impl GraphCapability for DesktopVaultCapabilities {
    fn snapshot(&self) -> GraphSnapshot {
        GraphSnapshot {
            data: self.0.data().clone(),
            cache: self.0.cache().clone(),
            excluded: self.0.excluded().clone(),
        }
    }

    fn read_text(&self, path: &str) -> Option<String> {
        self.0.vault().read_text(path).ok()
    }

    fn write_if_unchanged_by(
        &self,
        path: &str,
        unchanged: &dyn Fn(&str) -> bool,
        bytes: &[u8],
    ) -> Result<tft_vault::WriteStatus, String> {
        self.0
            .vault()
            .write_if_unchanged_by(path, unchanged, bytes)
            .map_err(|error| error.to_string())
    }
}

impl CanvasCapability for DesktopVaultCapabilities {
    fn resolve(&self, linktext: &str, source_path: &str) -> Option<String> {
        tft_reading::EmbedSource::resolve(self.0.as_ref(), linktext, source_path)
    }

    fn read_text(&self, path: &str) -> Option<String> {
        self.0.vault().read_text(path).ok()
    }

    fn absolute_path(&self, path: &str) -> std::path::PathBuf {
        self.0.vault().absolute(path)
    }

    fn file_path(&self, path: &str) -> Option<(String, tft_formats::FileKind)> {
        let vault = self.0.vault();
        if let Some(file) = vault
            .files()
            .iter()
            .find(|file| file.path.eq_ignore_ascii_case(path))
        {
            return Some((file.path.clone(), file.kind));
        }
        vault.exists(path).then(|| {
            let ext = path.rsplit_once('.').map(|(_, ext)| ext).unwrap_or("");
            (path.to_string(), tft_formats::FileKind::from_extension(ext))
        })
    }

    fn exists(&self, path: &str) -> bool {
        self.0.vault().exists(path)
    }

    fn build_options(&self) -> tft_reading::BuildOptions {
        self.0.build_options()
    }

    fn property_types(&self) -> tft_formats::config::PropertyTypes {
        self.0.property_types().clone()
    }

    fn write_if_unchanged_by(
        &self,
        path: &str,
        unchanged: &dyn Fn(&str) -> bool,
        bytes: &[u8],
    ) -> Result<tft_vault::WriteStatus, String> {
        self.0
            .vault()
            .write_if_unchanged_by(path, unchanged, bytes)
            .map_err(|error| error.to_string())
    }

    fn suggestion_source(&self) -> Arc<dyn tft_suggest::SuggestionSource> {
        Arc::new(tft_app::suggestion_source::DesktopSuggestionSource::new(
            self.0.clone(),
        ))
    }
}

impl RadialTreeCapability for DesktopVaultCapabilities {
    fn snapshot(&self) -> RadialTreeSnapshot {
        let vault = self.0.vault();
        RadialTreeSnapshot {
            name: vault.name(),
            folders: vault.folders().to_vec(),
            files: vault.files().to_vec(),
        }
    }
}

impl PdfCapability for DesktopVaultCapabilities {
    fn absolute_path(&self, path: &str) -> std::path::PathBuf {
        self.0.vault().absolute(path)
    }

    fn link_for_path(&self, source_path: &str, target_path: &str) -> String {
        let cache = self.0.cache();
        tft_cache::links::link_path(
            cache.resolver(),
            source_path,
            target_path,
            self.0.link_format(),
        )
    }
}

impl MediaCapability for DesktopVaultCapabilities {
    fn absolute_path(&self, path: &str) -> std::path::PathBuf {
        self.0.vault().absolute(path)
    }
}

pub fn pane_host<'a>(
    state: Option<&Arc<VaultState>>,
    requests: Option<&'a mut Vec<PaneRequest>>,
) -> PaneHost<'a> {
    let mut host = PaneHost::new(requests);
    if let Some(state) = state {
        let adapter = Arc::new(DesktopVaultCapabilities(state.clone()));
        host.provide(
            PaneKind::SEARCH,
            adapter.clone() as Arc<dyn SearchCapability>,
        );
        host.provide(PaneKind::GRAPH, adapter.clone() as Arc<dyn GraphCapability>);
        host.provide(
            PaneKind::CANVAS,
            adapter.clone() as Arc<dyn CanvasCapability>,
        );
        host.provide(
            PaneKind::RADIAL_TREE,
            adapter.clone() as Arc<dyn RadialTreeCapability>,
        );
        host.provide(PaneKind::PDF, adapter.clone() as Arc<dyn PdfCapability>);
        host.provide(PaneKind::PREVIEW, adapter as Arc<dyn MediaCapability>);
    }
    host
}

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

    fn command_matching(
        &mut self,
        kind: Option<PaneKind>,
        id: &str,
        window: &mut gpui::Window,
        cx: &mut App,
    ) -> Option<Vec<PaneRequest>> {
        let mut requests = Vec::new();
        let mut host = pane_host(None, Some(&mut requests));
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
            let mut pane_host = host.for_pane_with_requests(key.kind());
            if pane.command(id, &mut pane_host, window, cx) {
                return Some(requests);
            }
        }
        None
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
            let host = host.for_pane(kind);
            pane.open_path(path, &host, cx);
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
            let host = host.for_pane(kind);
            pane.load_document(path, text, view_state, &host, cx);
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
        for (key, pane) in &mut self.entries {
            let host = host.for_pane(key.kind());
            pane.refresh(&host, cx);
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
            let host = host.for_pane(kind);
            let tab = tab.map(|tab| PaneTab {
                id: tab.id,
                mode: tab.mode,
                view_state: tab.view_state.clone(),
            });
            pane.sync_tab(tab.as_ref(), &host, cx);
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
        for (key, pane) in &mut self.entries {
            let host = host.for_pane(key.kind());
            pane.flush_document(&host, cx);
            pane.flush(&host, cx);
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
    use super::{PaneScope, PaneSpec};

    #[test]
    fn pane_spec_defaults_to_own_leaf_without_a_missing_notice() {
        let spec = PaneSpec::new(PaneScope::Singleton);
        assert_eq!(spec.scope, PaneScope::Singleton);
        assert!(spec.missing.is_none());

        let graph = PaneSpec::new(PaneScope::Singleton).missing("waiting");
        assert_eq!(graph.missing, Some("waiting"));
    }

    #[test]
    fn pane_policy_is_declared_by_registration() {
        let search = PaneSpec::new(PaneScope::Singleton)
            .tool()
            .reuses_tab_for_document();
        assert!(search.tool);
        assert!(search.reuses_tab_for_document);
    }
}
