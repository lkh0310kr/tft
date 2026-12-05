//! Reusable controls shared across TFT views.

use crate::foundation::assets::icon;
use crate::foundation::theme::{Theme, FONT_UI_SMALL, ICON_SIZE};
use gpui::{
    canvas, div, prelude::*, px, AnyView, App, Bounds, Div, ElementId, FontWeight, HighlightStyle,
    Modifiers, Pixels, Render, SharedString, Stateful, StyledText, Window,
};
use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

pub fn hover_row(
    element: Stateful<Div>,
    report: impl Fn(bool, Bounds<Pixels>, Modifiers, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    hover_row_bordered(element, 0.0, report)
}

/// `hover_row` for an element whose own border must be included in the anchor.
pub fn hover_row_bordered(
    element: Stateful<Div>,
    border: f32,
    report: impl Fn(bool, Bounds<Pixels>, Modifiers, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let bounds = Rc::new(Cell::new(Bounds::default()));
    let set_bounds = bounds.clone();
    element
        .relative()
        .child(
            canvas(move |bounds, _, _| set_bounds.set(bounds), |_, _, _, _| {})
                .absolute()
                .top(px(-border))
                .left(px(-border))
                .right(px(-border))
                .bottom(px(-border)),
        )
        .on_hover(move |over, window, cx| {
            report(*over, bounds.get(), window.modifiers(), window, cx)
        })
}

/// The tab shell shared by the native workspace and the GPUI Web composition.
/// The caller supplies tab actions and inner content; active/group colors and
/// geometry remain one implementation.
///
/// Square and full-height, as Zed's tab strip is: the tab fills the title bar's
/// [`HEADER_HEIGHT`] edge to edge, with only the inner content inset.
pub fn find_panel(id: impl Into<ElementId>, theme: &Theme) -> Stateful<Div> {
    div()
        .id(id)
        .key_context("FindPanel")
        .occlude()
        .absolute()
        .top(px(8.))
        .right(px(24.))
        .flex()
        .flex_col()
        .gap_1()
        .p_2()
        .rounded_md()
        .bg(theme.tokens.background_secondary)
        .border_1()
        .border_color(theme.tokens.background_modifier_border)
        .shadow_lg()
        .text_color(theme.tokens.text_normal)
        .font_family(theme.ui_font.clone())
}

/// The vault switcher's popover shell, anchored above the dock footer. Hosts
/// supply their rows; the frame, scroll and anchoring stay identical.
pub fn action_button(label: &'static str, theme: &Theme) -> Stateful<Div> {
    div()
        .id(label)
        .px_3()
        .py_2()
        .rounded_md()
        .bg(theme.tokens.background_modifier_hover)
        .text_size(px(13.))
        .cursor_pointer()
        .hover(|style| style.bg(theme.tokens.background_modifier_hover))
        .child(label)
}

/// The base file-tree row used by the native Explorer and Web workspace.
/// Callers attach their own navigation, rename and context-menu actions.
pub struct Tooltip {
    text: SharedString,
}

impl Render for Tooltip {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.global::<Theme>().clone();
        // Obsidian's `.tooltip`: `--tooltip-color` on `--tooltip-background`
        // under `--tooltip-shadow`, no border (probe of 2026-11-04).
        div()
            .px_2()
            .py_1()
            .rounded_md()
            .bg(theme.tokens.tooltip_background)
            .shadow_md()
            .text_size(px(12.))
            .text_color(theme.tokens.tooltip_color)
            .child(self.text.clone())
    }
}

/// A tooltip builder for `.tooltip(..)`.
pub fn tooltip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView {
    let text: SharedString = text.into();
    move |_, cx| cx.new(|_| Tooltip { text: text.clone() }).into()
}

/// One `clickable-icon`. `glyph` draws a text symbol instead of a Lucide
/// icon; `label` adds the hover tooltip; `active` paints the hover wash and
/// the focused icon colour.
#[allow(clippy::too_many_arguments)]
fn icon_button_in(
    id: impl Into<ElementId>,
    group: SharedString,
    glyph: Option<&'static str>,
    name: &'static str,
    label: Option<SharedString>,
    active: bool,
    width: f32,
    height: f32,
    icon_size: f32,
    font_size: f32,
    theme: &Theme,
) -> Stateful<Div> {
    let t = &theme.tokens;
    let color = if active { t.text_normal } else { t.text_muted };
    let opacity = if active {
        t.icon_opacity_active
    } else {
        t.icon_opacity
    };
    let mut button = div()
        .id(id)
        .group(group.clone())
        .flex_shrink_0()
        .w(px(width))
        .h(px(height))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .cursor_pointer()
        .when(active, |d| d.bg(t.background_modifier_hover))
        .when_some(label, |d, text| d.tooltip(tooltip(text)));
    button = match glyph {
        Some(glyph) => button
            .text_size(px(font_size))
            .text_color(color)
            .hover(|s| s.bg(t.background_modifier_hover).text_color(t.text_muted))
            .child(glyph),
        None => button.hover(|s| s.bg(t.background_modifier_hover)).child(
            icon(name, icon_size, color)
                .opacity(opacity)
                .group_hover(group, |s| {
                    s.opacity(t.icon_opacity_hover).text_color(t.text_muted)
                }),
        ),
    };
    button
}

/// The view header's back/forward/link buttons: 28 by 24, no tooltip.
pub fn icon_button(id: &'static str, name: &'static str, theme: &Theme) -> Stateful<Div> {
    icon_button_in(
        id,
        id.into(),
        None,
        name,
        None,
        false,
        28.,
        24.,
        ICON_SIZE,
        13.,
        theme,
    )
}

/// Icon button with a caller-generated ID for repeated controls such as pane headers.
pub fn icon_button_with_id(
    id: impl Into<ElementId>,
    group: impl Into<SharedString>,
    name: &'static str,
    theme: &Theme,
) -> Stateful<Div> {
    icon_button_in(
        id,
        group.into(),
        None,
        name,
        None,
        false,
        28.,
        24.,
        ICON_SIZE,
        13.,
        theme,
    )
}

/// The Files header buttons: [`icon_button`] with a tooltip and the
/// `is-active` state.
pub fn header_button(
    id: &'static str,
    name: &'static str,
    label: &'static str,
    active: bool,
    theme: &Theme,
) -> Stateful<Div> {
    icon_button_in(
        id,
        id.into(),
        None,
        name,
        Some(label.into()),
        active,
        28.,
        24.,
        ICON_SIZE,
        13.,
        theme,
    )
}

/// Header button with a caller-generated ID for repeated pane actions.
pub fn header_button_with_id(
    id: impl Into<ElementId>,
    group: impl Into<SharedString>,
    name: &'static str,
    label: impl Into<SharedString>,
    active: bool,
    theme: &Theme,
) -> Stateful<Div> {
    icon_button_in(
        id,
        group.into(),
        None,
        name,
        Some(label.into()),
        active,
        28.,
        24.,
        ICON_SIZE,
        13.,
        theme,
    )
}

/// A 32 px canvas-menu button with a tooltip.
pub fn canvas_icon_button(
    id: (&'static str, usize),
    group: SharedString,
    name: &'static str,
    label: &'static str,
    theme: &Theme,
) -> Stateful<Div> {
    icon_button_in(
        id,
        group,
        None,
        name,
        Some(label.into()),
        false,
        32.,
        32.,
        ICON_SIZE,
        13.,
        theme,
    )
}

/// A PDF toolbar button: the `clickable-icon` at `width` × `height`, with
/// its enabled, active and tooltip states. The caller adds the click.
#[allow(clippy::too_many_arguments)]
pub fn toolbar_button(
    id: &'static str,
    name: &str,
    tip: &'static str,
    enabled: bool,
    active: bool,
    width: f32,
    height: f32,
    icon_size: f32,
    radius: f32,
    theme: &Theme,
) -> Stateful<Div> {
    let t = &theme.tokens;
    div()
        .id(id)
        .group(id)
        .w(px(width))
        .h(px(height))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(radius))
        .when(active, |d| d.bg(t.background_modifier_active_hover))
        .when(enabled, |d| {
            d.cursor_pointer()
                .hover(|s| s.bg(t.background_modifier_hover))
        })
        .tooltip(tooltip(tip))
        .child(if !enabled {
            icon(name, icon_size, t.text_faint)
        } else if active {
            icon(name, icon_size, t.interactive_accent).opacity(t.icon_opacity_active)
        } else {
            icon(name, icon_size, t.text_muted)
                .opacity(t.icon_opacity)
                .group_hover(id, |s| {
                    s.opacity(t.icon_opacity_hover).text_color(t.text_muted)
                })
        })
}

/// The graph view's text-glyph buttons.
pub fn glyph_button(
    id: impl Into<ElementId>,
    glyph: &'static str,
    size: f32,
    font_size: f32,
    theme: &Theme,
) -> Stateful<Div> {
    icon_button_in(
        id,
        SharedString::from(glyph),
        Some(glyph),
        "",
        None,
        false,
        size,
        size,
        font_size,
        font_size,
        theme,
    )
}

/// Obsidian's `.menu`: the menu background in a border-coloured frame,
/// rows in the normal text colour at the small UI size.
pub fn menu_panel(id: impl Into<ElementId>, theme: &Theme) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_col()
        .bg(theme.tokens.background_secondary)
        .border_1()
        .border_color(theme.tokens.background_modifier_border_hover)
        .rounded_md()
        .shadow_lg()
        .text_size(px(FONT_UI_SMALL))
        .text_color(theme.tokens.text_normal)
}

