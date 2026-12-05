use super::*;
use tft_commands::WEB_COMMANDS;

impl WebWorkspace {
    pub(super) fn hotkey_is_active(&self, id: &str, binding: &str) -> bool {
        let configured = self
            .hotkeys
            .get(id)
            .cloned()
            .or_else(|| tft_commands::default_hotkeys().remove(id));
        configured.is_some_and(|hotkeys| {
            hotkeys
                .iter()
                .any(|hotkey| browser_keystrokes(hotkey).iter().any(|key| key == binding))
        })
    }

    pub(super) fn editor_has_keys(&self, window: &Window, cx: &App) -> bool {
        tft_app::editor_settings::editor_has_keys(
            self.active_editor(),
            window,
            self.settings_open,
            cx,
        )
    }

    /// An editor command runs only while the active Markdown editor owns the
    /// keyboard, as Desktop's `editing_or_report` requires. The workspace-wide
    /// bindings would otherwise let Mod+B edit a note from the Files tree.
    pub(super) fn can_edit_active_markdown(&self, window: &Window, cx: &App) -> bool {
        self.model
            .active()
            .and_then(|group| group.active())
            .is_some_and(|tab| tab.mode.is_editing() && self.is_markdown_node(tab.node))
            && self.editor_has_keys(window, cx)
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
        Editor::is_markdown_command(id)
    }

    pub(super) fn follow_editor_link(
        &mut self,
        new_tab: bool,
        new_split: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_edit_active_markdown(window, cx) {
            return;
        }
        let Some(target) = self.active_editor().read(cx).link_target_at_cursor() else {
            return;
        };
        match target {
            document_render::LinkTarget::Internal(target) => {
                if new_split {
                    self.split_active_group(SplitDirection::Vertical, window, cx);
                }
                self.pending_link_source = None;
                self.pending_link = Some((document_render::LinkTarget::Internal(target), new_tab));
                cx.notify();
            }
            document_render::LinkTarget::External(url) => cx.open_url(&url),
            document_render::LinkTarget::Tag(tag) => {
                self.show_search(&format!("tag:#{tag}"), window, cx)
            }
            document_render::LinkTarget::Footnote(number) => {
                let path = self.current_path().unwrap_or_default();
                let text = self.active_editor().read(cx).file_contents();
                let source = VaultEmbedSource::new(&self.vault);
                let model = document_render::build_with(
                    path,
                    &text,
                    &source,
                    document_render::BuildOptions::default(),
                );
                if let Some(offset) = model.footnotes.get(number.saturating_sub(1)).copied() {
                    self.active_editor()
                        .update(cx, |editor, cx| editor.reveal_offset(offset, cx));
                }
            }
        }
    }

    pub(super) fn request_rename_heading(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_edit_active_markdown(window, cx) {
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
        let group_id = self.recent_group_order.first_among(&candidates);
        let Some(group_id) = group_id else {
            return;
        };
        self.stash_group_view_state(self.model.active_group, cx);
        self.activate_group(group_id, cx);
        self.focus_editor(window, cx);
    }

    pub(super) fn run_markdown_editor_command(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_edit_active_markdown(window, cx) {
            return;
        }
        self.active_editor().update(cx, |editor, cx| {
            editor.run_markdown_command(id, window, cx);
        });
    }

    /// Records a property type chosen in an editor's type menu, updates every
    /// editor, and asks the Drive host to write `types.json`, as Desktop does.
    pub(super) fn assign_property_type(
        &mut self,
        key: String,
        ty: tft_formats::properties::PropertyType,
        cx: &mut Context<Self>,
    ) {
        self.property_types.set_type(&key, ty);
        let table = self.property_types.clone();
        for views in self.group_views.values() {
            views
                .editor
                .update(cx, |editor, _| editor.set_property_types(table.clone()));
        }
        for editing in self.preview_editors.values() {
            editing
                .editor
                .update(cx, |editor, _| editor.set_property_types(table.clone()));
        }
        cx.emit(WebWorkspaceEvent::PropertyTypesChanged(table));
        cx.notify();
    }

    pub(super) fn run_core_command(
        &mut self,
        command: tft_app::workspace::CoreCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use tft_app::workspace::CoreCommand;
        match command {
            CoreCommand::SaveFile => cx.emit(WebWorkspaceEvent::SaveRequested),
            CoreCommand::OpenSearch { replace } => self.open_find(replace, window, cx),
            CoreCommand::Switcher => self.open_quick_switcher(window, cx),
            CoreCommand::Search => {
                let query = self.search_input.read(cx).text().to_owned();
                self.show_search(&query, window, cx);
            }
            CoreCommand::Back => self.navigate_history(false, window, cx),
            CoreCommand::Forward => self.navigate_history(true, window, cx),
            CoreCommand::CopyPath => {
                if let Some(path) = self.current_path().map(str::to_owned) {
                    cx.write_to_clipboard(ClipboardItem::new_string(path));
                    cx.notify();
                }
            }
            CoreCommand::DeleteFile => {
                if let Some(path) = self.current_path().map(str::to_owned) {
                    cx.emit(WebWorkspaceEvent::DeleteFileRequested { path });
                }
            }
            CoreCommand::NewFile => self.request_new_note(window, cx),
            CoreCommand::NewFolder => {
                cx.emit(WebWorkspaceEvent::FileOperationRequested(
                    FileOperationRequest::CreateFolder {
                        parent: String::new(),
                    },
                ));
            }
            CoreCommand::MoveFile => {
                if let Some(path) = self.current_path().map(str::to_owned) {
                    cx.emit(WebWorkspaceEvent::MoveFilePromptRequested { path });
                }
            }
            CoreCommand::OpenFiles { reveal } => self.open_files(reveal, window, cx),
            CoreCommand::EditFileTitle => self.edit_active_title(window, cx),
        }
    }

    /// Opens the editor's find panel, switching a Search or other tool tab
    /// back to the editor first, as Desktop's `open_find` does.
    pub(super) fn open_find(
        &mut self,
        replace: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let group_id = self.model.active_group;
        let Some(tab) = self
            .model
            .group_mut(group_id)
            .and_then(|group| group.active_mut())
        else {
            return;
        };
        if !tab.mode.is_editing() {
            tab.mode = PaneKind::EDITOR;
            self.sync_group_document(group_id, cx);
        }
        self.active_editor()
            .update(cx, |editor, cx| editor.open_find("", replace, window, cx));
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
            _ => {}
        }
    }

