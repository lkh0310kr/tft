//! What the binary carries with it: the icons the shell draws and the
//! interface font it falls back to.
//!
//! The icons are Lucide's (ISC, `assets/icons/LICENSE`), fetched from the
//! Lucide repository rather than from any Obsidian bundle; Obsidian names
//! the Lucide icon each control uses in its DOM (`svg.lucide-search`), and
//! that name is what [`icon`] takes.
//! `rectangle-vertical-double` is one of Obsidian's own names (the PDF
//! view's two-page spreads, 2026-11-15), drawn here as two of Lucide's narrow
//! rectangles side by side.
//!
//! The interface and text family is Noto Sans KR (SIL OFL,
//! `assets/fonts/noto-sans-kr/LICENSE.txt`), in static Regular/Medium/
//! SemiBold/Bold faces plus the two synthetic obliques, because gpui picks
//! weights from static faces.

use anyhow::Result;
use gpui::{px, svg, AssetSource, Hsla, SharedString, Styled, Svg};
use std::borrow::Cow;

/// The asset source handed to gpui: every path `svg().path(..)` can name.
pub struct Assets;

macro_rules! icons {
    ($($name:literal),* $(,)?) => {
        const ICONS: &[(&str, &[u8])] = &[
            $((concat!("icons/", $name, ".svg"), include_bytes!(concat!("../../../../assets/icons/", $name, ".svg")))),*
        ];
    };
}

icons!(
    "align-left",
    "arrow-down",
    "arrow-down-left",
    "arrow-left",
    "arrow-left-right",
    "arrow-right",
    "arrow-up",
    "arrow-up-narrow-wide",
    "arrow-up-right",
    "book-open",
    "bug",
    "binary",
    "calendar",
    "case-sensitive",
    "circle-check",
    "circle-help",
    "circle-plus",
    "clipboard",
    "clipboard-check",
    "clipboard-list",
    "clipboard-type",
    "clock",
    "check",
    "chevron-down",
    "chevron-right",
    "chevron-up",
    "chevrons-down-up",
    "chevrons-up-down",
    "code",
    "code-xml",
    "copy",
    "ellipsis",
    "ellipsis-vertical",
    "external-link",
    "file-plus",
    "file-question",
    "file-search",
    "file",
    "file-text",
    "file-audio",
    "film",
    "files",
    "flame",
    "flask-conical",
    "folder-closed",
    "folder-open",
    "folder-search",
    "folder-tree",
    "folder-plus",
    "forward",
    "gallery-vertical",
    "git-branch-plus",
    "git-fork",
    "git-merge",
    "heading",
    "image",
    "info",
    "layers",
    "kanban-square",
    "layout-dashboard",
    "layout-grid",
    "layout-list",
    "layout-template",
    "link",
    "list",
    "list-start",
    "lock",
    "maximize",
    "maximize-2",
    "menu",
    "minus",
    "move-horizontal",
    "move-vertical",
    "palette",
    "panel-left",
    "panel-right",
    "pen-line",
    "pencil",
    "picture-in-picture",
    "picture-in-picture-2",
    "pin",
    "play",
    "pause",
    "plus",
    "quote",
    "rectangle-vertical",
    "rectangle-vertical-double",
    "redo-2",
    "refresh-cw",
    "repeat",
    "rotate-ccw",
    "scissors",
    "search",
    "separator-vertical",
    "settings",
    "sliders-horizontal",
    "sticky-note",
    "square",
    "square-check",
    "square-dashed",
    "square-pen",
    "table",
    "tags",
    "terminal",
    "text",
    "trash-2",
    "triangle-alert",
    "type",
    "undo-2",
    "volume-2",
    "volume-x",
    "x",
    "zap",
    "zoom-in",
    "zoom-out",
    "text-align-start",
    "arrow-up-down",
    "stretch-horizontal",
    "list-filter",
    "grip-vertical",
    "eye-off",
    "square-function",
    "file-down",
    "chevron-left",
    "layers-2",
    "mouse-pointer-click",
    "calendar-range",
    "calculator",
    "group",
    "eraser",
    "arrow-down-wide-narrow",
    "circle-x",
    "circle-check-big",
    "folder",
    "globe-2",
    "toy-brick",
    "wrench",
    "grip-horizontal",
);

