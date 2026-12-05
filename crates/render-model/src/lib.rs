//! UI-independent render model built from TFT's Markdown parser.
//!
//! Both the Editor and the read-only DocumentView render this model. The
//! model names the rendered form, not a read-only mode.

pub mod model;
pub mod remote;

pub use model::{build_with, BuildOptions, EmbedSource, LinkTarget, TaskMarker};
