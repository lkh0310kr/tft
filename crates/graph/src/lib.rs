//! The graph view's model, shared by Desktop and Web.
//!
//! `data` builds the nodes and edges from the vault's links and filters,
//! `layout` runs the force simulation, `document` is the `.graph` file a view
//! is opened from, and `tuning` turns settings and node degrees into the
//! layout's per-node and per-edge numbers. Nothing here knows about gpui: the
//! hosts paint the result and attach their own interaction.

pub mod data;
pub mod document;
pub mod layout;
pub mod tuning;

pub use data::{build_graph, GraphData, GraphNode, GraphNodeKind, LocalGraphOptions};
pub use document::{GraphDocument, GRAPH_EXTENSION};
pub use layout::{Body, Forces, Layout, LayoutOptions};
pub use tuning::{layout_options, layout_options_for_degrees, node_radius};
