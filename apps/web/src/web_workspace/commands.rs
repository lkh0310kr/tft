use super::*;

impl WebWorkspace {
    pub(super) fn hotkey_is_active(&self, id: &str, binding: &str) -> bool {
        let configured = self
            .hotkeys
            .get(id)
            .cloned()
            .or_else(|| tft_app::commands::default_hotkeys().remove(id));
        configured.is_some_and(|hotkeys| {
            hotkeys
                .iter()
                .any(|hotkey| browser_keystrokes(hotkey).iter().any(|key| key == binding))
        })
    }

    pub(super) fn can_edit_active_markdown(&self) -> bool {
        self.model
            .active()
            .and_then(|group| group.active())
            .is_some_and(|tab| tab.mode.is_editing() && self.is_markdown_node(tab.node))
    }

    pub(super) fn is_markdown_node(&self, node: Option<NodeId>) -> bool {
        node.and_then(|node| self.vault.node(node))
            .is_some_and(|node| {
                matches!(
                    &node.kind,
                    NodeKind::File(meta) if meta.kind == tft_formats::FileKind::Markdown
                )
            })
    }

    pub(super) fn is_markdown_editor_command(id: &str) -> bool {
        matches!(
            id,
            "editor:toggle-bold"
                | "editor:toggle-italics"
                | "editor:toggle-strikethrough"
                | "editor:toggle-highlight"
                | "editor:toggle-code"
                | "editor:toggle-inline-math"
                | "editor:toggle-comments"
                | "editor:toggle-checklist-status"
                | "editor:delete-paragraph"
                | "editor:insert-link"
                | "editor:insert-wikilink"
                | "editor:insert-embed"
                | "editor:toggle-bullet-list"
                | "editor:toggle-numbered-list"
                | "editor:toggle-blockquote"
                | "editor:add-cursor-above"
                | "editor:add-cursor-below"
                | "editor:clear-formatting"
                | "editor:insert-table"
                | "editor:insert-callout"
                | "editor:insert-codeblock"
                | "editor:insert-mathblock"
                | "editor:insert-horizontal-rule"
                | "editor:insert-tag"
                | "editor:insert-footnote"
                | "editor:set-heading-1"
                | "editor:set-heading-2"
                | "editor:set-heading-3"
                | "editor:set-heading-4"
                | "editor:set-heading-5"
                | "editor:set-heading-6"
                | "editor:indent-list"
                | "editor:unindent-list"
                | "editor:swap-line-up"
                | "editor:swap-line-down"
                | "editor:toggle-fold"
                | "editor:fold-all"
                | "editor:unfold-all"
                | "editor:fold-more"
                | "editor:fold-less"
        )
    }

    pub(super) fn follow_editor_link(
        &mut self,
        new_tab: bool,
        new_split: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_edit_active_markdown() {
            return;
        }
        let Some(target) = self.active_editor().read(cx).link_target_at_cursor() else {
            return;
        };
        match target {
            reading::LinkTarget::Internal(target) => {
                if new_split {
                    self.split_active_group(SplitDirection::Vertical, window, cx);
                }
                self.pending_link_source = None;
                self.pending_link = Some((reading::LinkTarget::Internal(target), new_tab));
                cx.notify();
            }
            reading::LinkTarget::External(url) => cx.open_url(&url),
            reading::LinkTarget::Tag(tag) => self.show_search(&format!("tag:#{tag}"), window, cx),
            reading::LinkTarget::Footnote(number) => {
                let offset = self
                    .active_reading()
                    .read(cx)
                    .model()
                    .footnotes
                    .get(number.saturating_sub(1))
                    .copied();
                if let Some(offset) = offset {
                    self.active_editor().update(cx, |editor, cx| {
                        editor.reveal_offset(offset, cx);
                    });
                }
            }
        }
    }

