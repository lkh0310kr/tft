//! TFT workspace shell controls shared by Desktop and Web.

use crate::component::controls::*;
use crate::foundation::assets::icon;
use crate::foundation::theme::{Theme, FONT_UI_MEDIUM, FONT_UI_SMALL, HEADER_HEIGHT, ICON_SIZE};
use gpui::{
    anchored, deferred, div, point, prelude::*, px, relative, Animation, AnimationExt, AnyElement,
    Bounds, Div, ElementId, HighlightStyle, Pixels, SharedString, Stateful,
};
use std::ops::Range;
use std::time::Duration;
use tft_workspace::SplitDirection;

pub fn workspace_tab(
    id: impl Into<ElementId>,
    active: bool,
    group_active: bool,
    theme: &Theme,
) -> Stateful<Div> {
    div()
        .id(id)
        .group("tab")
        .flex()
        .flex_row()
        .h(px(HEADER_HEIGHT))
        .w(px(200.))
        .flex_shrink_0()
        .relative()
        .bg(if active {
            theme.tokens.background_primary
        } else {
            theme.tokens.background_secondary
        })
        .text_size(px(FONT_UI_SMALL))
        .text_color(if active && group_active {
            theme.tokens.text_normal
        } else {
            theme.tokens.text_muted
        })
}

/// Outer frame for a workspace tab strip. Hosts add their corner treatment,
/// navigation controls, tabs, and platform window controls as children.
pub fn workspace_tab_strip_shell(theme: &Theme) -> Div {
    div()
        .flex()
        .flex_row()
        .items_end()
        .h(px(HEADER_HEIGHT))
        .bg(theme.tokens.background_secondary)
        .relative()
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .h(px(1.))
                .bg(theme.tokens.background_modifier_border),
        )
}

/// Shared title/close area inside a workspace tab. The caller supplies the
/// title and close action while padding and inactive hover treatment stay in
/// one place.
pub fn workspace_tab_inner(active: bool, theme: &Theme) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4.))
        .pl(px(10.))
        .pr(px(8.))
        .when(!active, |container| {
            container.group_hover("tab", |style| {
                style.bg(theme.tokens.background_modifier_hover)
            })
        })
}

/// Shared title truncation and close-slot layout inside a workspace tab.
/// Hosts keep their own close/pin actions and provide the resulting elements.
pub fn workspace_tab_content(
    title: impl IntoElement,
    close_slot: impl IntoElement,
    active: bool,
    theme: &Theme,
) -> Div {
    workspace_tab_inner(active, theme)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .whitespace_nowrap()
                .overflow_hidden()
                .text_ellipsis()
                .child(title),
        )
        .child(close_slot)
}

/// Shared close/pin slot for a workspace tab. Hosts attach close or unpin
/// behavior to the returned button.
pub fn workspace_tab_close_button(
    id: impl Into<ElementId>,
    active: bool,
    pinned: bool,
    theme: &Theme,
) -> Stateful<Div> {
    div()
        .id(id)
        .group("tab-close")
        .flex_shrink_0()
        .w(px(18.))
        .h(px(18.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(2.))
        .cursor_pointer()
        .when(!active && !pinned, |button| {
            button
                .invisible()
                .group_hover("tab", |style| style.visible())
        })
        .child(
            icon(
                if pinned { "pin" } else { "x" },
                14.,
                theme.tokens.text_muted,
            )
            .group_hover("tab-close", |style| {
                style.text_color(theme.tokens.text_normal)
            }),
        )
}

/// The inactive tab's hairline divider, deferred by the host so the next tab's
/// opaque surface cannot cover its center pixel.
pub fn workspace_tab_divider(theme: &Theme) -> Div {
    div()
        .absolute()
        .right(px(-0.5))
        .top_0()
        .w(px(1.))
        .h_full()
        .bg(theme.tokens.background_modifier_border_hover)
}

/// Accent insertion marker shown while dragging a tab through a strip.
pub fn workspace_tab_drop_indicator(after: bool, theme: &Theme) -> Div {
    div()
        .absolute()
        .when(after, |marker| marker.right(px(-3.)))
        .when(!after, |marker| marker.left(px(-3.)))
        .bottom(px(6.))
        .w(px(6.))
        .h(px(25.))
        .rounded(px(3.))
        .bg(theme.tokens.interactive_accent)
}

/// Shared square new-tab button; the host supplies the tab-creation action.
pub fn workspace_new_tab_button(id: impl Into<ElementId>, theme: &Theme) -> Stateful<Div> {
    div()
        .id(id)
        .flex_shrink_0()
        .ml(px(2.))
        .w(px(32.))
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(0.))
        .cursor_pointer()
        .group("new-tab")
        .hover(|style| style.bg(theme.tokens.background_modifier_hover))
        .child(
            icon("plus", ICON_SIZE, theme.tokens.text_muted)
                .opacity(theme.tokens.icon_opacity)
                .group_hover("new-tab", |style| {
                    style
                        .opacity(theme.tokens.icon_opacity_hover)
                        .text_color(theme.tokens.text_muted)
                }),
        )
}

