//! Graph view: notes as nodes, resolved links as edges.

mod pane;
mod source;
mod view;

pub use pane::{GraphPane, GraphPaneInstance};
pub use source::GraphSource;
pub use view::bind_keys;