    pub(super) fn request_rename_heading(&mut self, cx: &mut Context<Self>) {
        if !self.can_edit_active_markdown() {
            return;
        }
        let Some(path) = self.current_path().map(str::to_owned) else {
            return;
        };
        let editor = self.active_editor();
        let editor = editor.read(cx);
        let line = editor.cursor().line as u32;
        let heading = editor.heading_to_rename();
        let Some(heading) = heading else {
            return;
        };
        cx.emit(WebWorkspaceEvent::RenameHeadingRequested {
            path,
            line,
            initial: heading.text,
        });
    }

    pub(super) fn focus_neighbor(
        &mut self,
        direction: SplitDirection,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let candidates = self
            .model
            .layout
            .neighbors(self.model.active_group, direction, forward);
        let group_id = self
            .recent_group_order
            .iter()
            .find(|group_id| candidates.contains(group_id))
            .copied()
            .or_else(|| candidates.first().copied());
        let Some(group_id) = group_id else {
            return;
        };
        self.stash_group_view_state(self.model.active_group, cx);
        self.activate_group(group_id, cx);
        let mode = self
            .model
            .group(group_id)
            .and_then(|group| group.active())
            .map_or(ViewMode::default_editing(), |tab| tab.mode);
        if mode == ViewMode::Reading {
            let focus = self.active_reading().focus_handle(cx);
            window.focus(&focus, cx);
        } else {
            self.focus_editor(window, cx);
        }
    }

    pub(super) fn run_markdown_editor_command(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_edit_active_markdown() {
            return;
        }
        self.active_editor().update(cx, |editor, cx| match id {
            "editor:toggle-bold" => editor.toggle_wrap("**", window, cx),
            "editor:toggle-italics" => editor.toggle_wrap("*", window, cx),
            "editor:toggle-strikethrough" => editor.toggle_wrap("~~", window, cx),
            "editor:toggle-highlight" => editor.toggle_highlight(None, window, cx),
            "editor:toggle-code" => editor.toggle_wrap("`", window, cx),
            "editor:toggle-inline-math" => editor.toggle_wrap("$", window, cx),
            "editor:toggle-comments" => editor.toggle_wrap("%%", window, cx),
            "editor:toggle-checklist-status" => editor.toggle_checklist(window, cx),
            "editor:delete-paragraph" => editor.delete_paragraph(window, cx),
            "editor:insert-link" => {
                editor.insert_link(tft_app::text::LinkSyntax::Markdown, window, cx)
            }
            "editor:insert-wikilink" => {
                editor.insert_link(tft_app::text::LinkSyntax::Wikilink, window, cx)
            }
            "editor:insert-embed" => {
                editor.insert_link(tft_app::text::LinkSyntax::Embed, window, cx)
            }
            "editor:toggle-bullet-list" => {
                editor.toggle_line_prefix(tft_app::text::LinePrefix::Bullet, window, cx)
            }
            "editor:toggle-numbered-list" => {
                editor.toggle_line_prefix(tft_app::text::LinePrefix::Ordered, window, cx)
            }
            "editor:toggle-blockquote" => {
                editor.toggle_line_prefix(tft_app::text::LinePrefix::Quote, window, cx)
            }
            "editor:add-cursor-above" => editor.add_cursor(true, window, cx),
            "editor:add-cursor-below" => editor.add_cursor(false, window, cx),
            "editor:clear-formatting" => editor.clear_formatting(window, cx),
            "editor:insert-table" => editor.insert_table(window, cx),
            "editor:insert-callout"
            | "editor:insert-codeblock"
            | "editor:insert-mathblock"
            | "editor:insert-horizontal-rule"
            | "editor:insert-tag"
            | "editor:insert-footnote" => {
                if let Some(kind) = tft_app::text::BlockInsert::from_id(id) {
                    editor.insert_block(kind, window, cx);
                }
            }
            "editor:set-heading-1"
            | "editor:set-heading-2"
            | "editor:set-heading-3"
            | "editor:set-heading-4"
            | "editor:set-heading-5"
            | "editor:set-heading-6" => {
                if let Some(level) = id.rsplit('-').next().and_then(|value| value.parse().ok()) {
                    editor.set_heading(level, window, cx);
                }
            }
            "editor:indent-list" => editor.indent_list(true, window, cx),
            "editor:unindent-list" => editor.indent_list(false, window, cx),
            "editor:swap-line-up" => editor.swap_lines(true, window, cx),
            "editor:swap-line-down" => editor.swap_lines(false, window, cx),
            "editor:toggle-fold" => editor.toggle_fold(cx),
            "editor:fold-all" => editor.fold_all(cx),
            "editor:unfold-all" => editor.unfold_all(cx),
            "editor:fold-more" => editor.fold_step(true, cx),
            "editor:fold-less" => editor.fold_step(false, cx),
            _ => {}
        });
    }