/// Horizontal, shrinkable tab viewport shared by each host's tab strip.
pub fn workspace_tab_strip_scroll(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_row()
        .items_end()
        .flex_1()
        .min_w(px(0.))
        .h_full()
        .overflow_x_scroll()
}

/// The horizontal tab viewport, its host-provided tab elements, the new-tab
/// action, and an optional trailing host control in one shared composition.
pub fn workspace_tab_strip_tabs(
    id: impl Into<ElementId>,
    tabs: impl IntoIterator<Item = AnyElement>,
    new_tab: impl IntoElement,
    trailing: Option<AnyElement>,
) -> Stateful<Div> {
    let strip = workspace_tab_strip_scroll(id).children(tabs).child(new_tab);
    if let Some(trailing) = trailing {
        strip.child(trailing)
    } else {
        strip
    }
}

/// Fixed history-control cell at the start of a workspace tab strip.
/// Hosts attach their own back/forward actions to the two icon buttons.
pub fn workspace_tab_history_controls(back: impl IntoElement, forward: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .h_full()
        .gap(px(0.))
        .pl(px(4.))
        .pr(px(4.))
        .child(back)
        .child(forward)
}

/// Navigation controls and their divider, shared by each host's tab strip.
pub fn workspace_tab_strip_navigation(
    back: impl IntoElement,
    forward: impl IntoElement,
    theme: &Theme,
) -> Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .h_full()
        .child(workspace_tab_history_controls(back, forward))
        .child(workspace_tab_strip_divider(theme))
}

/// Base flex layout for a row or column of workspace groups.
pub fn workspace_split_container(
    id: impl Into<ElementId>,
    direction: SplitDirection,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .size_full()
        .min_w_0()
        .min_h_0()
        .overflow_hidden()
        .when(direction == SplitDirection::Vertical, |layout| {
            layout.flex_row()
        })
        .when(direction == SplitDirection::Horizontal, |layout| {
            layout.flex_col()
        })
}

/// Where a tab dragged over a pane's content would land. The outer band on
/// each side splits; the middle joins the tab strip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceDropZone {
    Center,
    Left,
    Right,
    Top,
    Bottom,
}

impl WorkspaceDropZone {
    /// The nearest edge inside the split band, otherwise the centre.
    pub fn at(bounds: Bounds<Pixels>, position: gpui::Point<Pixels>) -> Self {
        const EDGE_SHARE: f32 = 0.3;
        let w = f32::from(bounds.size.width);
        let h = f32::from(bounds.size.height);
        let x = f32::from(position.x - bounds.origin.x);
        let y = f32::from(position.y - bounds.origin.y);
        let band = w.min(h) * EDGE_SHARE;
        let edges = [
            (WorkspaceDropZone::Left, x),
            (WorkspaceDropZone::Right, w - x),
            (WorkspaceDropZone::Top, y),
            (WorkspaceDropZone::Bottom, h - y),
        ];
        let (zone, distance) = edges
            .into_iter()
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap_or((WorkspaceDropZone::Center, 0.0));
        if distance < band {
            zone
        } else {
            WorkspaceDropZone::Center
        }
    }

    /// The split a side zone makes, and whether the new pane goes after the
    /// pane it was dropped on.
    pub fn split(self) -> Option<(SplitDirection, bool)> {
        match self {
            WorkspaceDropZone::Center => None,
            WorkspaceDropZone::Left => Some((SplitDirection::Vertical, false)),
            WorkspaceDropZone::Right => Some((SplitDirection::Vertical, true)),
            WorkspaceDropZone::Top => Some((SplitDirection::Horizontal, false)),
            WorkspaceDropZone::Bottom => Some((SplitDirection::Horizontal, true)),
        }
    }
}

