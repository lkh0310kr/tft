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
        let color = if active {
            theme.tokens.text_normal
        } else {
            theme.tokens.text_muted
        };
        let mut selection_color = theme.tokens.interactive_accent;
        selection_color.a = if theme.dark { 0.35 } else { 0.25 };
        let caret_color = theme.tokens.text_normal;
        tft_shared_ui::component::inline_field::render_title(
            cx.entity(),
            title,
            group_id,
            path,
            color,
            selection_color,
            caret_color,
            theme.base_font_size,
            tft_shared_ui::foundation::theme::HEADER_HEIGHT,
            move |this, path, event, window, cx| {
                this.title_clicked(group_id, path.to_owned(), event, window, cx)
            },
            cx,
        )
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
        let to = match tft_formats::paths::rename_target(&edit.path, &value, false) {
            Ok(to) => to,
            Err(error) => {
                self.title_editing.editing = Some(edit);
                self.report(error, cx);
                cx.notify();
                return;
            }
        };
        if let Err(error) = tft_formats::files::validate_relative_path(&to) {
            self.title_editing.editing = Some(edit);
            self.report(error, cx);
            cx.notify();
            return;
        }
        if edit.path != to {
            if let Err(error) = self.plan_drive_rename(&edit.path, &to) {
                self.title_editing.editing = Some(edit);
                self.report(error, cx);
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
