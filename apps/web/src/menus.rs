use super::*;

impl WebWorkspace {
    pub(super) fn run_editor_context_action(
        &mut self,
        action: EditorContextAction,
        menu: EditorContextMenu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editor_context_menu = None;
        let Some(editor) = self
            .group_views
            .get(&menu.group_id)
            .map(|views| views.editor.clone())
        else {
            cx.notify();
            return;
        };
        match action {
            EditorContextAction::OpenInNewTab | EditorContextAction::OpenToRight => {
                if let Some(target) = menu.link {
                    match &target {
                        document_render::LinkTarget::External(url) => cx.open_url(url),
                        _ => {
                            let source = self
                                .model
                                .group(menu.group_id)
                                .and_then(|group| group.active())
                                .and_then(|tab| tab.path.clone());
                            self.activate_group(menu.group_id, cx);
                            if matches!(action, EditorContextAction::OpenToRight) {
                                self.split_active_group(SplitDirection::Vertical, window, cx);
                            }
                            self.pending_link_source = source;
                            self.pending_link =
                                Some((target, matches!(action, EditorContextAction::OpenInNewTab)));
                            cx.notify();
                        }
                    }
                }
            }
            EditorContextAction::AddLink => editor.update(cx, |editor, cx| {
                editor.insert_link(tft_text::LinkSyntax::Wikilink, window, cx)
            }),
            EditorContextAction::AddExternalLink => editor.update(cx, |editor, cx| {
                editor.insert_link(tft_text::LinkSyntax::Markdown, window, cx)
            }),
            EditorContextAction::SearchSelection => {
                self.activate_group(menu.group_id, cx);
                self.show_search(&menu.selection, window, cx);
            }
            EditorContextAction::Cut if menu.selected => {
                editor.update(cx, |editor, cx| editor.cut_selection(window, cx))
            }
            EditorContextAction::Copy if menu.selected => {
                editor.update(cx, |editor, cx| editor.copy_selection(cx))
            }
            EditorContextAction::Paste => {
                editor.update(cx, |editor, cx| editor.paste_plain(window, cx))
            }
            EditorContextAction::PastePlain => {
                editor.update(cx, |editor, cx| editor.paste_plain(window, cx))
            }
            EditorContextAction::SelectAll => {
                editor.update(cx, |editor, cx| editor.select_all_text(cx))
            }
            EditorContextAction::CopyPath => {
                if let Some(path) = menu.link_path.as_ref() {
                    cx.write_to_clipboard(ClipboardItem::new_string(path.clone()));
                }
            }
            EditorContextAction::RenameFile => {
                if let Some(path) = menu.link_path.as_ref() {
                    cx.emit(WebWorkspaceEvent::RenameFilePromptRequested { path: path.clone() });
                }
            }
            EditorContextAction::MoveFile => {
                if let Some(path) = menu.link_path.as_ref() {
                    cx.emit(WebWorkspaceEvent::MoveFilePromptRequested { path: path.clone() });
                }
            }
            EditorContextAction::OpenInDrive => {
                if let Some(id) = menu.drive_id.as_deref() {
                    tft_drive_web::open_drive_file(id);
                }
            }
            EditorContextAction::RevealInNavigation => {
                if let Some(path) = menu.link_path.as_deref() {
                    self.tree.reveal(path);
                    self.tree_focused_key = self
                        .tree
                        .visible_index(path)
                        .and_then(|index| self.tree.row(index).map(|row| row.key.clone()));
                    self.set_sidebar_visible(true, cx);
                    self.emit_workspace_state(cx);
                }
            }
            EditorContextAction::Cut | EditorContextAction::Copy => {}
        }
        cx.notify();
    }

