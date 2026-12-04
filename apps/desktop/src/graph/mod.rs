//! Graph view: notes as nodes, resolved links as edges.

mod pane;
mod radial;
mod source;
mod view;

use pane::{GraphPane, GraphPaneInstance};
pub(crate) use source::GraphSource;
pub(crate) use view::bind_keys;

use crate::plugin::{CommandContribution, CommandRun, PaneContribution, Plugin, PluginManifest};
use gpui::AppContext;

use crate::pane::{PaneHeader, PaneKind, PaneLeaf, PaneScope, PaneSpec};

fn open_graph(
    workspace: &mut crate::workspace::Workspace,
    window: &mut gpui::Window,
    cx: &mut gpui::Context<crate::workspace::Workspace>,
) {
    workspace.open_graph_view(window, cx);
}

fn create_pane(cx: &mut gpui::App) -> Option<Box<dyn crate::pane::PaneInstance>> {
    let view = cx.new(GraphPane::new);
    Some(Box::new(GraphPaneInstance::new(view, cx)))
}

pub(crate) const PLUGIN: Plugin = Plugin {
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
    },
};