    pub(super) fn run_metadata_command(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((node, mode)) = self
            .model
            .active()
            .and_then(|group| group.active())
            .and_then(|tab| tab.node.map(|node| (node, tab.mode)))
        else {
            return;
        };
        let is_markdown = self
            .vault
            .node(node)
            .is_some_and(|node| matches!(&node.kind, NodeKind::File(meta) if meta.kind == tft_formats::FileKind::Markdown));
        if !is_markdown {
            return;
        }

        if id == "editor:toggle-fold-properties" {
            if mode.is_editing() {
                self.active_editor()
                    .update(cx, |editor, cx| editor.toggle_properties_fold(cx));
            } else if mode == ViewMode::Reading {
                self.active_reading()
                    .update(cx, |reading, cx| reading.toggle_properties_fold(cx));
            }
            return;
        }
        if !mode.is_editing() {
            return;
        }

        self.store_editor_text(Some(node), cx);
        match id {
            "markdown:add-metadata-property" => self
                .active_editor()
                .update(cx, |editor, cx| editor.add_property_row(window, cx)),
            "markdown:add-alias" => {
                let changed = self
                    .active_editor()
                    .update(cx, |editor, cx| editor.add_alias(true, window, cx));
                if changed {
                    self.store_editor_text(Some(node), cx);
                    cx.emit(WebWorkspaceEvent::SaveRequested);
                }
            }
            "markdown:clear-metadata-properties" => {
                let before = document_text(&self.vault, node);
                self.active_editor()
                    .update(cx, |editor, cx| editor.clear_properties(window, cx));
                self.store_editor_text(Some(node), cx);
                if document_text(&self.vault, node) != before {
                    cx.emit(WebWorkspaceEvent::SaveRequested);
                }
            }
            _ => {}
        }
    }

    pub(super) fn run_table_command(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_edit_active_markdown() {
            return;
        }
        let Some(command) = tft_app::text::table::TableCommand::from_id(id) else {
            return;
        };
        self.active_editor()
            .update(cx, |editor, cx| editor.table_command(command, window, cx));
    }

    pub(super) fn open_files(
        &mut self,
        reveal_active: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.model.sidebar.show(SidebarTab::Files);
        self.set_sidebar_visible(true, cx);
        if reveal_active {
            if let Some(path) = self.current_path().map(str::to_owned) {
                self.tree.reveal(&path);
            }
        }
        window.focus(&self.tree_focus, cx);
        self.emit_workspace_state(cx);
        cx.notify();
    }

    pub(super) fn request_new_note(&mut self, cx: &mut Context<Self>) {
        if self.current_path().is_some() {
            self.new_tab(cx);
        }
        cx.emit(WebWorkspaceEvent::FileOperationRequested(
            FileOperationRequest::CreateNote {
                parent: String::new(),
            },
        ));
    }

