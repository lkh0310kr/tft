//! Document renderer and the read-only [`DocumentView`].

mod callout;
pub use tft_render::model;
pub mod view;

pub use tft_render::{build_with, BuildOptions, EmbedSource, LinkTarget, TaskMarker};
pub use view::{DocumentEvent, DocumentView, LinkHover, PropertyItemRemoved, TaskToggled};