/// The wash and half-pane outline shown under a dragged tab.
pub fn workspace_drop_zone_overlay(zone: WorkspaceDropZone, theme: &Theme) -> Div {
    let half = relative(0.5);
    div()
        .absolute()
        .bg(theme.tokens.interactive_accent.opacity(0.12))
        .border_2()
        .border_color(theme.tokens.interactive_accent)
        .rounded(px(6.))
        .map(|d| match zone {
            WorkspaceDropZone::Center => d.top_0().left_0().right_0().bottom_0(),
            WorkspaceDropZone::Left => d.top_0().left_0().bottom_0().w(half),
            WorkspaceDropZone::Right => d.top_0().right_0().bottom_0().w(half),
            WorkspaceDropZone::Top => d.top_0().left_0().right_0().h(half),
            WorkspaceDropZone::Bottom => d.bottom_0().left_0().right_0().h(half),
        })
}

/// The draggable divider between two split panes. The accent appears on hover,
/// active press and while dragging; hosts attach their own drag payload.
pub fn workspace_split_divider(direction: SplitDirection, dragging: bool, theme: &Theme) -> Div {
    let accent = theme.tokens.interactive_accent;
    div()
        .absolute()
        .occlude()
        .when(direction == SplitDirection::Vertical, |d| {
            d.left(px(0.))
                .top_0()
                .h_full()
                .w(px(3.))
                .cursor_col_resize()
        })
        .when(direction == SplitDirection::Horizontal, |d| {
            d.top(px(0.))
                .left_0()
                .w_full()
                .h(px(3.))
                .cursor_row_resize()
        })
        .hover(move |s| s.bg(accent))
        .when(dragging, move |d| d.bg(accent))
}

/// Base geometry and separator for one group inside a workspace split.
pub fn workspace_split_cell(direction: SplitDirection, separated: bool, theme: &Theme) -> Div {
    div()
        .relative()
        .min_w_0()
        .min_h_0()
        .overflow_hidden()
        .when(separated && direction == SplitDirection::Vertical, |cell| {
            cell.border_l_1()
        })
        .when(
            separated && direction == SplitDirection::Horizontal,
            |cell| cell.border_t_1(),
        )
        .when(separated, |cell| {
            cell.border_color(theme.tokens.background_modifier_border)
        })
}

/// Hairline separating history navigation from the horizontally scrolling tabs.
pub fn workspace_tab_strip_divider(theme: &Theme) -> Div {
    div()
        .h_full()
        .w(px(1.))
        .flex_shrink_0()
        .bg(theme.tokens.background_modifier_border_hover)
}

/// Shared geometry and typography for the document header below a workspace tab strip.
/// Desktop and Web provide their own navigation and view actions as children.
pub fn workspace_view_header(theme: &Theme) -> Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .h(px(HEADER_HEIGHT))
        .border_b_1()
        .border_color(theme.tokens.background_modifier_border)
        .pr(px(16.))
        .gap(px(10.))
        .text_size(px(FONT_UI_SMALL))
        .text_color(theme.tokens.text_normal)
}

/// Shared document-header assembly. The host supplies the breadcrumb/title
/// lane and the platform-specific tool lane.
pub fn workspace_document_header(
    title_lane: impl IntoElement,
    tools_lane: impl IntoElement,
    theme: &Theme,
) -> Div {
    workspace_view_header(theme)
        .child(title_lane)
        .child(tools_lane)
}

/// Shared breadcrumb and title lane below a workspace tab strip.
pub fn workspace_view_header_title() -> Div {
    div()
        .flex_1()
        .min_w_0()
        .pl(px(12.))
        .flex()
        .flex_row()
        .items_center()
        .gap_1()
        .whitespace_nowrap()
        .overflow_hidden()
}

/// Shared tool lane at the end of a workspace document header.
pub fn workspace_view_header_tools(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_row()
        .h_full()
        .items_center()
        .pl(px(10.))
        .gap(px(2.))
}

/// Shared selector button for the force graph and radial tree engines.
/// Hosts attach their own navigation action while sharing icon and selected styling.
pub fn workspace_graph_engine_button(
    id: impl Into<ElementId>,
    group: impl Into<SharedString>,
    radial_tree: bool,
    selected: bool,
    theme: &Theme,
) -> Stateful<Div> {
    icon_button_with_id(
        id,
        group,
        if radial_tree {
            "folder-tree"
        } else {
            "git-fork"
        },
        theme,
    )
    .when(selected, |button| {
        button.bg(theme.tokens.background_modifier_hover)
    })
}