    pub(super) fn open_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        const AVAILABLE: &[&str] = &[
            "switcher:open",
            "workspace:new-tab",
            "workspace:close",
            "workspace:edit-file-title",
            "editor:rename-heading",
            "editor:focus-left",
            "editor:focus-right",
            "editor:focus-top",
            "editor:focus-bottom",
            "workspace:close-others",
            "workspace:close-others-tab-group",
            "workspace:undo-close-pane",
            "workspace:toggle-pin",
            "workspace:split-vertical",
            "workspace:split-horizontal",
            "workspace:close-tab-group",
            "workspace:copy-path",
            "canvas:new-file",
            "app:switch-vault",
            "graph:open-local",
            "global-search:open",
            "app:go-back",
            "app:go-forward",
            "markdown:toggle-preview",
            "editor:toggle-source",
            "markdown:add-metadata-property",
            "markdown:add-alias",
            "markdown:clear-metadata-properties",
            "editor:toggle-fold-properties",
            "graph:open",
            "editor:save-file",
            "editor:open-search",
            "editor:open-search-replace",
            "editor:context-menu",
            "editor:focus",
            "file-explorer:move-file",
            "open-with-default-app:open",
            "open-with-default-app:show",
            "editor:toggle-bold",
            "editor:toggle-italics",
            "editor:toggle-comments",
            "editor:toggle-checklist-status",
            "editor:insert-link",
            "editor:insert-wikilink",
            "editor:insert-embed",
            "editor:table-row-before",
            "editor:table-row-after",
            "editor:table-row-up",
            "editor:table-row-down",
            "editor:table-row-copy",
            "editor:table-row-delete",
            "editor:table-col-before",
            "editor:table-col-after",
            "editor:table-col-left",
            "editor:table-col-right",
            "editor:table-col-copy",
            "editor:table-col-delete",
            "editor:table-col-align-left",
            "editor:table-col-align-center",
            "editor:table-col-align-right",
            "editor:delete-paragraph",
            "editor:follow-link",
            "editor:open-link-in-new-leaf",
            "editor:open-link-in-new-split",
            "editor:toggle-strikethrough",
            "editor:toggle-highlight",
            "editor:toggle-code",
            "editor:toggle-inline-math",
            "editor:toggle-bullet-list",
            "editor:toggle-numbered-list",
            "editor:toggle-blockquote",
            "editor:clear-formatting",
            "editor:insert-table",
            "editor:insert-callout",
            "editor:insert-codeblock",
            "editor:insert-mathblock",
            "editor:insert-horizontal-rule",
            "editor:insert-tag",
            "editor:insert-footnote",
            "editor:set-heading-1",
            "editor:set-heading-2",
            "editor:set-heading-3",
            "editor:set-heading-4",
            "editor:set-heading-5",
            "editor:set-heading-6",
            "editor:indent-list",
            "editor:unindent-list",
            "editor:swap-line-up",
            "editor:swap-line-down",
            "editor:toggle-fold",
            "editor:fold-all",
            "editor:unfold-all",
            "editor:fold-more",
            "editor:fold-less",
            "editor:add-cursor-above",
            "editor:add-cursor-below",
            "file-explorer:open",
            "file-explorer:reveal-active-file",
            "file-explorer:new-file",
            "file-explorer:new-folder",
            "file-explorer:duplicate-file",
            "app:delete-file",
            "app:toggle-left-sidebar",
        ];
        let mut registry = tft_app::commands::CommandRegistry::with_known_ids();
        registry.apply_overrides(&self.hotkeys);
        let active_tab = self.model.active().and_then(|group| group.active());
        let has_history_back = active_tab.is_some_and(|tab| tab.history_ix > 1);
        let has_history_forward = active_tab.is_some_and(|tab| tab.history_ix < tab.history.len());
        let has_document = active_tab.is_some_and(|tab| tab.node.is_some());
        let has_markdown_document = active_tab
            .and_then(|tab| tab.node)
            .and_then(|node| self.vault.node(node))
            .is_some_and(|node| matches!(&node.kind, NodeKind::File(meta) if meta.kind == tft_formats::FileKind::Markdown));
        let can_edit_title = active_tab.is_some_and(|tab| tab.path.is_some())
            && active_tab
                .and_then(|tab| tab.node)
                .and_then(|node| self.vault.node(node))
                .is_some_and(|node| matches!(&node.kind, NodeKind::File(_)));
        let can_edit_markdown = self.can_edit_active_markdown();
        let modifier_label = tft_drive_web::modifier_key_label();
        let commands = AVAILABLE
            .iter()
            .filter(|id| match **id {
                "workspace:close-others" | "workspace:close-others-tab-group" => self
                    .model
                    .active()
                    .is_some_and(|group| group.tabs.len() > 1),
                "workspace:copy-path" => has_document,
                "canvas:new-file" => true,
                "app:switch-vault" => true,
                "file-explorer:move-file" => has_document,
                "editor:context-menu" => can_edit_markdown,
                "editor:focus" => has_document,
                "open-with-default-app:open" | "open-with-default-app:show" => active_tab
                    .and_then(|tab| tab.node)
                    .and_then(|node| self.vault.backend(node))
                    .is_some_and(|backend| matches!(backend, BackendObjectId::Drive(_))),
                "workspace:undo-close-pane" => !self.closed_tab_history.is_empty(),
                "workspace:split-vertical" | "workspace:split-horizontal" => {
                    tft_app::workspace::workspace_can_split(self.model.groups.len())
                }
                "workspace:close-tab-group" => self.model.groups.len() > 1,
                "app:go-back" => has_history_back,
                "app:go-forward" => has_history_forward,
                "markdown:toggle-preview" => active_tab.is_some_and(|tab| {
                    tft_app::workspace::workspace_header_shows_mode_switch(
                        tab.path.as_deref(),
                        tab.mode,
                    )
                }),
                "editor:toggle-source" => can_edit_markdown,
                "markdown:add-metadata-property"
                | "markdown:add-alias"
                | "markdown:clear-metadata-properties" => can_edit_markdown,
                "editor:toggle-fold-properties" => has_markdown_document,
                "editor:save-file" => has_document,
                "editor:add-cursor-above" | "editor:add-cursor-below" => can_edit_markdown,
                "workspace:edit-file-title" => can_edit_title,
                "editor:rename-heading" => {
                    can_edit_markdown && self.active_editor().read(cx).heading_to_rename().is_some()
                }
                "editor:focus-left" => !self
                    .model
                    .layout
                    .neighbors(self.model.active_group, SplitDirection::Vertical, false)
                    .is_empty(),
                "editor:focus-right" => !self
                    .model
                    .layout
                    .neighbors(self.model.active_group, SplitDirection::Vertical, true)
                    .is_empty(),
                "editor:focus-top" => !self
                    .model
                    .layout
                    .neighbors(self.model.active_group, SplitDirection::Horizontal, false)
                    .is_empty(),
                "editor:focus-bottom" => !self
                    .model
                    .layout
                    .neighbors(self.model.active_group, SplitDirection::Horizontal, true)
                    .is_empty(),
                id if tft_app::text::table::TableCommand::from_id(id).is_some() => {
                    can_edit_markdown
                        && tft_app::text::table::TableCommand::from_id(id).is_some_and(|command| {
                            self.active_editor().read(cx).table_command_applies(command)
                        })
                }
                "graph:open-local" => active_tab
                    .and_then(|tab| tab.path.as_deref())
                    .is_some_and(|path| self.vault.lookup(path).is_ok()),
                "file-explorer:reveal-active-file" => {
                    active_tab.and_then(|tab| tab.path.as_deref()).is_some()
                }
                "file-explorer:duplicate-file" | "app:delete-file" => has_document,
                "editor:open-search"
                | "editor:open-search-replace"
                | "editor:follow-link"
                | "editor:open-link-in-new-leaf"
                | "editor:open-link-in-new-split" => can_edit_markdown,
                id if Self::is_markdown_editor_command(id) => can_edit_markdown,
                _ => true,
            })
            .filter_map(|id| registry.get(id))
            .map(|command| tft_app::suggest_core::CommandEntry {
                id: command.id.clone(),
                name: command.name.clone(),
                hotkeys: command
                    .hotkeys
                    .iter()
                    .filter(|_| command.id != "workspace:undo-close-pane")
                    .map(|hotkey| {
                        tft_app::commands::hotkey_label_with_modifier(hotkey, &modifier_label)
                    })
                    .collect(),
            })
            .collect();
        self.quick_switcher_open = false;
        self.command_palette_open = true;
        self.command_palette.update(cx, |palette, cx| {
            palette.open(commands, self.recent_commands.clone(), "", window, cx)
        });
        cx.notify();
    }

    pub(super) fn handle_tree_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.key == "escape" && self.file_tree_context_menu.is_some() {
            self.file_tree_context_menu = None;
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if event.keystroke.key == "escape" && !self.tree_selection.is_empty() {
            self.tree_selection.clear();
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if self.tree.is_empty() {
            if matches!(event.keystroke.key.as_str(), "escape" | "tab") {
                self.focus_editor(window, cx);
                cx.stop_propagation();
            }
            return;
        }
        let current_key = self
            .tree_focus_index()
            .and_then(|index| self.tree.row(index).map(|row| row.key.clone()))
            .or_else(|| {
                self.current_path()
                    .and_then(|path| self.tree.visible_index(path))
                    .and_then(|index| self.tree.row(index).map(|row| row.key.clone()))
            })
            .or_else(|| self.tree.row(0).map(|row| row.key.clone()));
        let key = event.keystroke.key.as_str();
        let mut handled = true;
        match key {
            "down" | "up" | "shift-down" | "shift-up" => {
                let down = key.ends_with("down");
                let extend = key.starts_with("shift-");
                if let Some(next) = self.tree.focus_vertical_key(
                    self.tree_focused_key.as_deref(),
                    self.current_path(),
                    down,
                ) {
                    self.tree_focused_key = Some(next.clone());
                    if extend {
                        if let Some(index) = self.tree.visible_index(&next) {
                            self.tree_selection.click(&self.tree, index, false, true);
                        }
                    }
                    cx.notify();
                }
            }
            "right" | "left" => {
                if let Some(current) = current_key.as_deref() {
                    if let Some(next) = self.tree.focus_horizontal_key(current, key == "right") {
                        self.tree_focused_key = Some(next);
                        cx.notify();
                    }
                }
            }
            "enter" | "space" => {
                if let Some(row) = current_key
                    .as_deref()
                    .and_then(|key| self.tree.rows().find(|row| row.key == key).cloned())
                {
                    if row.is_folder {
                        if let Some(node) = row.node {
                            if self.folder_needs_load(node) {
                                self.tree_focused_key = Some(row.key.clone());
                                if self.tree.is_collapsed_key(&row.key) {
                                    self.tree.toggle_key(&row.key);
                                }
                                self.request_folder_children(node, &row.path, cx);
                                cx.notify();
                                return;
                            }
                        }
                        self.tree.toggle_key(&row.key);
                        self.tree_focused_key = Some(row.key);
                        cx.notify();
                        self.emit_workspace_state(cx);
                    } else if key == "enter" {
                        if let Some(node) = row.node {
                            self.open(node, row.path, false, window, cx);
                        }
                    }
                }
            }
            "escape" | "tab" => self.focus_editor(window, cx),
            // macOS fn+Backspace (Forward Delete) arrives as `delete`.
            "delete" => {
                let target = self
                    .tree_focused_key
                    .as_deref()
                    .and_then(|key| self.tree.rows().find(|row| row.key == key))
                    .map(|row| row.path.clone())
                    .or_else(|| self.current_path().map(str::to_owned))
                    .or_else(|| self.tree_selection.paths().next().cloned());
                if let Some(path) = target.filter(|path| !path.is_empty()) {
                    cx.emit(WebWorkspaceEvent::DeleteFileRequested { path });
                }
            }
            _ => handled = false,
        }
        if handled {
            cx.stop_propagation();
        }
    }
}

