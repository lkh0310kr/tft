//! Graph view: notes as nodes, resolved links as edges.

mod capability;
mod pane;
mod view;

use pane::{GraphPane, GraphPaneInstance};

pub use capability::{GraphCapability, GraphSnapshot};
pub use tft_graph;
pub use view::{bind_keys, GraphEvent, GraphHover, GraphView};

use gpui::AppContext;
use tft_plugin_api::{PaneContribution, PluginManifest};

use tft_plugin_api::{PaneKind, PaneScope, PaneSpec};

fn create_pane(
    cx: &mut gpui::App,
    _context: &tft_plugin_api::PaneFactoryContext,
) -> Option<Box<dyn tft_plugin_api::PaneInstance>> {
    let view = cx.new(GraphPane::new);
    Some(Box::new(GraphPaneInstance::new(view, cx)))
}

pub const PLUGIN: tft_plugin_api::Plugin<tft_plugin_api::PaneFactory> = tft_plugin_api::Plugin {
    id: "graph",
    manifest: PluginManifest {
        panes: &[PaneContribution {
            kind: PaneKind::GRAPH,
            spec: PaneSpec::new(PaneScope::Singleton)
                .leaf_icon("lucide-git-fork")
                .tool()
                .reuses_tab_for_document()
                .untitled("Graph view"),
            factory: Some(create_pane),
        }],
        bind_keys: Some(bind_keys),
    },
};