/// One folder label in a document breadcrumb; the host attaches navigation.
pub fn workspace_breadcrumb_item(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    theme: &Theme,
) -> Stateful<Div> {
    div()
        .id(id)
        .px(px(4.))
        .py(px(3.))
        .rounded(px(4.))
        .cursor_pointer()
        .hover(|style| style.bg(theme.tokens.background_modifier_hover))
        .child(
            div()
                .text_color(theme.tokens.text_muted)
                .child(label.into()),
        )
}

/// Slash separator between folder crumbs and the current document title.
pub fn workspace_breadcrumb_separator(theme: &Theme) -> Div {
    div()
        .px(px(2.))
        .text_color(theme.tokens.text_muted)
        .child("/")
}

/// Lays out breadcrumb buttons and separators with one shared trail geometry.
pub fn workspace_breadcrumb_trail(
    items: impl IntoIterator<Item = AnyElement>,
    theme: &Theme,
) -> Div {
    let mut items = items.into_iter().peekable();
    let mut trail = div().flex().flex_row().items_center().whitespace_nowrap();
    while let Some(item) = items.next() {
        trail = trail.child(item);
        if items.peek().is_some() {
            trail = trail.child(workspace_breadcrumb_separator(theme));
        }
    }
    trail
}

/// Centered empty-tab content shared by the native and Web workspaces.
/// Hosts add their own available actions so platform-specific commands stay
/// with the host while spacing, typography, and hover treatment stay aligned.
pub fn workspace_empty_tab(theme: &Theme) -> Div {
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .text_color(theme.tokens.text_muted)
}

/// Shared action-list geometry for an empty workspace tab. Hosts decide which
/// actions their platform supports and provide the corresponding rows.
pub fn workspace_empty_action_list(actions: impl IntoIterator<Item = AnyElement>) -> Div {
    div().w(px(240.)).flex().flex_col().children(actions)
}

/// One transient message in the workspace's bottom-right notice stack.
pub fn notice_toast(text: impl Into<SharedString>, theme: &Theme) -> Div {
    div()
        .max_w(px(360.))
        .px_3()
        .py_1()
        .rounded_md()
        .bg(theme.tokens.background_secondary)
        .border_1()
        .border_color(theme.tokens.background_modifier_border)
        .text_size(px(12.))
        .text_color(theme.tokens.text_normal)
        .child(text.into())
}

/// Centered notice used when a restored workspace view is not implemented by
/// the current host. The host supplies the available follow-up action.
pub fn workspace_notice(
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    action: impl IntoElement,
    theme: &Theme,
) -> Div {
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .text_color(theme.tokens.text_muted)
        .child(
            div()
                .w(px(360.))
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .text_size(px(FONT_UI_MEDIUM))
                        .text_color(theme.tokens.text_normal)
                        .child(title.into()),
                )
                .child(
                    div()
                        .text_size(px(FONT_UI_SMALL))
                        .text_center()
                        .child(detail.into()),
                )
                .child(div().pt_2().child(action.into_element())),
        )
}

/// Full-surface placeholder for a document whose body is still being
/// fetched. Hosts must draw this instead of an editor over an absent body:
/// an empty editor would look editable and could be written back over the
/// real note.
pub fn workspace_loading_notice(
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    theme: &Theme,
) -> Div {
    let accent = theme.tokens.interactive_accent;
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_2()
        .text_color(theme.tokens.text_muted)
        .child(
            div()
                .text_size(px(FONT_UI_MEDIUM))
                .text_color(theme.tokens.text_normal)
                .child(title.into()),
        )
        .child(
            div()
                .text_size(px(FONT_UI_SMALL))
                .text_center()
                .child(detail.into()),
        )
        .child(
            div()
                .mt_1()
                .w(px(180.))
                .h(px(2.))
                .overflow_hidden()
                .rounded_full()
                .bg(accent.opacity(0.16))
                .child(
                    div()
                        .h_full()
                        .w(relative(0.32))
                        .rounded_full()
                        .bg(accent)
                        .with_animation(
                            SharedString::from("workspace-loading-indicator"),
                            Animation::new(Duration::from_millis(1100)).repeat(),
                            |segment, delta| segment.left(relative(delta * 0.68)),
                        ),
                ),
        )
}

/// Shared search surface used by the workspace Search view and the Files dock.
pub fn workspace_search_view(
    id: impl Into<ElementId>,
    input: impl IntoElement,
    controls: impl IntoElement,
    results: impl IntoElement,
    theme: &Theme,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_col()
        .size_full()
        .bg(theme.tokens.background_primary)
        .child(
            div()
                .w_full()
                .px_2()
                .py_1()
                .flex()
                .items_center()
                .gap(px(4.))
                .child(div().flex_1().min_w_0().child(input))
                .child(controls),
        )
        .child(div().flex_1().min_h_0().child(results))
}