#[derive(Debug, Clone, PartialEq, Action)]
#[action(namespace = web_workspace, no_json)]
pub(super) struct RunWebCommand {
    pub(super) id: String,
    pub(super) binding: Option<String>,
}

pub(super) const WEB_COMMANDS: &[&str] = &[
    "app:go-back",
    "app:go-forward",
    "app:toggle-left-sidebar",
    "editor:delete-paragraph",
    "editor:follow-link",
    "editor:insert-link",
    "editor:open-link-in-new-leaf",
    "editor:open-link-in-new-split",
    "editor:open-search",
    "editor:save-file",
    "editor:toggle-bold",
    "editor:toggle-checklist-status",
    "editor:toggle-comments",
    "editor:toggle-italics",
    "file-explorer:new-file",
    "global-search:open",
    "graph:open",
    "markdown:add-metadata-property",
    "markdown:toggle-preview",
    "switcher:open",
    "workspace:close",
    "workspace:edit-file-title",
    "workspace:goto-last-tab",
    "workspace:goto-tab-1",
    "workspace:goto-tab-2",
    "workspace:goto-tab-3",
    "workspace:goto-tab-4",
    "workspace:goto-tab-5",
    "workspace:goto-tab-6",
    "workspace:goto-tab-7",
    "workspace:goto-tab-8",
    "workspace:new-tab",
    "workspace:next-tab",
    "workspace:previous-tab",
];

