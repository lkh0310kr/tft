//! Graph view: notes as nodes, resolved links as edges.

mod pane;
mod radial;
mod source;
mod view;

use pane::{GraphPane, GraphPaneInstance};

use gpui::AppContext;
use tft_plugin_api::ShellHost;
use tft_plugin_api::{CommandContribution, CommandRun, PaneContribution, PluginManifest};

use tft_plugin_api::{PaneHeader, PaneKind, PaneLeaf, PaneScope, PaneSpec};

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
                .leaf(PaneLeaf::Graph)
                .header(PaneHeader::GraphEngine),
            factory: Some(create_pane),
        }],
        commands: &[CommandContribution {
            id: "graph:open",
            run: CommandRun::Shell(open_graph),
        }],
        bind_keys: Some(view::bind_keys),
    },
};
