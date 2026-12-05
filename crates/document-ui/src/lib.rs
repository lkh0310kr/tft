//! Shared GPUI document editing and reading components.

pub mod document_state;
pub mod editor;
pub mod fixed;
pub mod fold;
pub mod gutter;
pub mod inline_field;
pub mod math;
pub mod mermaid;
pub mod preview;
pub mod properties;
pub mod reading;
pub mod rtl;
pub mod suggest;
pub mod title_field;

pub use document_state::DocumentState;