/// Every path [`Assets`] answers to.
fn bundled() -> impl Iterator<Item = &'static (&'static str, &'static [u8])> {
    ICONS.iter()
}

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(bundled()
            .find(|(p, _)| *p == path)
            .map(|(_, bytes)| Cow::Borrowed(*bytes)))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(bundled()
            .filter(|(p, _)| p.starts_with(path))
            .map(|(p, _)| SharedString::from(*p))
            .collect())
    }
}

/// The bundled interface faces, registered with the text system at startup so
/// they resolve on machines without those fonts.
pub fn fonts() -> Vec<Cow<'static, [u8]>> {
    vec![
        Cow::Borrowed(NOTO_REGULAR),
        Cow::Borrowed(NOTO_ITALIC),
        Cow::Borrowed(NOTO_MEDIUM),
        Cow::Borrowed(NOTO_SEMIBOLD),
        Cow::Borrowed(NOTO_BOLD),
        Cow::Borrowed(NOTO_BOLD_ITALIC),
    ]
}

/// The bundled static faces, exposed without tying the asset crate to a
/// particular text renderer.
#[derive(Clone, Copy)]
pub struct FontFaces {
    pub regular: &'static [u8],
    pub italic: &'static [u8],
    pub medium: &'static [u8],
    pub semibold: &'static [u8],
    pub bold: &'static [u8],
    pub bold_italic: &'static [u8],
}

pub fn font_faces() -> FontFaces {
    FontFaces {
        regular: NOTO_REGULAR,
        italic: NOTO_ITALIC,
        medium: NOTO_MEDIUM,
        semibold: NOTO_SEMIBOLD,
        bold: NOTO_BOLD,
        bold_italic: NOTO_BOLD_ITALIC,
    }
}

const NOTO_REGULAR: &[u8] =
    include_bytes!("../../../../assets/fonts/noto-sans-kr/NotoSansKR-Regular.ttf");
const NOTO_ITALIC: &[u8] =
    include_bytes!("../../../../assets/fonts/noto-sans-kr/NotoSansKR-Italic.ttf");
const NOTO_MEDIUM: &[u8] =
    include_bytes!("../../../../assets/fonts/noto-sans-kr/NotoSansKR-Medium.ttf");
const NOTO_SEMIBOLD: &[u8] =
    include_bytes!("../../../../assets/fonts/noto-sans-kr/NotoSansKR-SemiBold.ttf");
const NOTO_BOLD: &[u8] =
    include_bytes!("../../../../assets/fonts/noto-sans-kr/NotoSansKR-Bold.ttf");
const NOTO_BOLD_ITALIC: &[u8] =
    include_bytes!("../../../../assets/fonts/noto-sans-kr/NotoSansKR-BoldItalic.ttf");

/// The interface family [`fonts`] registers.
pub const FONT_FAMILY: &str = "Noto Sans KR";

/// A Lucide icon by name, `size` pixels square, painted in `color`.
/// Obsidian's icons are 16 px with a 2 px stroke on a 24-unit grid, which is
/// Lucide's own drawing, so a 16 px box here is the same picture.
pub fn icon(name: &str, size: f32, color: Hsla) -> Svg {
    svg()
        .path(SharedString::from(format!("icons/{name}.svg")))
        .size(px(size))
        .flex_shrink_0()
        .text_color(color)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_bundled_icon_loads_and_is_an_svg() {
        for (path, _) in ICONS {
            let bytes = Assets.load(path).unwrap().expect(path);
            let text = std::str::from_utf8(&bytes).unwrap();
            assert!(text.contains("<svg"), "{path} is not an svg");
            assert!(
                text.contains("viewBox=\"0 0 24 24\""),
                "{path} is not on Lucide's 24-unit grid"
            );
        }
    }

    #[test]
    fn listing_filters_by_prefix() {
        assert!(Assets.list("icons/").unwrap().len() == ICONS.len());
        assert!(Assets.list("fonts/").unwrap().is_empty());
        assert!(Assets.load("icons/no-such-icon.svg").unwrap().is_none());
    }

    #[test]
    fn the_fonts_are_truetype() {
        for bytes in fonts() {
            // A TrueType face starts with the 0x00010000 sfnt version.
            assert_eq!(&bytes[..4], &[0, 1, 0, 0]);
        }
    }
}
