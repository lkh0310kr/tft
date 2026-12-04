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
use crate::plugin::{Plugin, PluginHost};
use crate::workspace::Workspace;

fn open_graph(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    workspace.open_graph_view(window, cx);
}

fn onload(host: &mut PluginHost<'_>) {
    host.add_pane(
        PaneKind::GRAPH,
        PaneSpec::new(PaneScope::Singleton)
            .leaf(PaneLeaf::Graph)
            .header(PaneHeader::GraphEngine),
        Some(|cx| {
            let view = cx.new(GraphPane::new);
            Some(Box::new(GraphPaneInstance::new(view, cx)))
        }),
    );
    host.add_command("graph:open", open_graph);
}

pub(crate) fn plugin() -> Plugin {
    Plugin {
        id: "graph",
        onload,
    }
}
