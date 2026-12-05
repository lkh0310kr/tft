use super::*;

impl WebWorkspace {
    pub(super) fn render_title(
        &self,
        group_id: u64,
        path: Option<String>,
        title: SharedString,
        active: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let editing = self
            .title_editing
            .editing
            .as_ref()
            .is_some_and(|edit| edit.group == group_id);
        let color = if active {
            theme.tokens.text_normal
        } else {
            theme.tokens.text_muted
        };
        let read_entity = cx.entity();
        let paint_entity = cx.entity();
        let read_focus = self.title_editing.focus.clone();
        let paint_focus = self.title_editing.focus.clone();
        let mut selection_color = theme.tokens.interactive_accent;
        selection_color.a = if theme.dark { 0.35 } else { 0.25 };
        let caret_color = theme.tokens.text_normal;
        let body = canvas(
            move |bounds, window, cx| {
                let workspace = read_entity.read(cx);
                let edit = workspace
                    .title_editing
                    .editing
                    .as_ref()
                    .filter(|edit| edit.group == group_id);
                let text: SharedString = edit
                    .map(|edit| edit.editing.field.text().to_owned())
                    .unwrap_or_else(|| title.clone().to_string())
                    .into();
                let scroll_x = workspace
                    .title_editing
                    .layouts
                    .get(&group_id)
                    .map(|layout| layout.scroll_x)
                    .unwrap_or(px(0.));
                tft_shared_ui::component::inline_field::shape(
                    text,
                    edit.map(|edit| &edit.editing),
                    color,
                    read_focus.is_focused(window),
                    bounds,
                    scroll_x,
                    window,
                )
            },
            move |bounds, prepaint, window, cx| {
                if editing {
                    window.handle_input(
                        &paint_focus,
                        ElementInputHandler::new(bounds, paint_entity.clone()),
                        cx,
                    );
                }
                let layout = tft_shared_ui::component::inline_field::paint(
                    prepaint,
                    bounds,
                    selection_color,
                    caret_color,
                    window,
                    cx,
                );
                paint_entity.update(cx, |workspace, _| {
                    workspace.title_editing.layouts.insert(group_id, layout);
                });
            },
        )
        .size_full();
        let mut host = div()
            .id(SharedString::from(format!("web-pane-title-{group_id}")))
            .flex_1()
            .min_w_0()
            .h(px(tft_shared_ui::foundation::theme::HEADER_HEIGHT))
            .flex()
            .items_center()
            .overflow_hidden()
            .text_size(px(theme.base_font_size))
            .text_color(color)
            .child(body);
        if let Some(path) = path {
            host = host.cursor_text().on_mouse_down(
                MouseButton::Left,
                cx.listener(move |workspace, event: &MouseDownEvent, window, cx| {
                    workspace.title_clicked(group_id, path.clone(), event, window, cx)
                }),
            );
        }
        if !editing {
            return host.into_any_element();
        }
        let host = host
            .track_focus(&self.title_editing.focus)
            .key_context("TextInput");
        tft_shared_ui::component::inline_field::bind_keys(host, cx).into_any_element()
    }

    pub(super) fn title_clicked(
        &mut self,
        group_id: u64,
        path: String,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(layout) = self.title_editing.layouts.get(&group_id).cloned() else {
            return;
        };
        let Some(node) = self.vault.lookup(&path).ok() else {
            return;
        };
        if !matches!(
            self.vault.node(node).map(|node| &node.kind),
            Some(NodeKind::File(_))
        ) {
            return;
        }
        self.activate_group(group_id, cx);
        let name = tft_app::workspace::workspace_leaf_title(
            Some(&path),
            plugins::untitled(PaneKind::EDITOR),
        );
        let mut edit = match self.title_editing.editing.take() {
            Some(edit) if edit.group == group_id && edit.path == path => edit,
            _ => WebTitleEdit {
                group: group_id,
                path,
                editing: tft_shared_ui::component::inline_field::Editing::new(name),
            },
        };
        let Some(offset) = layout.offset_for(event.position, edit.editing.field.text()) else {
            self.title_editing.editing = None;
            return;
        };
        edit.editing
            .field
            .click(offset, event.click_count, event.modifiers.shift);
        self.title_editing.editing = Some(edit);
        let focus = self.title_editing.focus.clone();
        window.focus(&focus, cx);
        window.on_next_frame(move |window, cx| window.focus(&focus, cx));
        cx.notify();
    }

    pub(super) fn commit_title(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = self.title_editing.editing.take() else {
            return;
        };
        let value = edit.editing.field.text().trim().to_owned();
        if value.is_empty() || value.contains('/') || value.contains('\\') {
            self.title_editing.editing = Some(edit);
            cx.notify();
            return;
        }
        let (parent, file_name) = edit.path.rsplit_once('/').unwrap_or(("", &edit.path));
        let extension = file_name.rsplit_once('.').map(|(_, extension)| extension);
        let renamed = match extension {
            Some(extension) => format!("{value}.{extension}"),
            None => value,
        };
        let to = if parent.is_empty() {
            renamed
        } else {
            format!("{parent}/{renamed}")
        };
        if tft_formats::files::validate_relative_path(&to).is_err() {
            self.title_editing.editing = Some(edit);
            cx.notify();
            return;
        }
        if edit.path != to {
            if self.plan_drive_rename(&edit.path, &to).is_err() {
                self.title_editing.editing = Some(edit);
                cx.notify();
                return;
            }
            cx.emit(WebWorkspaceEvent::RenameFileRequested {
                from: edit.path,
                to,
            });
        }
        self.focus_editor(window, cx);
        cx.notify();
    }

    pub(super) fn cancel_title(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.title_editing.editing.take().is_some() {
            self.focus_editor(window, cx);
            cx.notify();
        }
    }

    pub(super) fn edit_active_title(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((group, path, node)) = self.model.active().and_then(|group| {
            group
                .active()
                .and_then(|tab| Some((group.id, tab.path.clone()?, tab.node?)))
        }) else {
            return;
        };
        if !matches!(
            self.vault.node(node).map(|node| &node.kind),
            Some(NodeKind::File(_))
        ) {
            return;
        }
        let name = tft_app::workspace::workspace_leaf_title(
            Some(&path),
            plugins::untitled(PaneKind::EDITOR),
        );
        self.title_editing.editing = Some(WebTitleEdit {
            group,
            path,
            editing: tft_shared_ui::component::inline_field::Editing::selected(name),
        });
        let focus = self.title_editing.focus.clone();
        window.focus(&focus, cx);
        window.on_next_frame(move |window, cx| window.focus(&focus, cx));
        cx.notify();
    }
}