/// One action in the shared empty-tab list. Callers attach their command or
/// platform event with `on_click`.
pub fn workspace_empty_action(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    hotkey: Option<SharedString>,
    theme: &Theme,
) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(id)
        .w_full()
        .h(px(36.))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .px(px(8.))
        .rounded(px(4.))
        .cursor_pointer()
        .hover(|style| style.bg(theme.tokens.background_modifier_hover))
        .text_size(px(FONT_UI_SMALL))
        .child(div().text_color(theme.tokens.text_normal).child(label))
        .children(hotkey.map(|keys| div().text_color(theme.tokens.text_faint).child(keys)))
}

/// Base layout for the left workspace dock. Hosts provide the width and add
/// their own resize handle, window controls, and dock contents.
pub fn workspace_sidebar(width: Pixels, theme: &Theme) -> Div {
    div()
        .relative()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .w(width)
        .h_full()
        .bg(theme.tokens.background_secondary)
}

/// Shared left-dock composition. Hosts provide their platform header, panel,
/// profile footer, and resize interaction while the dock's vertical layout
/// stays consistent.
pub fn workspace_sidebar_shell(
    width: Pixels,
    header: impl IntoElement,
    panel: impl IntoElement,
    footer: impl IntoElement,
    resize_handle: impl IntoElement,
    theme: &Theme,
) -> Div {
    workspace_sidebar(width, theme)
        .child(header)
        .child(div().flex_1().min_h_0().overflow_hidden().child(panel))
        .child(footer)
        .child(resize_handle)
}

/// Shared footer row at the bottom of the workspace dock.
pub fn workspace_sidebar_footer(theme: &Theme) -> Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .flex_shrink_0()
        .h(px(HEADER_HEIGHT))
        .px(px(8.))
        .gap(px(2.))
        .border_t_1()
        .border_color(theme.tokens.background_modifier_border)
}

/// Vault profile button shared by native and browser workspace footers.
pub fn workspace_sidebar_profile_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    theme: &Theme,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .min_w_0()
        .flex_1()
        .h(px(24.))
        .pr(px(6.))
        .rounded(px(4.))
        .cursor_pointer()
        .hover(|style| style.bg(theme.tokens.background_modifier_hover))
        .child(
            div()
                .flex_shrink_0()
                .w(px(28.))
                .h(px(24.))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    icon("chevrons-up-down", ICON_SIZE, theme.tokens.text_muted)
                        .opacity(theme.tokens.icon_opacity),
                ),
        )
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .text_size(px(FONT_UI_SMALL))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(theme.tokens.text_normal)
                .child(label.into()),
        )
}

/// The floating find panel shared by the editor and the browser. Callers add
/// their rows and actions; the floating frame, shadow, placement and key
/// context stay identical.
pub fn workspace_vault_popover(
    id: impl Into<ElementId>,
    theme: &Theme,
    rows: Vec<AnyElement>,
) -> AnyElement {
    let menu = div()
        .id(id)
        .flex()
        .flex_col()
        .min_w(px(240.))
        .max_w(px(360.))
        .max_h(px(420.))
        .overflow_y_scroll()
        .py_1()
        .bg(theme.tokens.background_secondary)
        .border_1()
        .border_color(theme.tokens.background_modifier_border)
        .rounded_md()
        .shadow_lg()
        .text_size(px(FONT_UI_SMALL))
        .text_color(theme.tokens.text_normal)
        .occlude()
        .children(rows);
    deferred(
        anchored()
            .anchor(gpui::Anchor::BottomLeft)
            .offset(point(px(0.), px(-6.)))
            .snap_to_window_with_margin(px(8.))
            .child(menu),
    )
    .with_priority(1)
    .into_any_element()
}

/// Shared resize affordance at the inner edge of a workspace dock.
pub fn workspace_sidebar_resize_handle(
    id: impl Into<ElementId>,
    left: bool,
    dragging: bool,
    theme: &Theme,
) -> Stateful<Div> {
    let accent = theme.tokens.interactive_accent;
    div()
        .id(id)
        .absolute()
        .top_0()
        .h_full()
        .w(px(3.))
        .when(left, |d| d.right(px(0.)).border_r_1())
        .when(!left, |d| d.left(px(0.)).border_l_1())
        .border_color(theme.tokens.background_modifier_border)
        .cursor_col_resize()
        .occlude()
        .hover(move |s| s.bg(accent).border_color(accent))
        .active(move |s| s.bg(accent).border_color(accent))
        .when(dragging, move |d| d.bg(accent).border_color(accent))
}