pub(super) fn browser_keystrokes(hotkey: &tft_app::formats::config::Hotkey) -> Vec<String> {
    let has_mod = hotkey.modifiers.iter().any(|modifier| modifier == "Mod");
    let variants = if has_mod {
        ["Meta", "Ctrl"]
            .into_iter()
            .map(|modifier| {
                let mut variant = hotkey.clone();
                for item in &mut variant.modifiers {
                    if item == "Mod" {
                        *item = modifier.into();
                    }
                }
                variant
            })
            .collect::<Vec<_>>()
    } else {
        vec![hotkey.clone()]
    };
    variants
        .iter()
        .filter_map(tft_app::commands::keystroke)
        .collect()
}

pub fn bind_keys(cx: &mut App) {
    let mut bindings = Vec::new();
    for (id, hotkeys) in tft_app::commands::default_hotkeys() {
        if !WEB_COMMANDS.contains(&id) || id == "app:toggle-left-sidebar" {
            // The dock toggle is handled by the root capture listener so it
            // works from an editor as well as the tree; binding it here would
            // toggle twice.
            continue;
        }
        for hotkey in hotkeys {
            for keys in browser_keystrokes(&hotkey) {
                bindings.push(KeyBinding::new(
                    &keys,
                    RunWebCommand {
                        id: id.into(),
                        binding: Some(keys.clone()),
                    },
                    None,
                ));
            }
        }
    }
    // The palette is a workspace accelerator rather than a registered command.
    for keys in ["cmd-shift-p", "ctrl-shift-p"] {
        bindings.push(KeyBinding::new(
            keys,
            RunWebCommand {
                id: "command-palette:open".into(),
                binding: None,
            },
            None,
        ));
    }
    cx.bind_keys(bindings);
    // Shortcuts that must work from any focused view: a global command
    // binding dispatches through the workspace even when the reading view
    // owns the keyboard.
    cx.bind_keys([
        KeyBinding::new(
            "cmd-\\",
            RunWebCommand {
                id: "web:toggle-sidebar".into(),
                binding: None,
            },
            Some("Workspace"),
        ),
        KeyBinding::new(
            "ctrl-\\",
            RunWebCommand {
                id: "web:toggle-sidebar".into(),
                binding: None,
            },
            Some("Workspace"),
        ),
        KeyBinding::new(
            "cmd-shift-r",
            RunWebCommand {
                id: "web:reload".into(),
                binding: None,
            },
            Some("Workspace"),
        ),
        KeyBinding::new(
            "ctrl-shift-r",
            RunWebCommand {
                id: "web:reload".into(),
                binding: None,
            },
            Some("Workspace"),
        ),
        KeyBinding::new(
            "cmd-\\",
            RunWebCommand {
                id: "web:toggle-sidebar".into(),
                binding: None,
            },
            Some("ReadingView"),
        ),
        KeyBinding::new(
            "ctrl-\\",
            RunWebCommand {
                id: "web:toggle-sidebar".into(),
                binding: None,
            },
            Some("ReadingView"),
        ),
    ]);
}
