//! Graph view: notes as nodes, resolved links as edges.

mod pane;
mod source;
mod view;

pub use pane::{GraphPane, GraphPaneInstance};
pub use source::GraphSource;
pub use view::bind_keys;

use gpui::AppContext;

use crate::pane::{PaneFactoryContext, PaneHeader, PaneKind, PaneRegistry, PaneScope, PaneSpec};

/// Registers the Graph pane and creates its singleton view.
pub(crate) fn install(panes: &mut PaneRegistry, cx: &mut gpui::App) {
    panes.register_factory(
        PaneKind::GRAPH,
        PaneSpec::new(PaneScope::Singleton).header(PaneHeader::GraphEngine),
        |cx, _| {
            let view = cx.new(GraphPane::new);
            Some(Box::new(GraphPaneInstance::new(view, cx)))
        },
    );
    panes.ensure_singleton(PaneKind::GRAPH, &PaneFactoryContext::default(), cx);
}
