//! Export to PDF without gpui: shared layout over krilla, with the app's
//! Noto Sans KR and KaTeX fonts.

pub mod doc;
pub mod fonts;
pub mod layout;
pub mod pdf;

pub use doc::{Align, Block, Color, Inline, ListItem, Marker, Palette, SpanStyle};
pub use fonts::{Face, FontFiles, Fonts};
pub use pdf::{export_pdf, paginate, Margin, PageSize, PdfSettings};

#[cfg(test)]
mod tests;