/// The hairline between two menu sections.
pub fn menu_separator(theme: &Theme) -> Div {
    div()
        .my_1()
        .h(px(1.))
        .bg(theme.tokens.background_modifier_border)
}

/// A menu row: the hover wash, the 3 px horizontal inset and the icon gap
/// every menu's items share.
pub fn menu_row(id: impl Into<ElementId>, theme: &Theme) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap_2()
        .px_3()
        .py_1()
        .cursor_pointer()
        .text_color(theme.tokens.text_normal)
        .hover(|s| s.bg(theme.tokens.background_modifier_hover))
}

/// The panel a prompt, picker or chooser floats in, at `width` pixels.
pub fn modal_panel(id: impl Into<ElementId>, width: f32, theme: &Theme) -> Stateful<Div> {
    div()
        .id(id)
        .w(px(width))
        .flex()
        .flex_col()
        .bg(theme.tokens.background_primary)
        .border_1()
        .border_color(theme.tokens.background_modifier_border_hover)
        .rounded_lg()
        .shadow_lg()
}

/// Shared frame for file and command palettes.
pub fn palette_panel(id: impl Into<ElementId>, width: f32, theme: &Theme) -> Stateful<Div> {
    modal_panel(id, width, theme).overflow_hidden()
}

/// Search field slot shared by both palettes: the field sits flat on the
/// panel, with no divider under it.
pub fn palette_search_slot(_theme: &Theme) -> Div {
    div().w_full().px(px(6.)).py(px(4.))
}

