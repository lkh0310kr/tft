//! UI-independent reading-view model built from TFT's Markdown parser.

pub mod model;
pub mod remote;

pub use model::{build_with, BuildOptions, EmbedSource, LinkTarget, TaskMarker};
