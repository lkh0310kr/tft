//! Graph view: notes as nodes, resolved links as edges.

mod pane;
mod radial;
mod source;
mod view;

use pane::{GraphPane, GraphPaneInstance};
pub(crate) use source::GraphSource;
pub(crate) use view::bind_keys;

use gpui::AppContext;
use tft_plugin_api::{PaneContribution, Plugin, PluginManifest, ShellHost};

use crate::pane::{PaneFactory, PaneHeader, PaneKind, PaneLeaf, PaneScope, PaneSpec};

fn open_graph(host: &mut dyn ShellHost) {
    let mut document = tft_graph::GraphDocument::default();
    // The folder scope lives in Display; a new graph opens with that
    // section showing so the choice is not hidden.
    document
        .config
        .extra
        .insert("collapse-display".into(), serde_json::json!(false));
    host.open_or_create_document("", "Graph", "graph", &document.to_json());
}

fn create_pane(cx: &mut gpui::App) -> Option<Box<dyn crate::pane::PaneInstance>> {
    let view = cx.new(GraphPane::new);
    Some(Box::new(GraphPaneInstance::new(view, cx)))
}

pub(crate) const PLUGIN: Plugin<PaneFactory> = Plugin {
    id: "graph",
    manifest: PluginManifest {
        panes: &[PaneContribution {
            kind: PaneKind::GRAPH,
            spec: PaneSpec::new(PaneScope::Singleton)
                .leaf(PaneLeaf::Graph)
                .header(PaneHeader::GraphEngine),
            factory: Some(create_pane),
        }],
        commands: &[tft_plugin_api::CommandContribution {
            id: "graph:open",
            run: tft_plugin_api::CommandRun::Shell(open_graph),
        }],
    },
};
