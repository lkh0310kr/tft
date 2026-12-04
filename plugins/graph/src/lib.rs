//! Graph view: notes as nodes, resolved links as edges.

mod pane;
mod source;
mod view;

use pane::{GraphPane, GraphPaneInstance};

use gpui::AppContext;
use tft_plugin_api::{PaneContribution, PluginManifest};

use tft_plugin_api::{PaneKind, PaneLeaf, PaneScope, PaneSpec};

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
            spec: PaneSpec::new(PaneScope::Singleton).leaf(PaneLeaf::Graph),
            factory: Some(create_pane),
        }],
        bind_keys: Some(view::bind_keys),
    },
};