    pub(super) fn render_editor_context_menu(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let menu = self.editor_context_menu.clone()?;
        let viewport = window.viewport_size();
        let mut rows: Vec<(usize, SharedString, &'static str, EditorContextAction, bool)> =
            tft_app::editor_menu::editor_menu_items(
                &menu.selection,
                menu.selected,
                menu.link_path.is_some(),
                tft_app::editor_menu::EditorMenuSupport {
                    editor: menu.editor,
                    open_in_new_window: false,
                    split: tft_app::workspace::workspace_can_split(self.model.groups.len()),
                    paste_plain: false,
                },
            )
            .into_iter()
            .filter_map(|item| {
                Some((
                    item.section.level(),
                    item.label.into(),
                    item.icon,
                    web_editor_action(item.action)?,
                    !item.disabled,
                ))
            })
            .collect();
        if menu.link_path.is_some() {
            if menu.drive_id.is_some() {
                rows.push((
                    6,
                    "Open in Google Drive".into(),
                    "external-link",
                    EditorContextAction::OpenInDrive,
                    true,
                ));
            }
            rows.push((
                7,
                "Reveal in navigation".into(),
                "folder-open",
                EditorContextAction::RevealInNavigation,
                true,
            ));
        }
        let mut children: Vec<gpui::AnyElement> = Vec::new();
        let mut previous_section = None;
        for (index, (section, label, icon, action, enabled)) in rows.into_iter().enumerate() {
            if previous_section.is_some_and(|previous| previous != section) {
                children.push(
                    tft_shared_ui::component::controls::menu_separator(theme).into_any_element(),
                );
            }
            previous_section = Some(section);
            let mut row = tft_shared_ui::component::controls::menu_item_with_enabled(
                "web-editor-context-menu-row",
                index,
                Some(icon),
                label,
                false,
                enabled,
                theme,
            );
            if enabled {
                let menu = menu.clone();
                row = row.on_click(cx.listener(move |this, _, window, cx| {
                    this.run_editor_context_action(action, menu.clone(), window, cx);
                }));
            }
            children.push(row.into_any_element());
        }
        let weak = cx.entity().downgrade();
        let mut menu_view =
            tft_shared_ui::component::controls::menu("web-editor-context-menu", theme)
                .absolute()
                .left(menu.position.x.min((viewport.width - px(230.)).max(px(0.))))
                .top(
                    menu.position
                        .y
                        .min((viewport.height - px(300.)).max(px(0.))),
                )
                .children(children)
                .on_mouse_down_out(move |_, _, cx| {
                    weak.update(cx, |this, cx| {
                        this.editor_context_menu = None;
                        cx.notify();
                    })
                    .ok();
                });
        let weak = cx.entity().downgrade();
        menu_view = menu_view.capture_key_down(move |event, _, app| {
            if event.keystroke.key == "escape" {
                app.stop_propagation();
                weak.update(app, |this, cx| {
                    this.editor_context_menu = None;
                    cx.notify();
                })
                .ok();
            }
        });
        Some(menu_view.into_any_element())
    }
}

fn web_editor_action(
    action: tft_app::editor_menu::EditorMenuAction,
) -> Option<EditorContextAction> {
    use tft_app::editor_menu::EditorMenuAction as A;
    Some(match action {
        A::OpenInNewTab => EditorContextAction::OpenInNewTab,
        A::OpenToRight => EditorContextAction::OpenToRight,
        A::AddLink => EditorContextAction::AddLink,
        A::AddExternalLink => EditorContextAction::AddExternalLink,
        A::SearchSelection => EditorContextAction::SearchSelection,
        A::Cut => EditorContextAction::Cut,
        A::Copy => EditorContextAction::Copy,
        A::Paste => EditorContextAction::Paste,
        A::PastePlain => EditorContextAction::PastePlain,
        A::SelectAll => EditorContextAction::SelectAll,
        A::CopyPath => EditorContextAction::CopyPath,
        A::Rename => EditorContextAction::RenameFile,
        A::Move => EditorContextAction::MoveFile,
        A::OpenInNewWindow => return None,
    })
}