    pub(super) fn run_table_command(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_edit_active_markdown(window, cx) {
            return;
        }
        let Some(command) = tft_text::table::TableCommand::from_id(id) else {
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

    pub(super) fn request_new_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Obsidian's "Create new note" goes to a new tab unless the active
        // one is empty, as Desktop's command does. The Files toolbar's own
        // button replaces the active document instead.
        if self.current_path().is_some() {
            self.new_tab(window, cx);
        }
        cx.emit(WebWorkspaceEvent::FileOperationRequested(
            FileOperationRequest::CreateNote {
                parent: String::new(),
            },
        ));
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
        match tft_app::tree_keys::parse(key) {
            Some(tft_app::tree_keys::TreeKey::Down | tft_app::tree_keys::TreeKey::SelectDown)
            | Some(tft_app::tree_keys::TreeKey::Up | tft_app::tree_keys::TreeKey::SelectUp) => {
                let down = matches!(
                    tft_app::tree_keys::parse(key),
                    Some(
                        tft_app::tree_keys::TreeKey::Down | tft_app::tree_keys::TreeKey::SelectDown
                    )
                );
                let extend = matches!(
                    tft_app::tree_keys::parse(key),
                    Some(
                        tft_app::tree_keys::TreeKey::SelectDown
                            | tft_app::tree_keys::TreeKey::SelectUp
                    )
                );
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
            Some(tft_app::tree_keys::TreeKey::Right | tft_app::tree_keys::TreeKey::Left) => {
                if let Some(current) = current_key.as_deref() {
                    let right = matches!(
                        tft_app::tree_keys::parse(key),
                        Some(tft_app::tree_keys::TreeKey::Right)
                    );
                    if let Some(next) = self.tree.focus_horizontal_key(current, right) {
                        self.tree_focused_key = Some(next);
                        cx.notify();
                    }
                }
            }
            Some(tft_app::tree_keys::TreeKey::Enter | tft_app::tree_keys::TreeKey::Space) => {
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
                    } else if matches!(
                        tft_app::tree_keys::parse(key),
                        Some(tft_app::tree_keys::TreeKey::Enter)
                    ) {
                        if let Some(node) = row.node {
                            self.open(node, row.path, false, window, cx);
                        }
                    }
                }
            }
            Some(tft_app::tree_keys::TreeKey::Escape | tft_app::tree_keys::TreeKey::Tab) => {
                self.focus_editor(window, cx)
            }
            Some(tft_app::tree_keys::TreeKey::Delete) => {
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

pub(super) fn browser_keystrokes(hotkey: &tft_formats::config::Hotkey) -> Vec<String> {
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
        .filter_map(tft_commands::keystroke)
        .collect()
}

pub fn bind_keys(cx: &mut App) {
    let mut bindings = Vec::new();
    for (id, hotkeys) in tft_commands::default_hotkeys() {
        if !WEB_COMMANDS.contains(&id) {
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
    cx.bind_keys(bindings);
    // Shortcuts that must work from any focused view: a global command
    // binding dispatches through the workspace even when the document view
    // owns the keyboard.
    cx.bind_keys([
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
    ]);
}
