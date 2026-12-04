//! The PDF view: draws a `.pdf` file in a tab.
//!
//! [`documents`] is the one place a file is parsed and a page rendered: a
//! cache of open documents and rendered pages, filled on the background
//! executor. Nothing here reads a file on the UI thread.

pub mod documents;
pub mod selection;
pub mod view;

pub use documents::{
    adapt_to_theme, documents, page_source, theming, toggle_adapt_to_theme, DocState, Documents,
    Loaded,
};
