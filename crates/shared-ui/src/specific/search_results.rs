//! Search result rows shared by the Desktop search pane and Web.

use gpui::{div, prelude::*, px, relative, Div, ElementId, SharedString, Stateful, StyledText};

use crate::component::controls::focus_ring;
use crate::foundation::assets::icon;
use crate::foundation::theme::{Theme, FONT_UI_SMALL, FONT_UI_SMALLER};

const FILE_ROW_HEIGHT: f32 = 25.;
const FILE_ROW_RADIUS: f32 = 8.;
const FILE_ROW_GAP: f32 = 2.;
const FILE_ROW_LEFT_PAD: f32 = 24.;
const FILE_ROW_RIGHT_PAD: f32 = 8.;
const FILE_ROW_CHEVRON_INSET: f32 = 4.;
const FILE_ROW_CHEVRON_SLOT: f32 = 16.;
const FILE_ROW_CHEVRON_SIZE: f32 = 10.;
const FILE_ROW_COUNT_GAP: f32 = 8.;
const MATCH_TOP: f32 = 4.;
const MATCH_BOTTOM: f32 = 8.;
const MATCH_RADIUS: f32 = 4.;
const MATCH_PAD_X: f32 = 12.;
const MATCH_PAD_Y: f32 = 8.;
const MATCH_LINE_HEIGHT: f32 = 1.3;

/// One file's header row: chevron, highlighted name and result count.
pub fn search_file_row(
    id: impl Into<ElementId>,
    name: StyledText,
    count: SharedString,
    collapsed: bool,
    focused: bool,
    selected: bool,
    theme: &Theme,
) -> Stateful<Div> {
    div()
        .id(id)
        .relative()
        .w_full()
        .h(px(FILE_ROW_HEIGHT))
        .mb(px(FILE_ROW_GAP))
        .pl(px(FILE_ROW_LEFT_PAD))
        .pr(px(FILE_ROW_RIGHT_PAD))
        .flex()
        .flex_row()
        .items_center()
        .rounded(px(FILE_ROW_RADIUS))
        .cursor_pointer()
        .when(selected, |d| d.bg(theme.tokens.background_modifier_hover))
        .hover(|s| s.bg(theme.tokens.background_modifier_hover))
        .child(
            div()
                .absolute()
                .left(px(FILE_ROW_CHEVRON_INSET))
                .top(px(0.))
                .w(px(FILE_ROW_CHEVRON_SLOT))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .opacity(theme.tokens.icon_opacity)
                .child(icon(
                    if collapsed {
                        "chevron-right"
                    } else {
                        "chevron-down"
                    },
                    FILE_ROW_CHEVRON_SIZE,
                    theme.tokens.text_faint,
                )),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(FONT_UI_SMALL))
                .text_color(theme.tokens.text_normal)
                .whitespace_nowrap()
                .overflow_hidden()
                .text_ellipsis()
                .child(name),
        )
        .child(
            div()
                .flex_shrink_0()
                .pl(px(FILE_ROW_COUNT_GAP))
                .text_size(px(FONT_UI_SMALLER))
                .text_color(theme.tokens.text_faint)
                .child(count),
        )
        .children(focused.then(|| focus_ring(8., theme)))
}

/// One `search-result-file-match` row in its file's card.
pub fn search_match_row(
    id: impl Into<ElementId>,
    text: StyledText,
    first: bool,
    last: bool,
    focused: bool,
    selected: bool,
    theme: &Theme,
) -> Stateful<Div> {
    let wash = theme.tokens.text_selection;
    let light = !theme.dark;
    div()
        .id(id)
        .group("search-match")
        .relative()
        .w_full()
        .bg(theme.tokens.background_primary)
        .when(selected, |d| d.bg(wash))
        .when(first, |d| d.mt(px(MATCH_TOP)).rounded_t(px(MATCH_RADIUS)))
        .when(last, |d| d.mb(px(MATCH_BOTTOM)).rounded_b(px(MATCH_RADIUS)))
        .when(light, |d| {
            d.border_l_1()
                .border_r_1()
                .border_color(theme.tokens.background_modifier_border)
        })
        .when(light && first, |d| d.border_t_1())
        .when(light && last, |d| d.border_b_1())
        .when(!first, |d| {
            d.border_t_1()
                .border_color(theme.tokens.background_modifier_border)
        })
        .pl(px(MATCH_PAD_X))
        .pr(px(MATCH_PAD_X))
        .py(px(MATCH_PAD_Y))
        .cursor_pointer()
        .hover(move |s| s.bg(wash))
        .child(
            div()
                .text_size(px(FONT_UI_SMALLER))
                .line_height(relative(MATCH_LINE_HEIGHT))
                .text_color(theme.tokens.text_muted)
                .group_hover("search-match", |s| s.text_color(theme.tokens.text_normal))
                .child(text),
        )
        .children(focused.then(|| focus_ring(MATCH_RADIUS, theme)))
}