/// Computes the left dock width from a pointer position while preserving the
/// minimum width for both the dock and the workspace content area.
pub fn workspace_sidebar_width_at(pointer_x: f32, origin_x: f32, total_width: f32) -> f32 {
    const MIN_DOCK_WIDTH: f32 = 150.0;
    let max = (total_width - MIN_DOCK_WIDTH * 2.0).max(MIN_DOCK_WIDTH);
    (pointer_x - origin_x).clamp(MIN_DOCK_WIDTH, max)
}

/// The width a stored dock setting can take in a viewport, keeping the main
/// area usable. `None` under the narrowest usable width: the dock yields to
/// the document instead of squeezing it to a sliver.
pub fn workspace_sidebar_width_for_viewport(stored: f32, viewport_width: f32) -> Option<f32> {
    const MIN_DOCK_WIDTH: f32 = 150.0;
    const MIN_MAIN_WIDTH: f32 = 360.0;
    const NARROWEST: f32 = MIN_DOCK_WIDTH + MIN_MAIN_WIDTH;
    (viewport_width >= NARROWEST)
        .then(|| stored.clamp(MIN_DOCK_WIDTH, viewport_width - MIN_MAIN_WIDTH))
}

/// Shared top row for a workspace dock. Hosts insert their own tabs and
/// window-specific controls into the returned container.
pub fn workspace_sidebar_header(theme: &Theme) -> Div {
    div()
        .h(px(HEADER_HEIGHT))
        .flex_shrink_0()
        .flex()
        .items_center()
        .bg(theme.tokens.background_secondary)
        .border_b_1()
        .border_color(theme.tokens.background_modifier_border)
}

/// Shared icon tab used by workspace docks.
pub fn dock_tab(
    id: &'static str,
    icon_name: &'static str,
    active: bool,
    theme: &Theme,
) -> Stateful<Div> {
    let tokens = &theme.tokens;
    div()
        .id(id)
        .group(id)
        .flex_shrink_0()
        .w(px(28.))
        .h(px(25.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .rounded(px(4.))
        .when(active, |d| d.bg(tokens.background_modifier_hover))
        .hover(|s| s.bg(tokens.background_modifier_hover))
        .child(
            icon(
                icon_name,
                ICON_SIZE,
                if active {
                    tokens.text_normal
                } else {
                    tokens.text_muted
                },
            )
            .opacity(if active {
                tokens.icon_opacity_active
            } else {
                tokens.icon_opacity
            })
            .when(!active, |s| {
                s.group_hover(id, |s| {
                    s.opacity(tokens.icon_opacity_hover)
                        .text_color(tokens.text_muted)
                })
            }),
        )
}

/// Human-readable label for a workspace sort order in UI menus.
pub fn sort_order_label(order: tft_workspace::SortOrder) -> &'static str {
    use tft_workspace::SortOrder;
    match order {
        SortOrder::Alphabetical => "File name (A to Z)",
        SortOrder::AlphabeticalReverse => "File name (Z to A)",
        SortOrder::ByModifiedTime => "Modified time (new to old)",
        SortOrder::ByModifiedTimeReverse => "Modified time (old to new)",
        SortOrder::ByCreatedTime => "Created time (new to old)",
        SortOrder::ByCreatedTimeReverse => "Created time (old to new)",
    }
}

/// Which search text a result is highlighting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchHighlight {
    Name,
    Match,
}

/// Obsidian's `search-result-file-matched-text`: the highlight behind the
/// text, the weight unchanged; a match row's text brightens to the normal
/// colour under the highlight while the rest of the row stays muted.
pub fn search_highlights(
    ranges: &[Range<usize>],
    kind: SearchHighlight,
    theme: &Theme,
) -> Vec<(Range<usize>, HighlightStyle)> {
    ranges
        .iter()
        .map(|range| {
            (
                range.clone(),
                HighlightStyle {
                    background_color: Some(theme.tokens.highlight_background),
                    color: match kind {
                        SearchHighlight::Name => None,
                        SearchHighlight::Match => Some(theme.tokens.text_normal),
                    },
                    ..HighlightStyle::default()
                },
            )
        })
        .collect()
}
