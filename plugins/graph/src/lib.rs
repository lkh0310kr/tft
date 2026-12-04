//! Graph view: notes as nodes, resolved links as edges.

mod pane;
mod source;
mod view;

use pane::{GraphPane, GraphPaneInstance};

use gpui::AppContext;
use tft_plugin_api::ShellHost;
use tft_plugin_api::{CommandContribution, CommandRun, PaneContribution, PluginManifest};

use tft_plugin_api::{PaneKind, PaneLeaf, PaneScope, PaneSpec};

/// A new `.graph` document's text. The folder scope lives in Display, so a
/// new graph opens with that section showing and the choice is not hidden.
fn empty_document_json() -> String {
    let mut document = tft_graph::GraphDocument::default();
    document
        .config
        .extra
        .insert("collapse-display".into(), serde_json::json!(false));
    document.to_json()
}

fn open_graph(host: &mut dyn ShellHost) {
    host.open_or_create_document("", "Graph", "graph", &empty_document_json());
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
            spec: PaneSpec::new(PaneScope::Singleton).leaf(PaneLeaf::Graph),
            factory: Some(create_pane),
        }],
        commands: &[CommandContribution {
            id: "graph:open",
            run: CommandRun::Shell(open_graph),
        }],
        bind_keys: Some(view::bind_keys),
    },
};
