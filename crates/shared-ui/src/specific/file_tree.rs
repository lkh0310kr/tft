//! TFT file tree presentation and its shared metrics.

use crate::foundation::theme::{Theme, FONT_UI_SMALL};
use gpui::{div, prelude::*, px, relative, Div, SharedString, Stateful};

//! Geometry of a file-tree row, shared by the native and Web workspaces.

pub const ROW_HEIGHT: f32 = 26.;
/// The focus ring border, which lies inside the row's box.
pub const ROW_RING: f32 = 2.;
pub const INDENT_START: f32 = 8.;
pub const INDENT_STEP: f32 = 20.;
pub const MARKER_WIDTH: f32 = 14.;
pub const MARKER_GAP: f32 = 4.;
pub const DRAG_WASH_ALPHA: f32 = 0.1;
pub const DRAG_WASH_RADIUS: f32 = 4.;

/// The left edge of a row's content at `depth`.
pub fn indent(depth: usize) -> f32 {
    INDENT_START + depth as f32 * INDENT_STEP
}

pub fn file_tree_row(
    id: impl Into<ElementId>,
    depth: usize,
    active: bool,
    selected: bool,
    focused: bool,
    theme: &Theme,
) -> Stateful<Div> {
    let t = &theme.tokens;
    div()
        .id(id)
        .w_full()
        .h(px(file_tree_metrics::ROW_HEIGHT))
        .flex()
        .flex_row()
        .items_center()
        .border(px(file_tree_metrics::ROW_RING))
        .border_color(if focused {
            t.background_modifier_border_focus
        } else {
            gpui::transparent_black()
        })
        .pl(px(file_tree_metrics::indent(depth)))
        .pr(px(file_tree_metrics::INDENT_START))
        .cursor_pointer()
        .text_size(px(FONT_UI_SMALL))
        .text_color(if active { t.text_normal } else { t.text_muted })
        .when(active, |d| d.bg(t.background_modifier_hover))
        .when(selected && !active, |d| d.bg(t.background_modifier_hover))
        .hover(|s| s.bg(t.background_modifier_hover).text_color(t.text_normal))
        .relative()
}

/// Folder expander slot used by both file-tree hosts.
pub fn file_tree_row_marker(is_folder: bool, collapsed: bool, theme: &Theme) -> Div {
    div()
        .w(px(file_tree_metrics::MARKER_WIDTH))
        .mr(px(file_tree_metrics::MARKER_GAP))
        .flex_shrink_0()
        .flex()
        .items_center()
        .opacity(theme.tokens.icon_opacity)
        .when(is_folder, |slot| {
            slot.child(icon(
                if collapsed {
                    "chevron-right"
                } else {
                    "chevron-down"
                },
                file_tree_metrics::MARKER_WIDTH,
                theme.tokens.text_faint,
            ))
        })
}

/// Indentation guides at the same rhythm as file-tree row indentation.
pub fn file_tree_indent_guides(depth: usize, theme: &Theme) -> Vec<Div> {
    (0..depth)
        .map(|level| {
            div()
                .absolute()
                .left(px(file_tree_metrics::indent(level)))
                .top_0()
                .bottom_0()
                .w(px(1.))
                .bg(theme.tokens.background_modifier_border)
        })
        .collect()
}

/// The accent wash over a folder that a row is being dragged onto. It bleeds
/// by the row's ring so the folder and its children read as one block.
pub fn file_tree_drag_wash(theme: &Theme) -> Div {
    let mut wash = theme.tokens.interactive_accent;
    wash.a = file_tree_metrics::DRAG_WASH_ALPHA;
    let bleed = file_tree_metrics::ROW_RING;
    div()
        .absolute()
        .top(px(-bleed))
        .left(px(-bleed))
        .right(px(-bleed))
        .bottom(px(-bleed))
        .rounded(px(file_tree_metrics::DRAG_WASH_RADIUS))
        .bg(wash)
}

/// Single-line, ellipsized label slot shared by file-tree rows.
pub fn file_tree_row_label() -> Div {
    div()
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
}

/// Extension tag at the trailing edge of a file-tree row.
pub fn file_tree_row_tag(tag: impl Into<SharedString>, theme: &Theme) -> Div {
    div()
        .flex_shrink_0()
        .ml_2()
        .text_size(px(10.))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(theme.tokens.text_faint)
        .child(tag.into())
}

/// Shared Files dock toolbar frame; hosts provide controls and their actions.
pub fn file_tree_toolbar(theme: &Theme) -> Div {
    div()
        .h(px(HEADER_HEIGHT))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(2.))
        .border_b_1()
        .border_color(theme.tokens.background_modifier_border)
        .relative()
}

/// One shared sort option for the Files tree's host-owned menu.
pub fn file_tree_sort_item(
    prefix: &'static str,
    index: usize,
    label: &'static str,
    selected: bool,
    theme: &Theme,
) -> Stateful<Div> {
    menu_item(prefix, index, None, label, selected, theme)
}

/// Sort menu section divider, paired with [`file_tree_sort_item`].
pub fn file_tree_sort_separator(theme: &Theme) -> Div {
    menu_separator(theme)
}

/// The small label a button shows on hover.
