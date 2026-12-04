//! Graph view: notes as nodes, resolved links as edges.

mod pane;
mod radial;
mod source;
mod view;

pub use pane::{GraphPane, GraphPaneInstance};
pub use source::GraphSource;
pub use view::bind_keys;

use gpui::{AppContext, Context, Window};

use crate::pane::{PaneHeader, PaneKind, PaneLeaf, PaneScope, PaneSpec};
use crate::plugin::Plugin;
use crate::workspace::Workspace;

fn open_graph(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    workspace.open_graph_view(window, cx);
}

fn create_pane(cx: &mut gpui::App) -> Option<Box<dyn crate::pane::PaneInstance>> {
    let view = cx.new(GraphPane::new);
    Some(Box::new(GraphPaneInstance::new(view, cx)))
}

pub(crate) const PLUGIN: Plugin = Plugin {
    id: "graph",
    manifest: crate::plugin::PluginManifest {
        panes: &[crate::plugin::PaneContribution {
            kind: PaneKind::GRAPH,
            spec: PaneSpec::new(PaneScope::Singleton)
                .leaf(PaneLeaf::Graph)
                .header(PaneHeader::GraphEngine),
            factory: Some(create_pane),
        }],
        commands: &[crate::plugin::CommandContribution {
            id: "graph:open",
            run: crate::plugin::CommandRun::Shell(open_graph),
        }],
    },
};
