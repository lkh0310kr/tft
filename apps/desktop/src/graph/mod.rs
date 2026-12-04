//! Graph view: notes as nodes, resolved links as edges.

mod pane;
mod radial;
mod source;
mod view;

pub use pane::{GraphPane, GraphPaneInstance};
pub use source::GraphSource;
pub use view::bind_keys;

use gpui::AppContext;

use crate::pane::{PaneHeader, PaneKind, PaneRegistry, PaneScope, PaneSpec};

pub(crate) const PLUGIN: crate::plugin::Plugin = crate::plugin::Plugin {
    id: "graph",
    name: "Graph",
    description: "Notes and links as a graph.",
    panes: &[PaneKind::GRAPH],
    command_prefix: "graph:",
    commands: &[],
    install,
};

/// Registers the Graph pane and creates its singleton view.
pub(crate) fn install(panes: &mut PaneRegistry, cx: &mut gpui::App) {
    panes.register_factory(
        PaneKind::GRAPH,
        PaneSpec::new(PaneScope::Singleton)
            .leaf(crate::pane::PaneLeaf::Graph)
            .header(PaneHeader::GraphEngine),
        |cx| {
            let view = cx.new(GraphPane::new);
            Some(Box::new(GraphPaneInstance::new(view, cx)))
        },
    );
    panes.ensure_singleton(PaneKind::GRAPH, cx);
}