/// Inset list region shared by both palettes.
pub fn palette_results_slot() -> Div {
    div().w_full().px(px(6.)).py(px(6.))
}

/// Empty-state row shared by palette result lists.
pub fn palette_empty_state(message: impl Into<SharedString>, theme: &Theme) -> Div {
    div()
        .h(px(38.))
        .px(px(10.))
        .flex()
        .items_center()
        .text_size(px(12.))
        .text_color(theme.tokens.text_muted)
        .child(message.into())
}

/// Applies the shared bold treatment to file-switcher query matches.
pub fn palette_highlighted_label(
    text: impl Into<SharedString>,
    ranges: &[Range<usize>],
) -> StyledText {
    let highlights: Vec<(Range<usize>, HighlightStyle)> = ranges
        .iter()
        .map(|range| {
            (
                range.clone(),
                HighlightStyle {
                    font_weight: Some(FontWeight::BOLD),
                    ..HighlightStyle::default()
                },
            )
        })
        .collect();
    StyledText::new(text.into()).with_highlights(highlights)
}

/// Shared label and optional detail layout for file-switcher result rows.
pub fn palette_result_text(
    label: impl IntoElement,
    detail: Option<SharedString>,
    muted: bool,
    theme: &Theme,
) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_row()
        .items_center()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(14.))
                .text_color(if muted {
                    theme.tokens.text_muted
                } else {
                    theme.tokens.text_normal
                })
                .whitespace_nowrap()
                .overflow_hidden()
                .text_ellipsis()
                .child(label),
        )
        .children(detail.map(|detail| {
            div()
                .max_w(px(220.))
                .flex_shrink_0()
                .overflow_hidden()
                .text_ellipsis()
                .text_size(px(11.))
                .text_color(theme.tokens.text_muted)
                .child(detail)
        }))
}

/// A palette result row. The caller supplies its contents and click action.
pub fn palette_result_row(
    id: impl Into<ElementId>,
    selected: bool,
    theme: &Theme,
) -> Stateful<Div> {
    div()
        .id(id)
        .w_full()
        .h(px(38.))
        .px(px(10.))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(10.))
        .rounded(px(4.))
        .cursor_pointer()
        .when(selected, |d| d.bg(theme.tokens.background_modifier_hover))
        .hover(|s| s.bg(theme.tokens.background_modifier_hover))
}

/// A dialog's panel: the secondary background in a border-coloured frame,
/// the large radius and shadow every one of TFT's dialogs shares.
pub fn dialog_panel(id: &'static str, width: f32, theme: &Theme) -> Stateful<Div> {
    div()
        .id(id)
        .w(px(width))
        .flex()
        .flex_col()
        .p_4()
        .bg(theme.tokens.background_secondary)
        .border_1()
        .border_color(theme.tokens.background_modifier_border)
        .rounded_lg()
        .shadow_lg()
}

