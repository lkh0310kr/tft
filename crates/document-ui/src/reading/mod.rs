//! Reading view: the rendered form of a note.

mod callout;
pub mod model;
pub mod view;

pub use tft_reading::{build_with, BuildOptions, EmbedSource, LinkTarget, TaskMarker};
pub use view::{LinkHover, PropertyItemRemoved, ReadingEvent, ReadingView, TaskToggled};
