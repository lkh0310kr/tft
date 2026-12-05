//! The graph tab's bridge to the graph plugin's view.
//!
//! The view, its force layout and its settings panel live in `graph-plugin`.
//! This host supplies a Drive-backed snapshot of the vault and routes the
//! view's events back into the workspace; it owns no graph painting of its own.

use super::*;
use tft_cache::MetadataCache;
use tft_graph_plugin::GraphSnapshot;

impl WebWorkspace {
    fn graph_source(&self) -> GraphSnapshot {
        let cache = MetadataCache::new(
            vault_resolver(&self.vault),
            self.search_documents
                .iter()
                .map(|document| (document.path.clone(), document.metadata.clone())),
        );
        GraphSnapshot {
            data: self.vault.clone(),
            cache,
            excluded: self.excluded.clone(),
        }
    }

    /// The open graph document of `group_id`, as its path and file text.
    fn graph_document(&self, group_id: u64) -> Option<(String, String)> {
        let tab = self.model.group(group_id)?.active()?;
        if tab.mode != PaneKind::GRAPH {
            return None;
        }
        let node = tab.node?;
        Some((tab.path.clone()?, document_text(&self.vault, node)))
    }

    /// Makes `group_id`'s graph view show the document its active tab holds.
    pub(super) fn sync_graph_view(&mut self, group_id: u64, cx: &mut Context<Self>) {
        let Some((path, text)) = self.graph_document(group_id) else {
            return;
        };
        let Some(graph) = self
            .group_views
            .get(&group_id)
            .map(|views| views.graph.clone())
        else {
            return;
        };
        let source = self.graph_source();
        graph.update(cx, |graph, cx| {
            if graph.document_path() != Some(path.as_str()) {
                graph.open_document(path, &text, cx);
            }
            graph.set_state(source, Some(&text), cx);
        });
    }

    /// Rebuilds every graph tab after the vault, its text or its index changed.
    fn refresh_graph_views(&mut self, cx: &mut Context<Self>) {
        let source = self.graph_source();
        let groups = self.group_views.keys().copied().collect::<Vec<_>>();
        for group_id in groups {
            let Some((_, text)) = self.graph_document(group_id) else {
                continue;
            };
            let Some(graph) = self
                .group_views
                .get(&group_id)
                .map(|views| views.graph.clone())
            else {
                continue;
            };
            graph.update(cx, |graph, cx| {
                graph.set_state(source.clone(), Some(&text), cx);
            });
        }
    }

    /// Writes a graph tab's settings back to its `.graph` document. The view
    /// emits this when its panel changes; the file stays the source of truth.
    pub(super) fn save_graph_for_group(&mut self, group_id: u64, cx: &mut Context<Self>) {
        let Some(graph) = self
            .group_views
            .get(&group_id)
            .map(|views| views.graph.clone())
        else {
            return;
        };
        let Some(tab) = self.model.group(group_id).and_then(|group| group.active()) else {
            return;
        };
        if tab.mode != PaneKind::GRAPH {
            return;
        }
        let Some(node) = tab.node else {
            return;
        };
        let contents = graph.read(cx).to_json();
        graph.update(cx, |graph, _| graph.mark_saved(contents.clone()));
        cx.emit(WebWorkspaceEvent::GraphConfigChanged { node, contents });
    }

    /// Debounces a graph rebuild so a Drive body refresh or a burst of edits
    /// does not lay out the graph once per change.
    pub(super) fn schedule_graph_rebuild(&mut self, cx: &mut Context<Self>, _persist: bool) {
        self.graph_refresh_generation = self.graph_refresh_generation.wrapping_add(1);
        let generation = self.graph_refresh_generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(350))
                .await;
            this.update(cx, |this, cx| {
                if this.graph_refresh_generation != generation {
                    return;
                }
                this.refresh_graph_views(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Opens the vault's first `.graph` file; with none, the host is asked to
    /// create one at the root. A `.graph` file is the only way into the view.
    pub(super) fn open_graph_document(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let path = self
            .vault
            .files()
            .into_iter()
            .find(|file| file.kind == tft_formats::FileKind::Graph)
            .map(|file| file.path);
        if let Some(path) = path {
            if let Ok(node) = self.vault.lookup(&path) {
                self.open(node, path, false, window, cx);
            }
        } else {
            cx.emit(WebWorkspaceEvent::CreateGraphRequested {
                parent: String::new(),
            });
        }
    }
}