/// The title row of a [`dialog_panel`], with its close button.
pub fn dialog_header(
    id: &'static str,
    title: &'static str,
    theme: &Theme,
    on_close: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .child(
            div()
                .text_size(px(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.tokens.text_normal)
                .child(title),
        )
        .child(
            div()
                .id((id, 1usize))
                .size(px(24.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .cursor_pointer()
                .hover(|s| s.bg(theme.tokens.background_modifier_hover))
                .on_click(on_close)
                .child(icon("x", 16., theme.tokens.text_muted)),
        )
}

/// A dialog button: `primary` is Obsidian's `mod-cta`, `error` its
/// `mod-destructive` accent.
pub fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    primary: bool,
    error: bool,
    theme: &Theme,
) -> Stateful<Div> {
    let label: SharedString = label.into();
    div()
        .id(id)
        .h(px(30.))
        .px(px(14.))
        .flex()
        .items_center()
        .rounded(px(5.))
        .cursor_pointer()
        .text_size(px(FONT_UI_SMALL))
        .when(primary && !error, |d| {
            d.bg(theme.tokens.interactive_accent)
                .text_color(theme.tokens.text_on_accent)
                .hover(|s| s.bg(theme.tokens.interactive_accent))
        })
        .when(error, |d| {
            d.bg(theme.tokens.background_modifier_error)
                .text_color(theme.tokens.text_on_accent)
        })
        .when(!primary && !error, |d| {
            d.bg(theme.tokens.background_modifier_hover)
                .text_color(theme.tokens.text_normal)
                .hover(|s| s.bg(theme.tokens.interactive_hover))
        })
        .child(label)
}

/// The keyboard focus ring drawn over a row.
pub fn focus_ring(radius: f32, theme: &Theme) -> Div {
    div()
        .absolute()
        .inset_0()
        .rounded(px(radius))
        .border_2()
        .border_color(theme.tokens.background_modifier_border_focus)
}

/// Obsidian's 34 by 19 settings toggle.
pub fn toggle(id: (&'static str, usize), on: bool, theme: &Theme) -> Stateful<Div> {
    toggle_with_id(id, on, theme)
}

/// [`toggle`] with an id a settings key can build rather than a static tuple.
pub fn toggle_with_id(id: impl Into<ElementId>, on: bool, theme: &Theme) -> Stateful<Div> {
    div()
        .id(id)
        .flex_shrink_0()
        .relative()
        .w(px(34.))
        .h(px(19.))
        .rounded_full()
        .bg(if on {
            theme.tokens.interactive_accent
        } else {
            theme.tokens.background_modifier_border_hover
        })
        .cursor_pointer()
        .child(
            div()
                .absolute()
                .top(px(2.))
                .left(px(if on { 17. } else { 2. }))
                .size(px(15.))
                .rounded_full()
                .bg(theme.tokens.text_on_accent),
        )
}

/// A menu in Obsidian's shape.
pub fn menu(id: &'static str, theme: &Theme) -> Stateful<Div> {
    menu_panel(id, theme)
        .min_w(px(172.))
        .p(px(6.))
        .rounded(px(8.))
        .occlude()
}

/// One `menu-item` with an optional icon or check.
pub fn menu_item(
    prefix: &'static str,
    ix: usize,
    icon_name: Option<&'static str>,
    title: &'static str,
    checked: bool,
    theme: &Theme,
) -> Stateful<Div> {
    menu_item_with_enabled(prefix, ix, icon_name, title, checked, true, theme)
}

/// A menu item with a shared disabled appearance. Disabled rows do not react
/// to hover and use the muted text/icon tokens.
pub fn menu_item_with_enabled(
    prefix: &'static str,
    ix: usize,
    icon_name: Option<&'static str>,
    title: impl Into<SharedString>,
    checked: bool,
    enabled: bool,
    theme: &Theme,
) -> Stateful<Div> {
    let icon_color = if enabled {
        theme.tokens.text_muted
    } else {
        theme.tokens.text_faint
    };
    let glyph: Option<gpui::Svg> = if checked {
        Some(icon("check", 14., icon_color))
    } else {
        icon_name.map(|n| icon(n, ICON_SIZE, icon_color))
    };
    div()
        .id((prefix, ix))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .px(px(8.))
        .py(px(4.))
        .rounded(px(4.))
        .when(enabled, |row| {
            row.cursor_pointer()
                .hover(|s| s.bg(theme.tokens.background_modifier_hover))
        })
        .when(!enabled, |row| {
            row.cursor_default().text_color(theme.tokens.text_faint)
        })
        .child(
            div()
                .w(px(16.))
                .h(px(16.))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .children(glyph),
        )
        .child(div().whitespace_nowrap().child(title.into()))
}
